//! Follows the thread list of the server and publishes it to the deck.

use crate::shell::{Project, Shell, ThreadRow};
use crate::upstream::{Upstream, origin_text};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use t3wire::auth::{Access, explicit_token};
use t3wire::client::{Client, Connection};
use t3wire::error::Error;
use t3wire::server::Failure;
use t3wire::socket::{Exit, Frame, PING_INTERVAL, Socket};
use tokio::sync::{Notify, watch};
use url::Url;

const FIRST_BACKOFF: Duration = Duration::from_millis(500);
const LAST_BACKOFF: Duration = Duration::from_secs(15);
/// Busy servers send many updates per second, and each publication carries the whole list.
const PUBLISH_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub url: String,
    pub version: Option<String>,
    pub environment_id: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Link {
    #[default]
    Connecting,
    Live,
    Error {
        message: String,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View<'a> {
    proxy_origin: &'a str,
    auto_pair: bool,
    can_pair: bool,
    connection: &'a Link,
    server: &'a Option<Server>,
    projects: Vec<Project>,
    threads: Vec<ThreadRow>,
}

#[derive(Default)]
struct State {
    link: Link,
    server: Option<Server>,
    shell: Shell,
}

/// The published state, as the JSON text that the deck receives.
pub struct Feed {
    pub proxy_origin: String,
    pub auto_pair: bool,
    pub upstream: Arc<Upstream>,
    state: Mutex<State>,
    changed: Notify,
    text: watch::Sender<Arc<str>>,
}

impl Feed {
    pub fn new(upstream: Arc<Upstream>, proxy_origin: String, auto_pair: bool) -> Self {
        let feed = Self {
            proxy_origin,
            auto_pair,
            upstream,
            state: Mutex::default(),
            changed: Notify::new(),
            text: watch::Sender::new("".into()),
        };
        feed.text.send_replace(feed.render());
        feed
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<str>> {
        self.text.subscribe()
    }

    fn render(&self) -> Arc<str> {
        let can_pair = self.upstream.local().is_some();
        let state = self.state.lock().expect("the shell state");
        serde_json::to_string(&View {
            proxy_origin: &self.proxy_origin,
            auto_pair: self.auto_pair,
            can_pair,
            connection: &state.link,
            server: &state.server,
            projects: state.shell.projects(),
            threads: state.shell.threads(),
        })
        .expect("a JSON value")
        .into()
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock().expect("the shell state"));
        self.changed.notify_one();
    }

    /// Publishes changes, joined to at most one publication per interval.
    pub async fn publish(&self) {
        loop {
            self.changed.notified().await;
            tokio::time::sleep(PUBLISH_INTERVAL).await;
            let next = self.render();
            self.text.send_if_modified(|text| {
                let differs = *text != next;
                *text = next;
                differs
            });
        }
    }

    /// Stays connected to the server until the task is dropped.
    pub async fn follow(&self) {
        let mut backoff = FIRST_BACKOFF;
        loop {
            let error = match self.connect().await {
                Ok(connection) => {
                    backoff = FIRST_BACKOFF;
                    self.stream(connection).await
                }
                Err(error) => error,
            };
            eprintln!(
                "t3deck: {error}; trying again in {} ms",
                backoff.as_millis()
            );
            self.update(|state| {
                state.link = Link::Error {
                    message: error.to_string(),
                };
            });
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(LAST_BACKOFF);
        }
    }

    async fn connect(&self) -> Result<Connection, Error> {
        // t3wire issues its read-only token only for a server that it finds itself.
        let server_url = match self.upstream.local() {
            Some(_) => None,
            None => self.upstream.server_url.clone(),
        };
        let token = explicit_token(None)?;
        if let (Some(url), None) = (&server_url, &token) {
            return Err(Error::target(format!(
                "no t3 serve of {} runs at {}; start it, or set T3_TOKEN to use another server",
                self.upstream.base_dir.display(),
                origin_text(url)
            )));
        }
        let mut client = Client::new(
            server_url,
            self.upstream.base_dir.clone(),
            Access::Read,
            token,
            false,
        )?;
        let connection = client.connect().await.map_err(|failure| failure.error)?;
        let origin = connection.endpoint.origin.clone();
        let environment = environment(&origin).await.unwrap_or_default();
        self.upstream.set_current(origin.clone());
        self.update(|state| {
            state.server = Some(Server {
                url: origin_text(&origin),
                version: connection.descriptor.server_version.clone(),
                environment_id: environment.environment_id,
                label: environment.label,
            });
        });
        Ok(connection)
    }

    /// Runs one subscription and returns why it ended.
    async fn stream(&self, connection: Connection) -> Error {
        let Connection {
            descriptor,
            mut socket,
            ..
        } = connection;
        match self.receive(&mut socket, &descriptor.capabilities).await {
            Ok(never) => match never {},
            Err(failure) => failure.error,
        }
    }

    async fn receive(
        &self,
        socket: &mut Socket,
        capabilities: &t3wire::server::Capabilities,
    ) -> Result<std::convert::Infallible, Failure> {
        let mut payload = json!({"requestCompletionMarker": true});
        if capabilities.shell_thread_families {
            payload["omitIdleSubagents"] = true.into();
        }
        if capabilities.shell_older_settled {
            payload["omitOlderSettled"] = true.into();
        }
        socket
            .request("orchestration.subscribeShell", payload)
            .await?;
        let mut shell = Some(Shell::default());
        let mut ping = tokio::time::interval(PING_INTERVAL);
        let traffic = socket.traffic();
        loop {
            tokio::select! {
                frames = socket.receive() => for frame in frames? {
                    match frame {
                        Frame::Chunk(items) => {
                            self.update(|state| {
                                // The old list stays visible until the new connection has one.
                                if let Some(shell) = shell.take() {
                                    state.shell = shell;
                                    state.link = Link::Live;
                                }
                                for item in items {
                                    state.shell.apply(item);
                                }
                            });
                            socket.acknowledge().await?;
                        }
                        Frame::Exit(Exit::Failure(failure)) => return Err(failure),
                        Frame::Exit(Exit::Success(_)) => {
                            return Err(Failure::retry(Error::target(
                                "the server ended the subscription",
                            )));
                        }
                    }
                },
                _ = ping.tick() => socket.ping().await?,
                () = Socket::idle(traffic.clone()) => {
                    return Err(Failure::retry(Error::target(
                        "connection lost: the server went silent",
                    )));
                }
            }
        }
    }
}

/// What t3wire leaves out of `/.well-known/t3/environment`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Environment {
    environment_id: Option<String>,
    label: Option<String>,
}

async fn environment(origin: &Url) -> Option<Environment> {
    let url = origin.join("/.well-known/t3/environment").ok()?;
    let client = t3wire::server::http_client().ok()?;
    client.get(url).send().await.ok()?.json().await.ok()
}
