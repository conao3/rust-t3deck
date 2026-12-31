//! The projects and threads of a host, reduced to what the sidebar shows.

use async_graphql::{Enum, SimpleObject};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use t3wire::resume::model::{self as resume, Action, Cursor, Frame};

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, Deserialize)]
pub struct Project {
    pub id: String,
    pub title: String,
    /// The host of the project, set when the hosts are merged
    #[graphql(skip)]
    #[serde(skip)]
    pub environment_id: String,
    #[graphql(skip)]
    #[serde(default, rename = "archivedAt")]
    archived_at: Option<String>,
}

#[cfg(test)]
impl Project {
    pub fn new(environment_id: &str, id: &str, title: &str) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            environment_id: environment_id.into(),
            archived_at: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Enum)]
pub enum Indicator {
    /// A question or an approval waits for the user.
    Input,
    Working,
    Failed,
    /// Finished since the user last opened the thread.
    Done,
    Idle,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Lineage {
    relationship_to_parent: Option<String>,
    side_chat: Option<bool>,
    workflow_step: Option<bool>,
}

/// The fields of `OrchestrationV2ThreadShell` that this program reads.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Thread {
    id: String,
    project_id: String,
    title: String,
    status: String,
    #[serde(default)]
    lineage: Lineage,
    #[serde(default)]
    pending_runtime_request: Option<Value>,
    #[serde(default)]
    activity_run_status: Option<String>,
    #[serde(default)]
    latest_run_completed_at: Option<String>,
    #[serde(default)]
    last_visited_at: Option<String>,
    #[serde(default)]
    latest_user_message_at: Option<String>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    pinned_at: Option<String>,
    #[serde(default)]
    settled_override: Option<String>,
    #[serde(default)]
    archived_at: Option<String>,
    #[serde(default)]
    deleted_at: Option<String>,
}

impl Thread {
    fn is_listed(&self) -> bool {
        self.lineage.relationship_to_parent.as_deref() != Some("subagent")
            && self.lineage.side_chat != Some(true)
            && self.lineage.workflow_step != Some(true)
            && self.archived_at.is_none()
            && self.deleted_at.is_none()
    }

    fn is_settled(&self) -> bool {
        self.settled_override.as_deref() == Some("settled")
    }

