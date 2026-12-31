//! The operations of the deck page against a running deck without a `t3 serve`.

use serde_json::{Value, json};
use std::path::PathBuf;
use t3deck::app::{self, Options, Running};
use tempfile::TempDir;
use tokio::net::TcpListener;

const OPERATIONS: &str = include_str!("../frontend/src/api.graphql");

fn options(home: &TempDir) -> Options {
    Options {
        // Nothing listens on the discard port, and no base directory exists.
        server_url: Some("http://127.0.0.1:9".parse().unwrap()),
        base_dir: "/nonexistent".into(),
        port: Some(0),
        auto_pair: false,
        config: config_path(home),
        show_settled: None,
    }
}

fn config_path(home: &TempDir) -> PathBuf {
    home.path().join("t3deck/config.toml")
}

struct Page {
    home: TempDir,
    running: Running,
    /// The token in the page
    token: String,
    http: reqwest::Client,
}

impl Page {
    async fn open() -> Self {
        let home = tempfile::tempdir().unwrap();
        let running = app::start(options(&home)).await.unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let html = http.get(&running.deck_url).send().await.unwrap();
        let html = html.text().await.unwrap();
        let (_, token) = html
            .split_once("<meta name=\"t3deck-token\" content=\"")
            .unwrap();
        let token = token.split_once('"').unwrap().0.to_string();
        Self {
            home,
            running,
            token,
            http,
        }
    }

    fn request(&self, name: &str, variables: Value) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}api/graphql", self.running.deck_url))
            .json(&json!({"query": OPERATIONS, "operationName": name, "variables": variables}))
    }

    async fn run(&self, name: &str, variables: Value) -> Value {
        let request = self.request(name, variables);
        let request = request
            .header("origin", &self.running.deck_origin)
            .header("x-t3deck-token", &self.token);
        let mut answer: Value = request.send().await.unwrap().json().await.unwrap();
        assert_eq!(answer["errors"], Value::Null, "{name}");
        answer["data"].take()
    }

    async fn state(&self) -> Value {
        self.run("State", json!({})).await["state"].take()
    }

    fn stored(&self) -> String {
        std::fs::read_to_string(config_path(&self.home)).unwrap_or_default()
    }
}

/// The ids or titles of the folders or threads of a column.
fn texts<'a>(column: &'a Value, list: &str, field: &str) -> Vec<&'a str> {
    let entries = column[list].as_array().unwrap();
    let texts = entries.iter().map(|entry| entry[field].as_str().unwrap());
    texts.collect()
}

fn key(code: &str, modifier: &str) -> Value {
    json!({
        "code": code, "key": "", "ctrl": modifier == "C", "alt": modifier == "M",
        "shift": false, "meta": false, "altGraph": false,
    })
}

fn thread(id: &str, minute: u32) -> Value {
    json!({
        "id": id, "title": id, "status": "running",
        "updatedAt": format!("2026-01-01T00:{minute:02}:00.000Z"),
    })
}

fn host(id: &str, threads: &[Value]) -> Value {
    let snapshot = json!({"snapshotSequence": 1, "threads": threads});
    json!({"environmentId": id, "label": format!("{id}.lan"), "snapshotJson": snapshot.to_string()})
}

/// `open`, `directory`, folder titles and thread ids of every column, from the left.
fn columns(state: &Value) -> Value {
    let columns = state["columns"].as_array().unwrap().iter().map(|column| {
        json!([
            column["level"],
            column["title"],
            column["isOpen"],
            texts(column, "folders", "title"),
            texts(column, "threads", "id"),
        ])
    });
    columns.collect()
}

