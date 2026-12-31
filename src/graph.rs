//! The GraphQL API of the deck page.

use crate::config::Config;
use crate::deck::random_hex;
use crate::hosts::{Host, RemoteHostInput};
use crate::keys::{
    KeyInput, KeyResolution, KeyStage, Keybindings, KeybindingsCheck, Os, Shortcuts, press,
};
use crate::stream::{EditError, Feed, Server};
use crate::tree::model::Item;
use crate::tree::{Change, Column};
use async_graphql::{
    Context, EmptySubscription, Enum, Object, Request, Result, Schema, SimpleObject, Union,
};
use std::sync::Arc;

/// The operations of the deck page. The live state uses its `State` query, so that the events and
/// the answers have one shape.
const OPERATIONS: &str = include_str!("../frontend/src/api.graphql");

pub type DeckSchema = Schema<Query, Mutation, EmptySubscription>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum ConnectionStatus {
    Connecting,
    Live,
    Error,
}

/// The connection to the primary host.
#[derive(Debug, Clone, SimpleObject)]
pub struct Connection {
    pub status: ConnectionStatus,
    pub message: Option<String>,
}

#[derive(Debug, Clone, SimpleObject)]
pub struct DeckState {
    /// Grows with every change, so that a page can drop an older state that arrives late
    pub revision: u64,
    pub proxy_origin: String,
    pub auto_pair: bool,
    /// Whether this machine can issue a pairing token
    pub can_pair: bool,
    pub connection: Connection,
    pub server: Option<Server>,
    /// The primary host, then the hosts that the embedded T3 Code is connected to, by label
    pub hosts: Vec<Host>,
    /// One column for every level, from the highest one, which shows Root, down to level 1
    pub columns: Vec<Column>,
    /// The level of the active column
    pub focus: u32,
    pub shortcuts: Shortcuts,
    /// The settings in effect
    pub config: Config,
}

/// Settings that were not stored.
#[derive(Debug, Clone, SimpleObject)]
pub struct Rejection {
    pub problems: Vec<String>,
}

#[derive(Union)]
pub enum SaveResult {
    Saved(Box<DeckState>),
    Rejected(Rejection),
}

/// A thread and the host that has it.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct ThreadTarget {
    pub thread_id: String,
    /// Empty while the environment of the primary host is unknown
    pub environment_id: String,
    /// Whether the thread is on the primary host
    pub primary: bool,
}

#[derive(SimpleObject)]
pub struct DeleteFolderResult {
    pub state: DeckState,
    /// The page asks the embedded T3 Code to settle them. They stay hidden meanwhile
    pub settle_threads: Vec<ThreadTarget>,
}

#[derive(SimpleObject)]
pub struct PressedKey {
    pub resolution: KeyResolution,
    /// The thread that the page opens
    pub open_thread: Option<String>,
    /// The host of that thread
    pub open_environment_id: Option<String>,
    pub state: DeckState,
}

#[derive(SimpleObject)]
pub struct Preset {
    pub os: Os,
    /// Modifiers that this system keeps for itself
    pub notes: Vec<&'static str>,
    pub keybindings: Keybindings,
}

fn feed<'a>(context: &Context<'a>) -> Result<&'a Arc<Feed>> {
    context.data::<Arc<Feed>>()
}

fn saved(result: Result<DeckState, EditError>) -> Result<SaveResult> {
    match result {
        Ok(state) => Ok(SaveResult::Saved(Box::new(state))),
        Err(EditError::Rejected(problems)) => Ok(SaveResult::Rejected(Rejection { problems })),
        Err(error) => Err(error.into()),
    }
}

pub struct Query;

#[Object]
impl Query {
    async fn state(&self, context: &Context<'_>) -> Result<DeckState> {
        Ok(feed(context)?.state())
    }

    /// Keybindings to start from
    async fn presets(&self) -> Vec<Preset> {
        let presets = Os::ALL.into_iter().map(|os| Preset {
            os,
            notes: os.notes(),
            keybindings: Keybindings::preset(os),
        });
        presets.collect()
    }

    async fn check_keybindings(&self, keybindings: Keybindings) -> KeybindingsCheck {
        keybindings.check()
    }

    /// What a key would do, without doing it. Invalid keybindings give nothing
    async fn resolve_key(
        &self,
        context: &Context<'_>,
        stage: KeyStage,
        key: KeyInput,
        #[graphql(desc = "Default: the stored ones")] keybindings: Option<Keybindings>,
    ) -> Result<Option<KeyResolution>> {
        let keybindings = match keybindings {
            Some(keybindings) => keybindings,
            None => feed(context)?.keybindings(),
        };
        let keymap = keybindings.keymap().ok();
        Ok(keymap.map(|keymap| press(keymap, stage, &key).1))
    }
}

pub struct Mutation;

#[Object]
impl Mutation {
    /// Runs one key
    async fn press_key(
        &self,
        context: &Context<'_>,
        stage: KeyStage,
        key: KeyInput,
        #[graphql(desc = "The thread that T3 Code shows")] open_thread: Option<String>,
    ) -> Result<PressedKey> {
        feed(context)?
            .press(stage, &key, open_thread)
            .map_err(|problems| problems.join(" ").into())
    }

