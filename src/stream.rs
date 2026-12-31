//! Follows the thread list of the primary host, joins it with the remote hosts, and publishes the
//! result to the deck.

use crate::config::Config;
use crate::graph::{
    Connection as Link, ConnectionStatus, DeckSchema, DeckState, PressedKey, state_text,
};
use crate::hosts::{Merged, Primary, RemoteHostInput, Remotes};
use crate::keys::model::{Action, Direction};
use crate::keys::{KeyInput, KeyStage, Keybindings, press};
use crate::shell::Shell;
use crate::tree::model::{Cursor, Item, Move};
use crate::tree::{self, Change, Deck};
use crate::upstream::{Upstream, origin_text};
use async_graphql::SimpleObject;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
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

/// The `t3 serve` that the deck follows itself, the primary host.
#[derive(Debug, Clone, Default, SimpleObject)]
pub struct Server {
    pub url: String,
    pub version: Option<String>,
    pub environment_id: Option<String>,
    pub label: Option<String>,
}

impl Server {
    /// The label of the host in the sidebar.
    fn host(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.url)
    }
}

fn link(status: ConnectionStatus, message: Option<String>) -> Link {
    Link { status, message }
}

struct State {
    link: Link,
    server: Option<Server>,
    shell: Shell,
    /// The hosts that the embedded T3 Code reports
    remotes: Remotes,
    config: Config,
    /// `--show-settled` or `--no-show-settled`, until the user changes the setting
    show_settled: Option<bool>,
    cursor: Cursor,
    revision: u64,
}

impl State {
    fn shows_settled(&self) -> bool {
        self.show_settled
            .unwrap_or(self.config.preferences.show_settled)
    }

    /// The settings in effect.
    fn config(&self) -> Config {
        let mut config = self.config.clone();
        config.preferences.show_settled = self.shows_settled();
        config
    }

    fn environment_id(&self) -> Option<&str> {
        self.server.as_ref()?.environment_id.as_deref()
    }

    fn merged(&self) -> Merged {
        let primary = Primary {
            environment_id: self.environment_id().unwrap_or_default(),
            label: self.server.as_ref().map_or("", Server::host),
            shell: &self.shell,
        };
        Merged::new(&primary, &self.remotes, self.shows_settled())
    }

    fn deck<'a>(&'a self, merged: &'a Merged) -> Deck<'a> {
        Deck {
            folders: &self.config.folders,
            threads: &merged.threads,
            levels: self.config.preferences.levels,
        }
    }

    /// Moves the cursor and returns the thread to open.
    fn navigate(&mut self, merged: &Merged, current: Option<String>, step: Move) -> Option<String> {
        let cursor = self.cursor.clone();
        let (cursor, open) = self.deck(merged).navigate(cursor, current, step);
        self.cursor = cursor;
        self.revision += 1;
        open
    }
}

/// Why settings were not stored.
#[derive(Debug)]
pub enum EditError {
    Rejected(Vec<String>),
    File(std::io::Error),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected(problems) => f.write_str(&problems.join(" ")),
            Self::File(error) => write!(f, "cannot write the settings: {error}"),
        }
    }
}

/// The settings that a [`Feed`] starts with and where it stores them.
pub struct Settings {
    pub config: Config,
    pub path: PathBuf,
    pub show_settled: Option<bool>,
}

/// The state of the deck: the threads of all hosts, the settings and the selection.
pub struct Feed {
    pub proxy_origin: String,
    pub auto_pair: bool,
    pub upstream: Arc<Upstream>,
    config_path: PathBuf,
    state: Mutex<State>,
    changed: Notify,
    /// A change by the user, which is published at once
    urgent: Notify,
    show_settled: watch::Sender<bool>,
    text: watch::Sender<Arc<str>>,
}

