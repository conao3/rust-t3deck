//! The remote hosts of the embedded T3 Code, and one list of the threads of all hosts.

use crate::shell::{Project, Shell, ThreadRow, sort};
use async_graphql::{InputObject, SimpleObject};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// How long live items are kept to repeat them on a stored snapshot. T3 Code stores a snapshot
/// shortly after it was taken, so an older item is already part of it.
const REPLAY: Duration = Duration::from_secs(30);

/// A host that the embedded T3 Code is connected to.
#[derive(Debug, Clone, InputObject)]
pub struct RemoteHostInput {
    pub environment_id: String,
    pub label: String,
    /// The JSON text of a shell snapshot with `snapshotSequence`, `projects` and `threads`. Without
    /// one, the host keeps the threads that it has
    pub snapshot_json: Option<String>,
}

/// A host whose threads the deck shows.
#[derive(Debug, Clone, PartialEq, Eq, SimpleObject)]
pub struct Host {
    pub environment_id: String,
    /// What host rules compare and host groups are named after. Every host has its own
    pub label: String,
    /// Whether this is the server that the deck follows itself
    pub primary: bool,
    pub thread_count: u32,
}

/// A host that only the embedded T3 Code is connected to.
#[derive(Default)]
pub struct RemoteHost {
    label: String,
    /// Changes alone are not a list, so there is none before the first snapshot
    shell: Option<Shell>,
    recent: VecDeque<(Instant, Value)>,
}

fn is_snapshot(item: &Value) -> bool {
    item["kind"] == "snapshot" && item.get("resolvedRepositoryIdentityRoots").is_none()
}

impl RemoteHost {
    fn forget(&mut self, now: Instant) {
        self.recent
            .retain(|(at, _)| now.duration_since(*at) < REPLAY);
    }

    /// Replaces the threads by a stored snapshot. Live items can be ahead of it.
    fn restore(&mut self, snapshot: Value) {
        if !snapshot["snapshotSequence"].is_u64() {
            return;
        }
        self.forget(Instant::now());
        let mut shell = Shell::default();
        shell.apply(json!({"kind": "snapshot", "snapshot": snapshot}));
        for (_, item) in &self.recent {
            shell.apply(item.clone());
        }
        self.shell = Some(shell);
    }

    /// Applies live items of `orchestration.subscribeShell`.
    pub fn apply(&mut self, items: Vec<Value>) {
        let now = Instant::now();
        self.forget(now);
        for item in items {
            if is_snapshot(&item) {
                self.recent.clear();
                self.shell.get_or_insert_default();
            }
            self.recent.push_back((now, item.clone()));
            if let Some(shell) = &mut self.shell {
                shell.apply(item);
            }
        }
    }
}

/// The remote hosts by environment id.
#[derive(Default)]
pub struct Remotes(HashMap<String, RemoteHost>);

impl Remotes {
    /// Replaces the set of hosts. A host that stays keeps its threads unless it brings a snapshot.
    pub fn sync(&mut self, hosts: Vec<RemoteHostInput>, primary: Option<&str>) {
        let mut before = std::mem::take(&mut self.0);
        for input in hosts {
            let id = input.environment_id;
            if id.is_empty() || primary == Some(id.as_str()) {
                continue;
            }
            let mut host = before.remove(&id).unwrap_or_default();
            host.label = input.label;
            let snapshot = input.snapshot_json.as_deref();
            if let Some(snapshot) = snapshot.and_then(|text| serde_json::from_str(text).ok()) {
                host.restore(snapshot);
            }
            self.0.insert(id, host);
        }
    }

    pub fn get_mut(&mut self, environment_id: &str) -> Option<&mut RemoteHost> {
        self.0.get_mut(environment_id)
    }
}

/// The host that the deck follows itself.
pub struct Primary<'a> {
    pub environment_id: &'a str,
    /// Empty until the first connection
    pub label: &'a str,
    pub shell: &'a Shell,
}

/// What all hosts show together.
#[derive(Default)]
pub struct Merged {
    /// The primary host, then the others by label
    pub hosts: Vec<Host>,
    pub projects: Vec<Project>,
    pub threads: Vec<ThreadRow>,
}