#[tokio::test]
async fn folders_are_managed_directly() {
    let page = Page::open().await;
    let empty = json!([
        [2, "Level 2", true, ["Inbox"], []],
        [1, "Inbox", true, [], []],
    ]);
    assert_eq!(columns(&page.state().await), empty);
    let hosts = json!({"hosts": [host("alpha", &[thread("t1", 1), thread("t2", 2)])]});
    page.run("SyncRemoteHosts", hosts).await;
    let state = page.state().await;
    assert_eq!(texts(&state["columns"][1], "threads", "id"), ["t2", "t1"]);
    assert_eq!(state["focus"], 1);
    let inbox = state["columns"][0]["selectedFolderId"].clone();

    let run = async |name: &str, field: &str, variables: Value| {
        page.run(name, variables).await[field].take()
    };
    let work = json!({"parentId": null, "title": " Work "});
    let state = run("CreateFolder", "createFolder", work).await;
    let expected = json!([
        [2, "Level 2", true, ["Inbox", "Work"], []],
        [1, "Work", true, [], []],
    ]);
    assert_eq!(columns(&state), expected);
    let work = state["columns"][0]["selectedFolderId"].clone();
    assert_eq!(state["columns"][1]["directoryId"], work);
    assert_eq!(state["columns"][0]["directoryId"], Value::Null);

    let file = json!({"threadId": "t1", "targetFolderId": work});
    let state = run("MoveThread", "moveThread", file).await;
    assert_eq!(state["columns"][1]["threads"][0]["folderId"], work);
    let item = &state["columns"][0]["folders"][1];
    assert_eq!(
        json!([
            item["itemCount"],
            item["folderCount"],
            item["threadCount"],
            item["subtreeUnsettledCount"]
        ]),
        json!([1, 0, 1, 1])
    );
    let front = json!({"parentId": work, "title": "Front"});
    let state = run("CreateFolder", "createFolder", front).await;
    let expected = json!([
        [2, "Level 2", true, ["Inbox", "Work"], []],
        [1, "Work", true, ["Front"], ["t1"]],
    ]);
    assert_eq!(columns(&state), expected);
    let front = state["columns"][1]["selectedFolderId"].clone();

    let rename = json!({"id": front, "title": "Frontend"});
    run("RenameFolder", "renameFolder", rename).await;
    let state = run(
        "MoveFolder",
        "moveFolder",
        json!({"id": front, "targetParentId": null}),
    )
    .await;
    assert_eq!(
        texts(&state["columns"][0], "folders", "title"),
        ["Inbox", "Work", "Frontend"]
    );
    let up = json!({"id": front, "direction": -1});
    let state = run("ReorderFolder", "reorderFolder", up).await;
    assert_eq!(
        texts(&state["columns"][0], "folders", "title"),
        ["Inbox", "Frontend", "Work"]
    );
    run(
        "MoveFolder",
        "moveFolder",
        json!({"id": front, "targetParentId": work}),
    )
    .await;

    let stored = page.stored();
    for (name, variables, expected) in [
        (
            "MoveFolder",
            json!({"id": work, "targetParentId": front}),
            "into itself",
        ),
        (
            "MoveThread",
            json!({"threadId": "t2", "targetFolderId": "gone"}),
            "no folder",
        ),
        (
            "CreateFolder",
            json!({"parentId": null, "title": " "}),
            "needs a name",
        ),
        (
            "ReorderFolder",
            json!({"id": work, "direction": 2}),
            "-1 for up",
        ),
    ] {
        let answer = page.request(name, variables).send().await.unwrap();
        let answer: Value = answer.json().await.unwrap();
        let message = answer["errors"][0]["message"].as_str().unwrap();
        assert!(message.contains(expected), "{name}: {message}");
    }
    assert_eq!(page.stored(), stored);

    // The first folder has no special rules.
    let rename = json!({"id": inbox, "title": "Later"});
    let state = run("RenameFolder", "renameFolder", rename).await;
    let later = &state["columns"][0]["folders"][0];
    assert_eq!(
        json!([later["title"], later["threadCount"]]),
        json!(["Later", 1])
    );
    let up = json!({"threadId": "t2", "targetFolderId": null});
    let state = run("MoveThread", "moveThread", up).await;
    assert_eq!(texts(&state["columns"][0], "threads", "id"), ["t2"]);

    let deleted = run("DeleteFolder", "deleteFolder", json!({"id": work})).await;
    let expected = json!([
        [2, "Level 2", true, ["Later"], ["t2"]],
        [1, "Level 1", false, [], []]
    ]);
    assert_eq!(columns(&deleted["state"]), expected);
    assert_eq!(
        deleted["settleThreads"],
        json!([{"threadId": "t1", "environmentId": "alpha", "primary": false}])
    );
    assert!(!page.stored().contains("t1") && !page.stored().contains("Frontend"));
    let deleted = run("DeleteFolder", "deleteFolder", json!({"id": inbox})).await;
    assert_eq!(deleted["settleThreads"], json!([]));
    assert_eq!(deleted["state"]["columns"][0]["threads"][0]["id"], "t2");
    let kept = json!({"threadIds": ["t1", "unknown"]});
    let state = run("ClearSettling", "clearSettling", kept).await;
    assert_eq!(texts(&state["columns"][0], "threads", "id"), ["t2", "t1"]);
}

