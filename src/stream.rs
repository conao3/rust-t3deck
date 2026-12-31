//! Follows the thread list of the primary host, joins it with the remote hosts, and publishes the
//! result to the deck.

use crate::config::{Config, Preferences, check_levels};
use crate::deck::random_hex;
use crate::graph::{
    Connection as Link, ConnectionStatus, DeckSchema, DeckState, PressedKey, ThreadTarget,
    state_text,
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
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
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
/// How long the threads of a deleted folder stay hidden while T3 Code settles them. They show again
/// when it does not answer.
const SETTLING: Duration = Duration::from_secs(15);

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
    /// The threads of deleted folders that T3 Code is settling, and since when
    settling: HashMap<String, Instant>,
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

    fn primary(&self) -> Primary<'_> {
        Primary {
            environment_id: self.environment_id().unwrap_or_default(),
            label: self.server.as_ref().map_or("", Server::host),
            shell: &self.shell,
        }
    }

    fn merged(&self) -> Merged {
        let shows_settled = self.shows_settled();
        let is_settling = |id: &str| {
            let since = self.settling.get(id);
            !shows_settled && since.is_some_and(|since| since.elapsed() < SETTLING)
        };
        Merged::new(&self.primary(), &self.remotes, shows_settled, is_settling)
    }

    /// Forgets the threads that are settled or gone, and those that took too long.
    fn prune_settling(&mut self) {
        if self.settling.is_empty() {
            return;
        }
        let open = Merged::new(&self.primary(), &self.remotes, false, |_| false).threads;
        let open: HashSet<String> = open.into_iter().map(|thread| thread.id).collect();
        self.settling
            .retain(|id, since| since.elapsed() < SETTLING && open.contains(id));
    }

    fn deck<'a>(&self, merged: &'a Merged) -> Deck<'a> {
        Deck {
            tree: self.config.tree(),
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
        let levels = settings.config.preferences.levels;
        let state = State {
            link: link(ConnectionStatus::Connecting, None),
            server: None,
            shell: Shell::default(),
            remotes: Remotes::default(),
            cursor: tree::initial_cursor(settings.config.tree(), levels),
            config: settings.config,
            show_settled: settings.show_settled,
            settling: HashMap::new(),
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
        state.prune_settling();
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
            let next = tree::change(&config.tree(), change.clone());
            let next = next.map_err(|problem| vec![problem])?;
            if let Change::Create { id, .. } = &change {
                *cursor = tree::reveal(&next, id);
            }
            config.set_tree(next);
            Ok(())
        })
    }

    /// Deletes a folder with everything in it. The threads that this returns are hidden until T3 Code
    /// settled them.
    pub fn delete_folder(&self, id: &str) -> Result<(DeckState, Vec<ThreadTarget>), EditError> {
        let mut state = self.lock();
        state.prune_settling();
        let merged = state.merged();
        let deck = state.deck(&merged);
        let (tree, leaving) = deck
            .delete(id)
            .map_err(|problem| EditError::Rejected(vec![problem]))?;
        let primary = state.environment_id().unwrap_or_default();
        let targets: Vec<_> = leaving
            .into_iter()
            .map(|thread| ThreadTarget {
                thread_id: thread.id.clone(),
                environment_id: thread.environment_id.clone(),
                primary: thread.environment_id == primary,
            })
            .collect();
        let mut config = state.config();
        config.set_tree(tree);
        let mut cursor = state.cursor.clone();
        if let Some(index) = cursor.path.iter().position(|selected| selected == id) {
            cursor.path.truncate(index);
        }
        self.store(&mut state, config, cursor)?;
        let now = Instant::now();
        let ids = targets.iter().map(|target| target.thread_id.clone());
        state.settling.extend(ids.map(|id| (id, now)));
        Ok((self.render(&state, state.merged()), targets))
    }

    /// Shows threads again that T3 Code did not settle.
    pub fn clear_settling(&self, thread_ids: &[String]) -> DeckState {
        let mut state = self.lock();
        for id in thread_ids {
            state.settling.remove(id);
        }
        state.revision += 1;
        self.publish_now();
        self.render(&state, state.merged())
    }

    /// Stores preferences. Another number of levels adds or removes folders on the left.
    pub fn save_preferences(&self, preferences: Preferences) -> Result<DeckState, EditError> {
        self.edit_with(|config, cursor| {
            let (from, to) = (config.preferences.levels, preferences.levels);
            let releveled = check_levels(to).and_then(|()| {
                tree::relevel(config.tree(), cursor.clone(), from, to, random_hex::<6>)
            });
            let (tree, next) = releveled.map_err(|problem| vec![problem])?;
            config.set_tree(tree);
            config.preferences = preferences;
            *cursor = next;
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
        self.store(&mut state, config, cursor)?;
        Ok(self.render(&state, state.merged()))
    }

    /// Checks and stores settings, and applies them afterwards.
    fn store(&self, state: &mut State, config: Config, cursor: Cursor) -> Result<(), EditError> {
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
        Ok(())
    }

    /// Waits until a thread was hidden for too long.
    async fn settling_expires(&self) {
        let since = self.lock().settling.values().min().copied();
        match since {
            Some(since) => tokio::time::sleep_until((since + SETTLING).into()).await,
            None => std::future::pending().await,
        }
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
            tokio::select! {
                () = self.changed.notified() => {}
                () = self.settling_expires() => {
                    self.update(|_| {});
                    self.changed.notified().await;
                }
            }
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

    fn delete(feed: &Feed, id: &str) -> (DeckState, Vec<String>) {
        let (state, targets) = feed.delete_folder(id).unwrap();
        let targets = targets.into_iter().map(|target| target.thread_id);
        (state, targets.collect())
    }

    fn levels(feed: &Feed, levels: u8) -> Result<DeckState, EditError> {
        let mut preferences = feed.state().config.preferences;
        preferences.levels = levels;
        feed.save_preferences(preferences)
    }

    /// The titles of the selected folders, from the left.
    fn selected(state: &DeckState) -> Vec<&str> {
        let selected = state.columns.iter().filter_map(|column| {
            let id = column.selected_folder_id.as_ref()?;
            column.folders.iter().find(|folder| folder.id == *id)
        });
        selected.map(|folder| folder.title.as_str()).collect()
    }

    #[test]
    fn keys_reach_folders_and_threads() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        let press = |stage, input| feed.press(stage, &input, Some("a".into())).unwrap();
        // The first start shows all threads in the folder on the right.
        let state = feed.state();
        assert_eq!((selected(&state), state.focus), (vec!["Inbox"], 1));
        let opened = press(KeyStage::IDLE, digit(1, true, false));
        assert_eq!(opened.open_thread.as_deref(), Some("a"));
        assert_eq!(
            opened.state.columns[1].threads[0].folder_id.as_deref(),
            Some("inbox")
        );
        create(&feed, None, "work");
        file(&feed, "b", Some("work"));
        file(&feed, "a", None);
        let state = feed.state();
        assert_eq!((ids(&state, 2), ids(&state, 1)), (vec!["a"], vec!["b"]));
        assert_eq!(state.columns[0].title, "Level 2");
        assert_eq!(state.columns[1].title, "WORK");
        // The folders take the first slots of Root.
        assert_eq!(
            press(KeyStage::IDLE, digit(3, false, true))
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
        let inbox = press(slot, digit(1, false, false));
        assert_eq!(ids(&inbox.state, 1), ["c"], "unfiled threads stay there");
        // Level 3 has no column, so that its keys stay with T3 Code.
        assert!(
            press(KeyStage::IDLE, digit(1, true, true))
                .resolution
                .ignored
        );
        let state = feed.choose(2, Item::Thread { id: "a".into() });
        assert_eq!(state.focus, 2);
    }

    #[test]
    fn levels_wrap_and_unwrap_what_the_columns_show() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        create(&feed, None, "work");
        file(&feed, "b", Some("work"));
        let before = feed.state();
        let state = levels(&feed, 3).unwrap();
        assert_eq!(state.columns[0].title, "Level 3");
        assert_eq!(selected(&state), ["Inbox", "WORK"]);
        assert_eq!(
            state.columns[1].directory_id,
            state.columns[0].selected_folder_id
        );
        assert_eq!(state.focus, before.focus);
        assert_eq!(ids(&state, 1), ["b"]);
        let titles = |column: &tree::Column| {
            let titles = column.folders.iter().map(|folder| folder.title.clone());
            titles.collect::<Vec<_>>()
        };
        assert_eq!(titles(&state.columns[1]), ["Inbox", "WORK"]);
        let state = levels(&feed, 2).unwrap();
        assert_eq!(state.config, before.config);
        assert_eq!(selected(&state), ["WORK"]);
        // Two folders in Root stay with one level, and one level more wraps them.
        let state = levels(&feed, 1).unwrap();
        assert_eq!(state.config.folders, before.config.folders);
        assert_eq!(state.columns.len(), 1);
        for refused in [0, 9, 255] {
            let error = levels(&feed, refused).unwrap_err().to_string();
            assert!(error.contains("from 1 to 8 levels"), "{error}");
        }
        create(&feed, Some("work"), "front");
        let stored = feed.state().config;
        let error = levels(&feed, 8).unwrap_err().to_string();
        assert!(error.contains("up to 7 deep"), "{error}");
        assert_eq!(feed.state().config, stored);
        assert_eq!(levels(&feed, 6).unwrap().columns.len(), 6);
    }

    #[test]
    fn a_single_folder_goes_with_its_level() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        let state = levels(&feed, 1).unwrap();
        assert_eq!(state.config.default_folder_id, None);
        assert_eq!((ids(&state, 1), state.focus), (vec!["a", "b", "c"], 1));
        let state = levels(&feed, 2).unwrap();
        assert_eq!((selected(&state), state.focus), (vec!["Inbox"], 1));
        assert_eq!(ids(&state, 1), ["a", "b", "c"]);
    }

    /// The feed hides settled threads, so that it hides those that are about to be settled too.
    fn hide_settled(feed: &Feed) {
        feed.update(|state| state.show_settled = Some(false));
    }

    #[test]
    fn a_deleted_folder_takes_everything_with_it() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        hide_settled(&feed);
        create(&feed, None, "work");
        create(&feed, Some("work"), "front");
        file(&feed, "a", Some("front"));
        file(&feed, "c", Some("work"));
        let state = levels(&feed, 3).unwrap();
        assert_eq!(selected(&state), ["Inbox", "WORK", "FRONT"]);
        let (state, targets) = delete(&feed, "work");
        assert_eq!(targets, ["a"], "a settled thread needs nothing");
        assert_eq!(selected(&state), ["Inbox"]);
        assert_eq!(state.columns[1].folders.len(), 1);
        let stored = Config::load(&directory.path().join("config.toml")).unwrap();
        assert_eq!(stored.folders[0].folders.len(), 1);
        assert!(matches!(
            feed.delete_folder("work"),
            Err(EditError::Rejected(_))
        ));

        // The unfiled threads go with their folder, and the later ones are in the directory above.
        let (state, targets) = delete(&feed, "inbox");
        assert_eq!(targets, ["b"]);
        let above = state.config.folders[0].id.clone();
        assert_eq!(state.config.default_folder_id, Some(above.clone()));
        let state = feed.clear_settling(&["a".into(), "b".into()]);
        assert_eq!(ids(&state, 2), ["a", "b"]);
        let (state, targets) = delete(&feed, &above);
        assert_eq!(targets, ["a", "b"]);
        assert_eq!(state.config.default_folder_id, None);
        assert!(state.columns[0].folders.is_empty() && ids(&state, 3).is_empty());
        assert_eq!(state.focus, 3);
    }

    #[test]
    fn threads_stay_hidden_only_while_they_settle() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        hide_settled(&feed);
        assert_eq!(delete(&feed, "inbox").1, ["a", "b"]);
        let update = |sequence: u64, id: &str, settled: Option<&str>| {
            let thread = json!({
                "id": id, "title": id, "status": "completed",
                "updatedAt": "2026-01-01T00:00:00.000Z", "settledOverride": settled,
            });
            let item = json!({
                "kind": "thread.updated", "sequence": sequence, "location": "active", "thread": thread,
            });
            feed.update(|state| state.shell.apply(item));
        };
        update(2, "a", None);
        assert!(ids(&feed.state(), 2).is_empty());
        update(3, "a", Some("settled"));
        assert_eq!(feed.lock().settling.len(), 1);
        update(4, "a", None);
        assert_eq!(ids(&feed.state(), 2), ["a"], "the user wants it back");
        let long_ago = Instant::now().checked_sub(SETTLING).unwrap();
        feed.lock().settling.insert("b".into(), long_ago);
        assert_eq!(ids(&feed.state(), 2), ["b", "a"]);
        feed.update(|_| {});
        assert!(feed.lock().settling.is_empty());
        // With settled threads in the list, nothing has to hide.
        feed.update(|state| state.show_settled = Some(true));
        create(&feed, None, "work");
        file(&feed, "b", Some("work"));
        let (state, targets) = delete(&feed, "work");
        assert_eq!(targets, ["b"]);
        assert_eq!(ids(&state, 2), ["b", "c", "a"]);
    }

    #[tokio::test]
    async fn a_thread_that_does_not_settle_shows_again() {
        let directory = tempfile::tempdir().unwrap();
        let feed = Arc::new(feed(&directory));
        hide_settled(&feed);
        delete(&feed, "inbox");
        let soon = Instant::now().checked_sub(SETTLING - Duration::from_millis(300));
        for since in feed.lock().settling.values_mut() {
            *since = soon.unwrap();
        }
        let mut text = feed.subscribe();
        let schema = crate::graph::schema(feed.clone());
        let publisher = feed.clone();
        let publisher = tokio::spawn(async move { publisher.publish(schema).await });
        let shows = text.wait_for(|text| text.contains("Newest"));
        let shows = tokio::time::timeout(Duration::from_secs(5), shows);
        assert!(shows.await.unwrap().is_ok());
        publisher.abort();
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
        assert_eq!(ids(&state, 1), ["a", "r", "b", "c"]);
        let hosts: Vec<_> = state
            .hosts
            .iter()
            .map(|host| (host.label.as_str(), host.primary, host.thread_count))
            .collect();
        assert_eq!(hosts, [("alpha", true, 3), ("beta", false, 1)]);

        let open = |slot| {
            let pressed = feed.press(KeyStage::IDLE, &digit(slot, true, false), None);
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
        assert_eq!(ids(&feed.state(), 1), ["a", "r", "b", "c"]);
        feed.apply_remote_items("beta-id", vec![removed]);
        assert_eq!(ids(&feed.state(), 1), ["a", "b", "c"]);
        // The thread of a host that is away keeps its folder.
        create(&feed, None, "far");
        file(&feed, "r", Some("far"));
        feed.sync_remote_hosts(vec![]);
        assert_eq!(feed.state().config.folders[1].threads, ["r"]);
        assert_eq!(feed.state().hosts.len(), 1);
        // Each thread of a deleted folder is settled on its own host.
        feed.sync_remote_hosts(vec![host("beta-id", "r")]);
        file(&feed, "b", Some("far"));
        let (_, targets) = feed.delete_folder("far").unwrap();
        let target = |thread: &str, environment: &str, primary| ThreadTarget {
            thread_id: thread.into(),
            environment_id: environment.into(),
            primary,
        };
        assert_eq!(
            targets,
            [target("r", "beta-id", false), target("b", "alpha-id", true)]
        );
    }

    #[test]
    fn a_flag_applies_to_one_run_until_the_user_changes_the_setting() {
        let directory = tempfile::tempdir().unwrap();
        let feed = feed(&directory);
        let path = directory.path().join("config.toml");
        assert_eq!(ids(&feed.state(), 1), ["a", "b", "c"]);
        let state = create(&feed, None, "work");
        assert!(state.config.preferences.show_settled);
        assert!(!Config::load(&path).unwrap().preferences.show_settled);
        let edited = feed.edit(|config| {
            config.preferences.show_settled = false;
            Ok(())
        });
        edited.unwrap();
        let folder = Item::Folder { id: "inbox".into() };
        assert_eq!(ids(&feed.choose(2, folder), 1), ["a", "b"]);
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