impl Feed {
    pub fn new(
        upstream: Arc<Upstream>,
        proxy_origin: String,
        auto_pair: bool,
        settings: Settings,
    ) -> Self {
        let state = State {
            link: link(ConnectionStatus::Connecting, None),
            server: None,
            shell: Shell::default(),
            remotes: Remotes::default(),
            config: settings.config,
            show_settled: settings.show_settled,
            cursor: tree::top(),
            revision: 0,
        };
        Self {
            proxy_origin,
            auto_pair,
            upstream,
            config_path: settings.path,
            show_settled: watch::Sender::new(state.shows_settled()),
            state: Mutex::new(state),
            changed: Notify::new(),
            urgent: Notify::new(),
            text: watch::Sender::new("".into()),
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<str>> {
        self.text.subscribe()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the deck state")
    }

    pub fn state(&self) -> DeckState {
        let state = self.lock();
        self.render(&state, state.merged())
    }

    pub fn keybindings(&self) -> Keybindings {
        self.lock().config.active_keybindings()
    }

    fn render(&self, state: &State, merged: Merged) -> DeckState {
        let (columns, focus) = state.deck(&merged).columns(&state.cursor);
        DeckState {
            revision: state.revision,
            proxy_origin: self.proxy_origin.clone(),
            auto_pair: self.auto_pair,
            can_pair: self.upstream.local().is_some(),
            connection: state.link.clone(),
            server: state.server.clone(),
            hosts: merged.hosts,
            columns,
            focus,
            shortcuts: state.config.active_keybindings().shortcuts(),
            config: state.config(),
        }
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        change(&mut state);
        state.revision += 1;
        self.changed.notify_one();
    }

    fn publish_now(&self) {
        self.changed.notify_one();
        self.urgent.notify_one();
    }

    /// Runs one key of the deck page or of T3 Code.
    pub fn press(
        &self,
        stage: KeyStage,
        input: &KeyInput,
        current: Option<String>,
    ) -> Result<PressedKey, Vec<String>> {
        let mut state = self.lock();
        let (action, resolution) = press(state.config.active_keybindings().keymap()?, stage, input);
        let step = match action {
            Action::Ignore | Action::Wait | Action::Cancel => None,
            Action::Select { level, slot } => Some(Move::Slot { level, slot }),
            Action::Move { direction } => Some(match direction {
                Direction::Next => Move::Next,
                Direction::Previous => Move::Previous,
                Direction::Parent => Move::Parent,
                Direction::Child => Move::Child,
            }),
        };
        let merged = state.merged();
        let open_thread = step.and_then(|step| {
            self.publish_now();
            state.navigate(&merged, current, step)
        });
        Ok(PressedKey {
            resolution,
            open_environment_id: open_thread
                .as_deref()
                .and_then(|id| merged.environment_of(id)),
            open_thread,
            state: self.render(&state, merged),
        })
    }

    /// Chooses an entry of a column. One that is not there changes nothing.
    pub fn choose(&self, level: u32, item: Item) -> DeckState {
        let mut state = self.lock();
        let merged = state.merged();
        let step = state.deck(&merged).slot(&state.cursor, level, &item);
        if let Some(step) = step {
            state.navigate(&merged, None, step);
            self.publish_now();
        }
        self.render(&state, merged)
    }

    /// Changes the folders and stores them.
    pub fn change(&self, change: Change) -> Result<DeckState, EditError> {
        self.edit_with(|config, cursor| {
            let next = tree::change(&config.folders, change.clone());
            config.folders = next.map_err(|problem| vec![problem])?;
            match &change {
                Change::Create { id, .. } => *cursor = tree::reveal(&config.folders, id),
                // The folders in it take its place, so that a selection below it stays.
                Change::Delete { id } => cursor.path.retain(|selected| selected != id),
                _ => {}
            }
            Ok(())
        })
    }

    /// Replaces the remote hosts by those that the embedded T3 Code is connected to.
    pub fn sync_remote_hosts(&self, hosts: Vec<RemoteHostInput>) {
        self.update(|state| {
            let primary = state.environment_id().map(str::to_string);
            state.remotes.sync(hosts, primary.as_deref());
        });
    }

    /// Applies live items to a remote host. Those of an unknown host are ignored.
    pub fn apply_remote_items(&self, environment_id: &str, items: Vec<Value>) {
        self.update(|state| {
            if let Some(host) = state.remotes.get_mut(environment_id) {
                host.apply(items);
            }
        });
    }

    /// Changes the settings and stores them. A change that cannot be stored has no effect.
    pub fn edit(
        &self,
        change: impl FnOnce(&mut Config) -> Result<(), Vec<String>>,
    ) -> Result<DeckState, EditError> {
        self.edit_with(|config, _| change(config))
    }

    fn edit_with(
        &self,
        change: impl FnOnce(&mut Config, &mut Cursor) -> Result<(), Vec<String>>,
    ) -> Result<DeckState, EditError> {
        let mut state = self.lock();
        let mut config = state.config();
        let mut cursor = state.cursor.clone();
        change(&mut config, &mut cursor).map_err(EditError::Rejected)?;
        let config = config.validated().map_err(EditError::Rejected)?;
        // A flag of this run is stored only when the user changes the setting.
        let mut stored = config.clone();
        let changed = config.preferences.show_settled != state.shows_settled();
        if !changed {
            stored.preferences.show_settled = state.config.preferences.show_settled;
        }
        stored.save(&self.config_path).map_err(EditError::File)?;
        if changed {
            state.show_settled = None;
        }
        state.config = stored;
        state.cursor = cursor;
        state.revision += 1;
        self.show_settled.send_if_modified(|shown| {
            let next = state.shows_settled();
            std::mem::replace(shown, next) != next
        });
        self.publish_now();
        Ok(self.render(&state, state.merged()))
    }

    pub async fn publish_once(&self, schema: &DeckSchema) {
        let next: Arc<str> = state_text(schema).await.into();
        self.text.send_if_modified(|text| {
            let differs = *text != next;
            *text = next;
            differs
        });
    }

    /// Publishes changes. Those of the server are joined to at most one publication per interval.
    pub async fn publish(&self, schema: DeckSchema) {
        loop {
            self.changed.notified().await;
            tokio::select! {
                () = tokio::time::sleep(PUBLISH_INTERVAL) => {}
                () = self.urgent.notified() => {}
            }
            self.publish_once(&schema).await;
        }
    }

    /// Stays connected to the server until the task is dropped.
    pub async fn follow(&self) {
        let mut backoff = FIRST_BACKOFF;
        loop {
            let error = match self.connect().await {
                Ok(connection) => {
                    backoff = FIRST_BACKOFF;
                    match self.stream(connection).await {
                        Ok(()) => continue,
                        Err(error) => error,
                    }
                }
                Err(error) => error,
            };
            eprintln!(
                "t3deck: {error}; trying again in {} ms",
                backoff.as_millis()
            );
            self.update(|state| {
                state.link = link(ConnectionStatus::Error, Some(error.to_string()));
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

    /// Runs one subscription. It ends without an error when the settings ask for another one.
    async fn stream(&self, connection: Connection) -> Result<(), Error> {
        let Connection {
            descriptor,
            mut socket,
            ..
        } = connection;
        self.receive(&mut socket, &descriptor.capabilities)
            .await
            .map_err(|failure| failure.error)
    }

    async fn receive(
        &self,
        socket: &mut Socket,
        capabilities: &t3wire::server::Capabilities,
    ) -> Result<(), Failure> {
        let mut payload = json!({"requestCompletionMarker": true});
        if capabilities.shell_thread_families {
            payload["omitIdleSubagents"] = true.into();
        }
        let mut show_settled = self.show_settled.subscribe();
        let omits_settled = capabilities.shell_older_settled && !*show_settled.borrow_and_update();
        if omits_settled {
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
                                    state.link = link(ConnectionStatus::Live, None);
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
                Ok(()) = show_settled.changed() => {
                    if omits_settled && *show_settled.borrow_and_update() {
                        return Ok(());
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Awaiting;

    fn feed(directory: &tempfile::TempDir) -> Feed {
        let upstream = Arc::new(Upstream::new(None, "/nonexistent".into()));
        let settings = Settings {
            config: Config::default(),
            path: directory.path().join("config.toml"),
            show_settled: Some(true),
        };
        let feed = Feed::new(upstream, "http://127.0.0.1:1".into(), false, settings);
        let thread = |id: &str, title: &str, minute: u32, settled: Option<&str>| {
            json!({
                "id": id, "title": title, "status": "completed",
                "updatedAt": format!("2026-01-01T00:{minute:02}:00.000Z"), "settledOverride": settled,
            })
        };
        feed.update(|state| {
            state.shell.apply(json!({"kind": "snapshot", "snapshot": {
                "snapshotSequence": 1,
                "threads": [
                    thread("a", "Newest", 3, None),
                    thread("b", "Nightly", 2, None),
                    thread("c", "Old", 1, Some("settled")),
                ],
            }}));
        });
        feed
    }

    /// The threads in the column of a level, from 1.
    fn ids(state: &DeckState, level: usize) -> Vec<&str> {
        let column = &state.columns[state.columns.len() - level];
        column
            .threads
            .iter()
            .map(|thread| thread.id.as_str())
            .collect()
    }

    fn create(feed: &Feed, parent: Option<&str>, id: &str) -> DeckState {
        let create = Change::Create {
            parent: parent.map(str::to_string),
            id: id.into(),
            title: id.to_uppercase(),
        };
        feed.change(create).unwrap()
    }

    fn file(feed: &Feed, thread: &str, target: Option<&str>) -> DeckState {
        let file = Change::File {
            thread: thread.into(),
            target: target.map(str::to_string),
        };
        feed.change(file).unwrap()
    }

    fn digit(digit: u32, ctrl: bool, alt: bool) -> KeyInput {
        KeyInput {
            code: format!("Digit{digit}"),
            ctrl,
            alt,
            ..KeyInput::default()
        }
    }

    #[test]
    fn keys_reach_folders_and_threads() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        let press = |stage, input| feed.press(stage, &input, Some("a".into())).unwrap();
        // Root is level 2, and its threads have slots although no folder exists.
        let opened = press(KeyStage::IDLE, digit(2, false, true));
        assert_eq!(opened.open_thread.as_deref(), Some("b"));
        assert_eq!(opened.state.focus, 2);
        assert_eq!(
            press(KeyStage::IDLE, digit(1, true, false)).open_thread,
            None
        );
        create(&feed, None, "work");
        file(&feed, "b", Some("work"));
        let state = feed.state();
        assert_eq!(
            (ids(&state, 2), ids(&state, 1)),
            (vec!["a", "c"], vec!["b"])
        );
        assert_eq!(state.columns[1].title, "WORK");
        assert_eq!(
            state.columns[1].threads[0].folder_id.as_deref(),
            Some("work")
        );
        // The folder takes the first slot of Root.
        assert_eq!(
            press(KeyStage::IDLE, digit(2, false, true))
                .open_thread
                .as_deref(),
            Some("a")
        );
        let below = press(KeyStage::IDLE, digit(1, true, false));
        assert_eq!(below.open_thread.as_deref(), Some("b"));
        assert_eq!(below.state.focus, 1);
        let next = KeyInput {
            key: "n".into(),
            ctrl: true,
            alt: true,
            ..KeyInput::default()
        };
        assert_eq!(
            feed.press(KeyStage::IDLE, &next, Some("b".into()))
                .unwrap()
                .open_thread
                .as_deref(),
            Some("b")
        );
        let slot = KeyStage {
            awaiting: Awaiting::Slot,
            level: 2,
        };
        assert_eq!(
            press(slot, digit(3, false, false)).open_thread.as_deref(),
            Some("c")
        );
        // Level 3 has no column, so that its keys stay with T3 Code.
        assert!(
            press(KeyStage::IDLE, digit(1, true, true))
                .resolution
                .ignored
        );
        let state = feed.choose(2, Item::Thread { id: "c".into() });
        assert_eq!(state.focus, 2);
    }

    #[test]
    fn folders_keep_a_useful_selection() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        let selected = |state: &DeckState| {
            let ids = state.columns.iter();
            ids.filter_map(|column| column.selected_folder_id.clone())
                .collect::<Vec<_>>()
        };
        create(&feed, None, "work");
        let state = create(&feed, Some("work"), "front");
        assert_eq!(selected(&state), ["work", "front"]);
        assert_eq!(state.focus, 1);
        file(&feed, "a", Some("front"));
        file(&feed, "b", Some("work"));
        let state = feed.edit(|config| {
            config.preferences.levels = 3;
            Ok(())
        });
        let state = state.unwrap();
        assert_eq!(state.focus, 2, "the same directory stays active");
        assert_eq!(ids(&state, 1), ["a"]);
        let state = feed.change(Change::Delete { id: "work".into() }).unwrap();
        assert_eq!(selected(&state), ["front"]);
        assert_eq!(ids(&state, 3), ["b", "c"]);
        assert_eq!(ids(&state, 2), ["a"]);
        let state = feed.change(Change::Delete { id: "front".into() });
        assert_eq!(ids(&state.unwrap(), 3), ["a", "b", "c"]);
        let refused = feed.change(Change::Delete { id: "gone".into() });
        assert!(matches!(refused, Err(EditError::Rejected(_))));
    }

    #[test]
    fn threads_of_every_host_open_on_their_host() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        feed.update(|state| {
            state.server = Some(Server {
                url: "http://127.0.0.1:1".into(),
                environment_id: Some("alpha-id".into()),
                label: Some("alpha".into()),
                ..Server::default()
            });
        });
        let host = |id: &str, thread: &str| RemoteHostInput {
            environment_id: id.into(),
            label: "beta".into(),
            snapshot_json: Some(
                json!({
                    "snapshotSequence": 1,
                    "threads": [{
                        "id": thread, "title": thread, "status": "completed",
                        "updatedAt": "2026-01-01T00:02:30.000Z",
                    }],
                })
                .to_string(),
            ),
        };
        feed.sync_remote_hosts(vec![host("beta-id", "r"), host("alpha-id", "stale")]);
        let state = feed.state();
        assert_eq!(ids(&state, 2), ["a", "r", "b", "c"]);
        let hosts: Vec<_> = state
            .hosts
            .iter()
            .map(|host| (host.label.as_str(), host.primary, host.thread_count))
            .collect();
        assert_eq!(hosts, [("alpha", true, 3), ("beta", false, 1)]);

        let open = |slot| {
            let pressed = feed.press(KeyStage::IDLE, &digit(slot, false, true), None);
            let pressed = pressed.unwrap();
            (pressed.open_thread, pressed.open_environment_id)
        };
        assert_eq!(open(2), (Some("r".into()), Some("beta-id".into())));
        assert_eq!(open(3), (Some("b".into()), Some("alpha-id".into())));
        assert_eq!(open(9), (None, None));

        let removed =
            json!({"kind": "thread.removed", "sequence": 2, "location": "active", "threadId": "r"});
        feed.apply_remote_items("alpha-id", vec![removed.clone()]);
        feed.apply_remote_items("unknown", vec![removed.clone()]);
        assert_eq!(ids(&feed.state(), 2), ["a", "r", "b", "c"]);
        feed.apply_remote_items("beta-id", vec![removed]);
        assert_eq!(ids(&feed.state(), 2), ["a", "b", "c"]);
        // The thread of a host that is away keeps its folder.
        create(&feed, None, "far");
        file(&feed, "r", Some("far"));
        feed.sync_remote_hosts(vec![]);
        assert_eq!(feed.state().config.folders[0].threads, ["r"]);
        assert_eq!(feed.state().hosts.len(), 1);
    }

    #[test]
    fn a_flag_applies_to_one_run_until_the_user_changes_the_setting() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        let path = directory.path().join("config.toml");
        assert_eq!(ids(&feed.state(), 2), ["a", "b", "c"]);
        let state = create(&feed, None, "work");
        assert!(state.config.preferences.show_settled);
        assert!(!Config::load(&path).unwrap().preferences.show_settled);
        let edited = feed.edit(|config| {
            config.preferences.show_settled = false;
            Ok(())
        });
        assert_eq!(ids(&edited.unwrap(), 2), ["a", "b"]);
        assert!(!*feed.show_settled.borrow());
    }

    #[test]
    fn settings_that_cannot_be_written_do_not_apply() {
        let directory = tempfile::tempdir().unwrap();
        let mut feed = feed(&directory);
        feed.config_path = "/dev/null/config.toml".into();
        let before = feed.state();
        let result = feed.change(Change::Create {
            parent: None,
            id: "work".into(),
            title: "Work".into(),
        });
        assert!(matches!(result, Err(EditError::File(_))));
        let after = feed.state();
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.config, before.config);
    }
}