#[tokio::test]
async fn keys_and_clicks_select() {
    let page = Page::open().await;
    let hosts = json!({"hosts": [host("alpha", &[thread("t1", 1)])]});
    page.run("SyncRemoteHosts", hosts).await;
    let up = json!({"threadId": "t1", "targetFolderId": null});
    page.run("MoveThread", up).await;
    let created = page.run("CreateFolder", json!({"parentId": null, "title": "A"}));
    let first = created.await["createFolder"]["columns"][0]["selectedFolderId"].clone();
    page.run("CreateFolder", json!({"parentId": null, "title": "B"}))
        .await;
    let stored = page.stored();
    let selected = |state: &Value| state["columns"][0]["selectedFolderId"].clone();
    let mut stage = json!({"awaiting": "IDLE", "level": 0});
    let press = async |stage: &Value, key: Value| {
        let variables = json!({"stage": stage, "key": key, "openThread": null});
        page.run("PressKey", variables).await["pressKey"].take()
    };
    let before = page.state().await;
    let pressed = press(&stage, key("Digit2", "M")).await;
    assert_eq!(pressed["resolution"]["notation"], "M-2");
    assert_eq!(selected(&pressed["state"]), first);
    assert!(pressed["state"]["revision"].as_u64() > before["revision"].as_u64());
    for (pressed_key, awaiting, opened) in [
        (key("KeyX", "C"), "LEVEL", Value::Null),
        (key("Digit2", ""), "SLOT", Value::Null),
        (key("Digit4", ""), "IDLE", "t1".into()),
    ] {
        let pressed = press(&stage, pressed_key).await;
        stage = pressed["resolution"]["stage"].clone();
        assert_eq!(stage["awaiting"], awaiting);
        assert_eq!(pressed["openThread"], opened);
    }
    let second = before["columns"][0]["selectedFolderId"].clone();
    let select = json!({"level": 2, "folderId": second});
    let state = page.run("SelectFolder", select).await["selectFolder"].take();
    assert_eq!(selected(&state), second);
    let unknown = json!({"level": 7, "folderId": "x"});
    let state = page.run("SelectFolder", unknown).await["selectFolder"].take();
    assert_eq!(selected(&state), second);
    let open = json!({"level": 2, "threadId": "t1"});
    let state = page.run("OpenThread", open).await["openThread"].take();
    assert_eq!(state["focus"], 2);
    assert_eq!(page.stored(), stored, "a selection is not a setting");
}