impl Merged {
    pub fn new(primary: &Primary, remotes: &Remotes, show_settled: bool) -> Self {
        let mut others: Vec<(&str, &str, Option<&Shell>)> = remotes
            .0
            .iter()
            .filter(|(id, _)| id.as_str() != primary.environment_id)
            .map(|(id, host)| {
                let label = host.label.trim();
                let label = if label.is_empty() { id } else { label };
                (label, id.as_str(), host.shell.as_ref())
            })
            .collect();
        others.sort_by_key(|(label, id, _)| (label.to_lowercase(), *id));
        let first = (primary.label, primary.environment_id, Some(primary.shell));

        let mut merged = Self::default();
        let mut labels = HashSet::new();
        let mut known = HashSet::new();
        for (index, (label, id, shell)) in std::iter::once(first).chain(others).enumerate() {
            // Hosts are told apart by their label, and rules ignore its case.
            let mut label = label.to_string();
            if !labels.insert(label.to_lowercase()) {
                let short: String = id.chars().take(8).collect();
                label = format!("{label} ({short})");
                labels.insert(label.to_lowercase());
            }
            let mut threads = shell.map_or_else(Vec::new, |shell| shell.threads(show_settled));
            // Groups name threads by id alone. Two hosts share one only when their data was copied.
            threads.retain(|thread| known.insert(thread.id.clone()));
            for thread in &mut threads {
                thread.environment_id = id.to_string();
                thread.host.clone_from(&label);
            }
            let mut projects = shell.map_or_else(Vec::new, Shell::projects);
            for project in &mut projects {
                project.environment_id = id.to_string();
            }
            if !label.is_empty() {
                merged.hosts.push(Host {
                    environment_id: id.to_string(),
                    label,
                    primary: index == 0,
                    thread_count: threads.len().try_into().unwrap_or(u32::MAX),
                });
            }
            merged.projects.append(&mut projects);
            merged.threads.append(&mut threads);
        }
        sort(&mut merged.threads);
        merged
    }

