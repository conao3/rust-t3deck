//! The GraphQL API of the deck page.

use crate::config::{Config, Template};
use crate::hosts::{Host, RemoteHostInput};
use crate::keys::{
    KeyInput, KeyResolution, KeyStage, Keybindings, KeybindingsCheck, Os, Shortcuts, press,
};
use crate::shell::{Indicator, Project};
use crate::stream::{EditError, Feed, Server};
use crate::tree::{Group, GroupColumn};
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
pub struct Thread {
    pub id: String,
    /// The host of the thread, which is a part of its route in T3 Code. Empty while the environment
    /// of the primary host is unknown
    pub environment_id: String,
    /// The label of the host
    pub host: String,
    pub title: String,
    pub indicator: Indicator,
    pub pinned: bool,
    pub settled: bool,
    /// The manual group that lists the thread
    pub group_id: Option<String>,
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
    /// Projects of several hosts with the same title appear once
    pub projects: Vec<Project>,
    /// The group columns, from tier 1
    pub columns: Vec<GroupColumn>,
    /// The thread column
    pub threads: Vec<Thread>,
    /// The active column, from 1. The thread column follows the last group column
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

#[derive(SimpleObject)]
pub struct TemplateInfo {
    pub id: Template,
    pub title: &'static str,
    pub description: &'static str,
    pub groups: Vec<Group>,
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

    /// Trees to start from
    async fn templates(&self) -> Vec<TemplateInfo> {
        let templates = Template::ALL.into_iter().map(|template| TemplateInfo {
            id: template,
            title: template.title(),
            description: template.description(),
            groups: template.groups(),
        });
        templates.collect()
    }

    async fn check_keybindings(&self, keybindings: Keybindings) -> KeybindingsCheck {
        keybindings.check()
    }

    /// Why the groups cannot be stored
    async fn check_groups(&self, mut groups: Vec<Group>) -> Option<String> {
        for group in &mut groups {
            group.normalize();
        }
        crate::tree::problem(&groups)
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

    /// Selects a group, or makes the thread column active for a thread in it when the tier is 0
    async fn select_item(&self, context: &Context<'_>, tier: u32, id: String) -> Result<DeckState> {
        Ok(feed(context)?.select(tier, &id))
    }

    /// Moves a thread to a manual group, or out of every manual group without one
    async fn move_thread(
        &self,
        context: &Context<'_>,
        thread_id: String,
        group_id: Option<String>,
    ) -> Result<DeckState> {
        let edited = feed(context)?.edit(|config| {
            if let Some(id) = &group_id
                && !crate::tree::is_manual(&config.groups, id)
            {
                return Err(vec![format!("{id} is not a manual group.")]);
            }
            config.move_thread(&thread_id, group_id.clone());
            Ok(())
        });
        Ok(edited?)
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

    async fn save_groups(&self, context: &Context<'_>, groups: Vec<Group>) -> Result<SaveResult> {
        saved(feed(context)?.edit(|config| {
            config.groups = groups;
            Ok(())
        }))
    }

    /// Replaces the tree, with its manual assignments
    async fn apply_template(&self, context: &Context<'_>, template: Template) -> Result<DeckState> {
        let edited = feed(context)?.edit(|config| {
            config.groups = template.groups();
            Ok(())
        });
        Ok(edited?)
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
        Ok(feed(context)?.edit(|config| {
            config.preferences = preferences;
            Ok(())
        })?)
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