#[tokio::test]
async fn settings_are_checked_and_stored() {
    let page = Page::open().await;
    // `B` in `A`, beside the folder of the first start.
    let mut parent = Value::Null;
    for (title, index) in [("A", 0), ("B", 1)] {
        let create = json!({"parentId": parent, "title": title});
        let state = page.run("CreateFolder", create).await["createFolder"].take();
        parent = state["columns"][index]["selectedFolderId"].clone();
    }
    let before = page.state().await["config"]["folders"].take();
    let preferences = |levels: u32| {
        json!({"preferences": {
            "levels": levels, "showSettled": true, "compactRails": true,
            "toggledLevels": [2, 2, 99], "proxyPort": 5000,
        }})
    };
    let saved = page.run("SavePreferences", preferences(3)).await["savePreferences"].take();
    let kept = &saved["config"]["preferences"];
    assert_eq!(kept["toggledLevels"], json!([2]));
    assert_eq!(kept["showSettled"], true);
    assert_eq!(saved["columns"].as_array().unwrap().len(), 3);
    assert_eq!(saved["shortcuts"]["digits"], json!(["C-", "M-", "C-M-"]));
    let folders = &saved["config"]["folders"];
    assert_eq!(folders.as_array().unwrap().len(), 1);
    assert_eq!(
        json!([folders[0]["title"], folders[0]["folders"]]),
        json!(["Inbox", before])
    );
    assert_eq!(before[1]["folders"][0]["title"], "B");
    // The level goes again, and the next one stays stored, because two folders are in Root.
    for levels in [2, 1] {
        let saved =
            page.run("SavePreferences", preferences(levels)).await["savePreferences"].take();
        assert_eq!(saved["columns"].as_array().unwrap().len(), levels as usize);
        assert_eq!(saved["config"]["folders"], before);
    }
    let refused = page.request("SavePreferences", preferences(9));
    let refused: Value = refused.send().await.unwrap().json().await.unwrap();
    let message = refused["errors"][0]["message"].as_str().unwrap();
    assert!(message.contains("from 1 to 8 levels"), "{message}");

    let again = app::start(options(&page.home)).await.unwrap();
    let state: Value = page
        .http
        .get(format!("{}api/state", again.deck_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(state["config"], page.state().await["config"]);
}

#[tokio::test]
async fn keybindings_are_checked_by_the_core() {
    let page = Page::open().await;
    let presets = page.run("Presets", json!({})).await["presets"].take();
    assert_eq!(presets.as_array().unwrap().len(), 3);
    let mut keybindings = presets[2]["keybindings"].clone();
    keybindings["levels"][1] = "C-".into();
    let check = json!({"keybindings": keybindings});
    let checked = page.run("CheckKeybindings", check.clone()).await;
    assert_eq!(
        checked["checkKeybindings"]["conflicts"],
        json!([{"stroke": "C-1..9", "first": "level 1", "second": "level 2"}])
    );
    let refused = page.run("SaveKeybindings", check).await;
    assert_eq!(
        refused["saveKeybindings"]["problems"],
        json!(["C-1..9 is bound to level 1 and level 2."])
    );
    keybindings["levels"][1] = "s-C-".into();
    let saved = page
        .run("SaveKeybindings", json!({"keybindings": keybindings}))
        .await;
    assert_eq!(saved["saveKeybindings"]["shortcuts"]["digits"][1], "C-s-");
    let idle = json!({"awaiting": "IDLE", "level": 0});
    let resolve = async |keybindings: Value| {
        let variables =
            json!({"stage": idle, "key": key("Digit2", "C"), "keybindings": keybindings});
        page.run("ResolveKey", variables).await["resolveKey"]["action"].take()
    };
    assert_eq!(resolve(Value::Null).await, "Select slot 2 of level 1");
    keybindings["levels"][0] = "".into();
    assert_eq!(resolve(keybindings).await, "Left to T3 Code");
}

#[tokio::test]
async fn remote_hosts_come_from_the_page() {
    let page = Page::open().await;
    let hosts = json!({"hosts": [
        host("alpha", &[thread("alpha", 1)]), host("beta", &[thread("beta", 2)]),
    ]});
    let synced = page.run("SyncRemoteHosts", hosts).await;
    assert_eq!(synced["syncRemoteHosts"], true);
    let state = page.state().await;
    assert_eq!(
        state["hosts"],
        json!([
            {"environmentId": "alpha", "label": "alpha.lan", "primary": false, "threadCount": 1},
            {"environmentId": "beta", "label": "beta.lan", "primary": false, "threadCount": 1},
        ])
    );
    let inbox = &state["columns"][1];
    assert_eq!(texts(inbox, "threads", "environmentId"), ["beta", "alpha"]);
    assert_eq!(inbox["threads"][0]["host"], "beta.lan");

    let stage = json!({"awaiting": "IDLE", "level": 0});
    let press = json!({"stage": stage, "key": key("Digit2", "C"), "openThread": null});
    let pressed = page.run("PressKey", press).await["pressKey"].take();
    assert_eq!(pressed["openThread"], "alpha");
    assert_eq!(pressed["openEnvironmentId"], "alpha");

    let update = json!({
        "kind": "thread.updated", "sequence": 2, "location": "active", "thread": thread("new", 3),
    });
    let items = json!({"environmentId": "alpha", "itemsJson": [update.to_string(), "{", "7"]});
    page.run("ApplyRemoteHostItems", items).await;
    // Without a snapshot, a host keeps its threads. A host that is left out goes.
    let kept = json!({"hosts": [{"environmentId": "alpha", "label": "gamma"}]});
    page.run("SyncRemoteHosts", kept).await;
    let state = page.state().await;
    let hosts =
        json!([{"environmentId": "alpha", "label": "gamma", "primary": false, "threadCount": 2}]);
    assert_eq!(state["hosts"], hosts);
    assert_eq!(page.stored().matches("alpha").count(), 0);

    let foreign = page.request("SyncRemoteHosts", json!({"hosts": []}));
    let foreign = foreign
        .header("origin", "http://127.0.0.1:5173")
        .header("x-t3deck-token", &page.token);
    assert_eq!(foreign.send().await.unwrap().status(), 403);
}

#[tokio::test]
async fn only_the_deck_page_can_use_the_api() {
    let page = Page::open().await;
    let other = Page::open().await;
    assert!(page.token.len() == 64 && page.token != other.token);
    let own = Some(page.running.deck_origin.as_str());
    let token = Some(page.token.as_str());
    let pair = format!("{}api/pair-local", page.running.deck_url);
    // No `t3 serve` runs, so an accepted request for a pairing token ends with 409.
    for (origin, token, state, pairing) in [
        (own, token, 200, 409),
        (own, None, 403, 403),
        (own, Some(""), 403, 403),
        (own, Some(other.token.as_str()), 403, 403),
        (Some("null"), token, 403, 403),
        (Some("https://example.com"), token, 403, 403),
        (Some(other.running.deck_origin.as_str()), token, 403, 403),
        (None, None, 200, 403),
        (None, token, 200, 403),
    ] {
        for (request, expected) in [
            (page.request("State", json!({})), state),
            (page.http.post(&pair), pairing),
        ] {
            let request = [("origin", origin), ("x-t3deck-token", token)]
                .into_iter()
                .filter_map(|(name, value)| Some((name, value?)))
                .fold(request, |request, (name, value)| {
                    request.header(name, value)
                });
            let status = request.send().await.unwrap().status();
            assert_eq!(status, expected, "{origin:?} {token:?}");
        }
    }
}

#[tokio::test]
async fn a_change_reaches_the_events_at_once() {
    use futures_util::StreamExt;
    let page = Page::open().await;
    let events = page
        .http
        .get(format!("{}api/events", page.running.deck_url));
    let mut events = events.send().await.unwrap().bytes_stream();
    page.run("CreateFolder", json!({"parentId": null, "title": "Seen"}))
        .await;
    let mut seen = String::new();
    let wait = async {
        while !seen.contains("\"title\":\"Seen\"") {
            seen += std::str::from_utf8(&events.next().await.unwrap().unwrap()).unwrap();
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), wait)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_preferred_port_is_used_while_it_is_free() {
    let home = tempfile::tempdir().unwrap();
    let taken = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = taken.local_addr().unwrap().port();
    let directory = config_path(&home).parent().unwrap().to_path_buf();
    std::fs::create_dir_all(directory).unwrap();
    let text = format!("version = 1\n[preferences]\nproxy-port = {port}\n");
    std::fs::write(config_path(&home), text).unwrap();
    let start = async |port| {
        app::start(Options {
            port,
            ..options(&home)
        })
        .await
        .map(|running| running.deck_origin)
    };
    let preferred = format!("http://127.0.0.1:{port}");
    assert_ne!(start(None).await.unwrap(), preferred);
    assert!(start(Some(port)).await.is_err());
    assert_ne!(start(Some(0)).await.unwrap(), preferred);
    drop(taken);
    assert_eq!(start(None).await.unwrap(), preferred);
}

#[tokio::test]
async fn a_wrong_settings_file_stops_the_start_and_is_kept() {
    let home = tempfile::tempdir().unwrap();
    let path = config_path(&home);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "version = 9").unwrap();
    let error = app::start(options(&home)).await.unwrap_err().to_string();
    assert!(error.contains("version 9"), "{error}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "version = 9");
}