    /// Selects a folder of a column, which opens it in the column on the right
    async fn select_folder(
        &self,
        context: &Context<'_>,
        level: u32,
        folder_id: String,
    ) -> Result<DeckState> {
        Ok(feed(context)?.choose(level, Item::Folder { id: folder_id }))
    }

    /// Makes the column of a thread active, after the page opened the thread
    async fn open_thread(
        &self,
        context: &Context<'_>,
        level: u32,
        thread_id: String,
    ) -> Result<DeckState> {
        Ok(feed(context)?.choose(level, Item::Thread { id: thread_id }))
    }

    /// Creates a folder at the end of a folder, or of Root without one, and selects it
    async fn create_folder(
        &self,
        context: &Context<'_>,
        parent_id: Option<String>,
        title: String,
    ) -> Result<DeckState> {
        let id = random_hex::<6>()?;
        let create = Change::Create {
            parent: parent_id,
            id,
            title,
        };
        Ok(feed(context)?.change(create)?)
    }

    async fn rename_folder(
        &self,
        context: &Context<'_>,
        id: String,
        title: String,
    ) -> Result<DeckState> {
        Ok(feed(context)?.change(Change::Rename { id, title })?)
    }

    /// Deletes a folder with the folders in it, and names the threads in them that are not settled yet
    async fn delete_folder(&self, context: &Context<'_>, id: String) -> Result<DeleteFolderResult> {
        let (state, settle_threads) = feed(context)?.delete_folder(&id)?;
        Ok(DeleteFolderResult {
            state,
            settle_threads,
        })
    }

    /// Shows threads of a deleted folder again that T3 Code did not settle
    async fn clear_settling(
        &self,
        context: &Context<'_>,
        thread_ids: Vec<String>,
    ) -> Result<DeckState> {
        Ok(feed(context)?.clear_settling(&thread_ids))
    }

    /// Moves a folder with everything in it to the end of a folder, or of Root without a target
    async fn move_folder(
        &self,
        context: &Context<'_>,
        id: String,
        target_parent_id: Option<String>,
    ) -> Result<DeckState> {
        let target = target_parent_id;
        Ok(feed(context)?.change(Change::Move { id, target })?)
    }

    /// Moves a folder one place in its directory. The first and the last place are the ends
    async fn reorder_folder(
        &self,
        context: &Context<'_>,
        id: String,
        #[graphql(desc = "-1 for up, 1 for down")] direction: i32,
    ) -> Result<DeckState> {
        let down = match direction {
            -1 => false,
            1 => true,
            _ => return Err("The direction is -1 for up or 1 for down.".into()),
        };
        Ok(feed(context)?.change(Change::Reorder { id, down })?)
    }

    /// Moves a thread to a folder, or to Root without a target. It stays there from then on
    async fn move_thread(
        &self,
        context: &Context<'_>,
        thread_id: String,
        target_folder_id: Option<String>,
    ) -> Result<DeckState> {
        let file = Change::File {
            thread: thread_id,
            target: target_folder_id,
        };
        Ok(feed(context)?.change(file)?)
    }

    /// Replaces the hosts that the embedded T3 Code is connected to besides the primary one
    async fn sync_remote_hosts(
        &self,
        context: &Context<'_>,
        hosts: Vec<RemoteHostInput>,
    ) -> Result<bool> {
        feed(context)?.sync_remote_hosts(hosts);
        Ok(true)
    }

    /// Applies items of `orchestration.subscribeShell` to a remote host. Unknown hosts and items are
    /// ignored
    async fn apply_remote_host_items(
        &self,
        context: &Context<'_>,
        environment_id: String,
        #[graphql(desc = "One JSON text for every item")] items_json: Vec<String>,
    ) -> Result<bool> {
        let items = items_json
            .iter()
            .filter_map(|text| serde_json::from_str(text).ok())
            .collect();
        feed(context)?.apply_remote_items(&environment_id, items);
        Ok(true)
    }

    async fn save_keybindings(
        &self,
        context: &Context<'_>,
        keybindings: Keybindings,
    ) -> Result<SaveResult> {
        saved(feed(context)?.edit(|config| {
            config.keybindings = keybindings;
            Ok(())
        }))
    }

    async fn save_preferences(
        &self,
        context: &Context<'_>,
        preferences: crate::config::Preferences,
    ) -> Result<DeckState> {
        Ok(feed(context)?.save_preferences(preferences)?)
    }
}

/// The schema without data, which is enough for its SDL.
pub fn sdl() -> String {
    Schema::build(Query, Mutation, EmptySubscription)
        .finish()
        .sdl()
}

pub fn schema(feed: Arc<Feed>) -> DeckSchema {
    Schema::build(Query, Mutation, EmptySubscription)
        .data(feed)
        .limit_depth(32)
        .finish()
}

/// The live state as the JSON text of its GraphQL object.
pub async fn state_text(schema: &DeckSchema) -> String {
    let answer = schema
        .execute(Request::new(OPERATIONS).operation_name("State"))
        .await;
    debug_assert!(answer.errors.is_empty(), "{:?}", answer.errors);
    let data = answer.data.into_json().unwrap_or_default();
    data["state"].to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_committed_schema_is_current() {
        assert!(
            super::sdl() == include_str!("../schema.graphql"),
            "run: t3deck schema get-graphql-schema --output text > schema.graphql"
        );
    }
}