    pub fn environment_of(&self, thread: &str) -> Option<String> {
        let row = self.threads.iter().find(|row| row.id == thread)?;
        (!row.environment_id.is_empty()).then(|| row.environment_id.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str, minute: u32) -> Value {
        json!({
            "id": id, "projectId": "p", "title": id, "status": "completed",
            "updatedAt": format!("2026-01-01T00:{minute:02}:00.000Z"),
        })
    }

    fn snapshot(sequence: u64, threads: &[Value]) -> Value {
        json!({"snapshotSequence": sequence, "projects": [{"id": "p", "title": "Deck"}], "threads": threads})
    }

    fn updated(sequence: u64, id: &str) -> Value {
        json!({"kind": "thread.updated", "sequence": sequence, "location": "active", "thread": thread(id, 1)})
    }

    fn input(id: &str, label: &str, snapshot: Option<Value>) -> RemoteHostInput {
        RemoteHostInput {
            environment_id: id.into(),
            label: label.into(),
            snapshot_json: snapshot.map(|snapshot| snapshot.to_string()),
        }
    }

    fn merged(shell: &Shell, remotes: &Remotes) -> Merged {
        let primary = Primary {
            environment_id: "alpha-id",
            label: "alpha",
            shell,
        };
        Merged::new(&primary, remotes, false)
    }

    fn ids(remotes: &Remotes) -> Vec<String> {
        let threads = merged(&Shell::default(), remotes).threads;
        threads.into_iter().map(|thread| thread.id).collect()
    }

    #[test]
    fn a_stored_snapshot_keeps_the_live_items_after_it() {
        let mut remotes = Remotes::default();
        remotes.sync(vec![input("r", "beta", None)], None);
        let host = remotes.get_mut("r").unwrap();
        host.apply(vec![updated(7, "early")]);
        assert!(ids(&remotes).is_empty(), "changes alone are not a list");
        // T3 Code read this snapshot over HTTP, and the item 7 followed on the socket.
        let stored = snapshot(6, &[thread("a", 0)]);
        remotes.sync(vec![input("r", "beta", Some(stored))], None);
        assert_eq!(ids(&remotes), ["early", "a"]);
        let removed =
            json!({"kind": "thread.removed", "sequence": 9, "location": "active", "threadId": "a"});
        let host = remotes.get_mut("r").unwrap();
        host.apply(vec![updated(8, "late"), removed]);
        let stored = snapshot(8, &[thread("a", 0), thread("early", 1), thread("late", 1)]);
        remotes.sync(vec![input("r", "beta", Some(stored))], None);
        assert_eq!(ids(&remotes), ["early", "late"]);
    }

    #[test]
    fn a_live_snapshot_starts_again() {
        let mut remotes = Remotes::default();
        remotes.sync(vec![input("r", "beta", None)], None);
        let host = remotes.get_mut("r").unwrap();
        host.apply(vec![updated(90, "old")]);
        host.apply(vec![
            json!({"kind": "snapshot", "snapshot": snapshot(3, &[thread("a", 0)])}),
            updated(4, "b"),
        ]);
        assert_eq!(ids(&remotes), ["b", "a"]);
    }

    #[test]
    fn a_sync_replaces_the_hosts_and_keeps_known_threads() {
        let mut remotes = Remotes::default();
        let stored = || Some(snapshot(1, &[thread("a", 0)]));
        remotes.sync(
            vec![
                input("r", "beta", stored()),
                input("alpha-id", "alpha", stored()),
            ],
            Some("alpha-id"),
        );
        assert!(remotes.get_mut("alpha-id").is_none());
        remotes.sync(vec![input("r", "gamma", None)], Some("alpha-id"));
        let shown = merged(&Shell::default(), &remotes);
        assert_eq!(shown.threads[0].host, "gamma");
        let mut broken = input("r", "gamma", None);
        broken.snapshot_json = Some("{".into());
        remotes.sync(vec![broken], None);
        remotes.sync(
            vec![input("r", "gamma", Some(json!({"threads": []})))],
            None,
        );
        assert_eq!(ids(&remotes), ["a"]);
        remotes.sync(vec![], None);
        assert!(ids(&remotes).is_empty());
    }

    #[test]
    fn hosts_are_merged_without_repeating_threads_or_labels() {
        let mut shell = Shell::default();
        let mut pinned = thread("pinned", 0);
        pinned["pinnedAt"] = "2026-01-01T00:00:00.000Z".into();
        let own = snapshot(1, &[thread("a", 5), pinned, thread("copy", 1)]);
        shell.apply(json!({"kind": "snapshot", "snapshot": own}));
        let mut remotes = Remotes::default();
        // The environment of the primary host can be unknown when the page reports the hosts.
        remotes.sync(
            vec![
                input("zeta", "zeta", Some(snapshot(1, &[thread("z", 9)]))),
                input(
                    "another-host",
                    "ALPHA",
                    Some(snapshot(1, &[thread("b", 6)])),
                ),
                input("empty", " ", Some(snapshot(1, &[thread("copy", 8)]))),
                input("alpha-id", "alpha", Some(snapshot(1, &[thread("own", 9)]))),
            ],
            None,
        );
        let merged = merged(&shell, &remotes);
        let hosts: Vec<_> = merged
            .hosts
            .iter()
            .map(|host| (host.label.as_str(), host.primary, host.thread_count))
            .collect();
        assert_eq!(
            hosts,
            [
                ("alpha", true, 3),
                ("ALPHA (another-)", false, 1),
                ("empty", false, 0),
                ("zeta", false, 1)
            ]
        );
        let threads: Vec<_> = merged
            .threads
            .iter()
            .map(|thread| (thread.id.as_str(), thread.environment_id.as_str()))
            .collect();
        assert_eq!(
            threads,
            [
                ("pinned", "alpha-id"),
                ("z", "zeta"),
                ("b", "another-host"),
                ("a", "alpha-id"),
                ("copy", "alpha-id")
            ]
        );
        assert_eq!(merged.environment_of("b").as_deref(), Some("another-host"));
        assert_eq!(merged.environment_of("own"), None);
    }
}