    fn indicator(&self) -> Indicator {
        const WORKING: [&str; 5] = ["queued", "preparing", "starting", "running", "waiting"];
        if self.pending_runtime_request.is_some() {
            Indicator::Input
        } else if self.activity_run_status.is_some() || WORKING.contains(&self.status.as_str()) {
            Indicator::Working
        } else if self.status == "failed" {
            Indicator::Failed
        } else if self.latest_run_completed_at.is_some()
            && self.latest_run_completed_at > self.last_visited_at
        {
            // Both are UTC times in one ISO 8601 format, so text order is time order.
            Indicator::Done
        } else {
            Indicator::Idle
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRow {
    pub id: String,
    /// The host of the thread and its label, set when the hosts are merged
    pub environment_id: String,
    pub host: String,
    pub project_id: String,
    pub title: String,
    pub indicator: Indicator,
    pub pinned: bool,
    pub settled: bool,
    /// The time of the latest conversation. All hosts use UTC times in one ISO 8601 format
    pub latest: String,
}

/// Pinned threads first, then the latest conversation.
pub fn sort(threads: &mut [ThreadRow]) {
    threads.sort_by(|a, b| {
        (b.pinned, &b.latest)
            .cmp(&(a.pinned, &a.latest))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// The state of `orchestration.subscribeShell` on one connection.
pub struct Shell {
    projects: Vec<Project>,
    threads: HashMap<String, Thread>,
    cursor: Cursor,
}

impl Default for Shell {
    fn default() -> Self {
        Self {
            projects: Vec::new(),
            threads: HashMap::new(),
            cursor: resume::start(None),
        }
    }
}

fn list<T: serde::de::DeserializeOwned>(value: &mut Value) -> Vec<T> {
    match value.take() {
        // An entry of an unknown shape is left out instead of losing the whole list.
        Value::Array(values) => values
            .into_iter()
            .filter_map(|value| serde_json::from_value(value).ok())
            .collect(),
        _ => Vec::new(),
    }
}

impl Shell {
    fn receive(&mut self, frame: Frame) -> Action {
        let (cursor, action) = resume::receive(self.cursor.clone(), frame);
        self.cursor = cursor;
        action
    }

    /// Applies one stream item. Unknown kinds are ignored.
    pub fn apply(&mut self, mut item: Value) {
        let kind = item["kind"].as_str().unwrap_or_default().to_string();
        if kind == "snapshot" {
            let Some(sequence) = item["snapshot"]["snapshotSequence"].as_u64() else {
                return;
            };
            // This key marks a refresh of the repository identities. It carries no threads and only
            // the projects of the refreshed roots, and the sidebar shows no identities.
            let frame = if item.get("resolvedRepositoryIdentityRoots").is_some() {
                Frame::EnrichmentSnapshot { sequence }
            } else {
                Frame::NormalSnapshot { sequence }
            };
            if self.receive(frame) == Action::Reset {
                self.projects = list(&mut item["snapshot"]["projects"]);
                self.threads = list::<Thread>(&mut item["snapshot"]["threads"])
                    .into_iter()
                    .map(|thread| (thread.id.clone(), thread))
                    .collect();
            }
            return;
        }
        let Some(sequence) = item["sequence"].as_u64() else {
            return;
        };
        if self.receive(Frame::Event { sequence }) != Action::Emit {
            return;
        }
        match kind.as_str() {
            "project.updated" => {
                if let Ok(project) = serde_json::from_value::<Project>(item["project"].take()) {
                    match self
                        .projects
                        .iter_mut()
                        .find(|known| known.id == project.id)
                    {
                        Some(known) => *known = project,
                        None => self.projects.push(project),
                    }
                }
            }
            "project.removed" => {
                self.projects
                    .retain(|project| item["projectId"] != project.id.as_str());
            }
            "thread.updated" => {
                let archived = item["location"] == "archive";
                if let Ok(thread) = serde_json::from_value::<Thread>(item["thread"].take()) {
                    if archived {
                        self.threads.remove(&thread.id);
                    } else {
                        self.threads.insert(thread.id.clone(), thread);
                    }
                }
            }
            // Archiving removes the thread from one list and adds it to the other.
            "thread.removed" if item["location"] != "archive" => {
                if let Some(id) = item["threadId"].as_str() {
                    self.threads.remove(id);
                }
            }
            _ => {}
        }
    }

    pub fn projects(&self) -> Vec<Project> {
        self.projects
            .iter()
            .filter(|project| project.archived_at.is_none())
            .cloned()
            .collect()
    }

    pub fn threads(&self, show_settled: bool) -> Vec<ThreadRow> {
        let shown = |thread: &&Thread| thread.is_listed() && (show_settled || !thread.is_settled());
        let threads = self.threads.values().filter(shown);
        let mut threads: Vec<ThreadRow> = threads
            .map(|thread| ThreadRow {
                id: thread.id.clone(),
                environment_id: String::new(),
                host: String::new(),
                project_id: thread.project_id.clone(),
                title: thread.title.clone(),
                indicator: thread.indicator(),
                pinned: thread.pinned_at.is_some(),
                settled: thread.is_settled(),
                latest: thread
                    .latest_user_message_at
                    .as_ref()
                    .unwrap_or(&thread.updated_at)
                    .clone(),
            })
            .collect();
        sort(&mut threads);
        threads
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn thread(id: &str, at: &str, extra: Value) -> Value {
        let mut thread = json!({
            "id": id, "projectId": "p", "title": id, "status": "completed",
            "lineage": {"parentThreadId": null, "relationshipToParent": null, "rootThreadId": id},
            "updatedAt": at, "latestUserMessageAt": at,
        });
        for (key, value) in extra.as_object().unwrap() {
            thread[key] = value.clone();
        }
        thread
    }

    fn snapshot(sequence: u64, threads: Value) -> Value {
        json!({"kind": "snapshot", "snapshot": {
            "snapshotSequence": sequence, "threads": threads, "archivedThreads": [],
            "projects": [{"id": "p", "title": "Project", "archivedAt": null}],
        }})
    }

    fn ids(shell: &Shell) -> Vec<String> {
        shell.threads(false).into_iter().map(|row| row.id).collect()
    }

    #[test]
    fn only_open_top_level_threads_are_listed_in_order() {
        let mut shell = Shell::default();
        shell.apply(snapshot(
            1,
            json!([
                thread("old", "2026-01-01T00:00:00.000Z", json!({})),
                thread("new", "2026-01-03T00:00:00.000Z", json!({})),
                thread("pinned", "2026-01-02T00:00:00.000Z", json!({"pinnedAt": "2026-01-02T00:00:00.000Z"})),
                thread("settled", "2026-01-04T00:00:00.000Z", json!({"settledOverride": "settled"})),
                thread("child", "2026-01-04T00:00:00.000Z", json!({"lineage": {"relationshipToParent": "subagent"}})),
                thread("side", "2026-01-04T00:00:00.000Z", json!({"lineage": {"sideChat": true}})),
                {"id": "unknown shape"},
            ]),
        ));
        assert_eq!(ids(&shell), ["pinned", "new", "old"]);
        assert_eq!(shell.projects()[0].title, "Project");
        let settled = &shell.threads(true)[1];
        assert_eq!((settled.id.as_str(), settled.settled), ("settled", true));
    }

    #[test]
    fn an_enrichment_snapshot_keeps_the_projects_and_threads() {
        let mut shell = Shell::default();
        let mut first = snapshot(
            5,
            json!([thread("a", "2026-01-01T00:00:00.000Z", json!({}))]),
        );
        first["snapshot"]["projects"] =
            json!([{"id": "p", "title": "Project"}, {"id": "q", "title": "Other"}]);
        shell.apply(first);
        let mut enrichment = snapshot(5, json!([]));
        enrichment["resolvedRepositoryIdentityRoots"] = json!(["/p"]);
        shell.apply(enrichment);
        assert_eq!(ids(&shell), ["a"]);
        assert_eq!(shell.projects().len(), 2);
    }

    #[test]
    fn events_update_and_remove_and_stale_ones_are_skipped() {
        let mut shell = Shell::default();
        shell.apply(snapshot(5, json!([])));
        let update = |sequence: u64, id: &str, location: &str| {
            json!({"kind": "thread.updated", "sequence": sequence, "location": location,
                   "thread": thread(id, "2026-01-01T00:00:00.000Z", json!({}))})
        };
        shell.apply(update(5, "stale", "active"));
        shell.apply(update(6, "a", "active"));
        shell.apply(update(7, "b", "active"));
        assert_eq!(ids(&shell), ["a", "b"]);
        shell.apply(update(8, "a", "archive"));
        shell.apply(
            json!({"kind": "thread.removed", "sequence": 9, "location": "active", "threadId": "b"}),
        );
        assert!(ids(&shell).is_empty());
    }

    #[test]
    fn indicators_show_what_needs_the_user_first() {
        let done = "2026-01-02T00:00:00.000Z";
        for (extra, expected) in [
            (
                json!({"status": "running", "pendingRuntimeRequest": {"id": "r"}}),
                Indicator::Input,
            ),
            (json!({"status": "running"}), Indicator::Working),
            (json!({"activityRunStatus": "waiting"}), Indicator::Working),
            (json!({"status": "failed"}), Indicator::Failed),
            (json!({"latestRunCompletedAt": done}), Indicator::Done),
            (
                json!({"latestRunCompletedAt": done, "lastVisitedAt": "2026-01-03T00:00:00.000Z"}),
                Indicator::Idle,
            ),
        ] {
            let thread: Thread = serde_json::from_value(thread("a", done, extra.clone())).unwrap();
            assert_eq!(thread.indicator(), expected, "{extra}");
        }
    }
}
