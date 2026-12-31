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
        port: 0,
        proxy_port: Some(0),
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
    http: reqwest::Client,
}

impl Page {
    async fn open() -> Self {
        let home = tempfile::tempdir().unwrap();
        let running = app::start(options(&home)).await.unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        Self {
            home,
            running,
            http,
        }
    }

    fn request(&self, name: &str, variables: Value) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}/api/graphql", self.running.deck_origin))
            .json(&json!({"query": OPERATIONS, "operationName": name, "variables": variables}))
    }

    async fn run(&self, name: &str, variables: Value) -> Value {
        let request = self.request(name, variables);
        let request = request.header("origin", &self.running.deck_origin);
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

fn titles(column: &Value) -> Vec<&str> {
    let groups = column["groups"].as_array().unwrap();
    groups
        .iter()
        .map(|group| group["title"].as_str().unwrap())
        .collect()
}

fn key(code: &str, modifier: &str) -> Value {
    json!({
        "code": code, "key": "", "ctrl": modifier == "C", "alt": modifier == "M",
        "shift": false, "meta": false, "altGraph": false,
    })
}

#[tokio::test]
async fn keys_select_groups() {
    let page = Page::open().await;
    let state = page.state().await;
    assert_eq!(
        titles(&state["columns"][0]),
        ["All", "Projects", "#routine", "Focus", "Unassigned"]
    );
    assert_eq!(state["columns"][0]["selected"], 1);
    let mut stage = json!({"awaiting": "IDLE", "tier": 0});
    let press = async |stage: &Value, key: Value| {
        let variables = json!({"stage": stage, "key": key, "openThread": null});
        page.run("PressKey", variables).await["pressKey"].take()
    };
    let pressed = press(&stage, key("Digit3", "M")).await;
    assert_eq!(pressed["resolution"]["notation"], "M-3");
    assert_eq!(pressed["state"]["columns"][0]["selected"], 3);
    assert!(pressed["state"]["revision"].as_u64() > state["revision"].as_u64());
    for (pressed_key, awaiting) in [
        (key("KeyX", "C"), "TIER"),
        (key("Digit1", ""), "SLOT"),
        (key("Digit4", ""), "IDLE"),
    ] {
        let pressed = press(&stage, pressed_key).await;
        stage = pressed["resolution"]["stage"].clone();
        assert_eq!(stage["awaiting"], awaiting);
    }
    assert_eq!(page.state().await["columns"][0]["selected"], 4);
    let selected = page
        .run("SelectItem", json!({"tier": 1, "id": "all"}))
        .await;
    assert_eq!(selected["selectItem"]["columns"][0]["selected"], 1);
    let unknown = page.run("SelectItem", json!({"tier": 7, "id": "x"})).await;
    assert_eq!(unknown["selectItem"]["columns"][0]["selected"], 1);
    assert_eq!(page.stored(), "", "a selection is not a setting");
}

#[tokio::test]
async fn settings_are_checked_and_stored() {
    let page = Page::open().await;
    let mut groups = page.state().await["config"]["groups"].take();
    groups.as_array_mut().unwrap().push(json!({
        "id": "job", "title": " Jobs ", "kind": "AUTO", "rule": {"kind": "TAG", "value": "#job"},
        "groups": [{"id": "job-hand", "title": "By hand", "kind": "MANUAL"}],
    }));
    let saved = page.run("SaveGroups", json!({"groups": groups})).await;
    assert_eq!(saved["saveGroups"]["__typename"], "DeckState");
    let stored = page.stored();
    assert!(stored.contains("title = \"Jobs\"") && stored.contains("value = \"job\""));

    groups[0]["id"] = "job".into();
    let checked = page.run("CheckGroups", json!({"groups": groups})).await;
    assert!(
        checked["checkGroups"]
            .as_str()
            .unwrap()
            .contains("two groups")
    );
    let refused = page.run("SaveGroups", json!({"groups": groups})).await;
    assert_eq!(refused["saveGroups"]["__typename"], "Rejection");
    assert_eq!(page.stored(), stored);

    let moved = json!({"threadId": "t1", "groupId": "job-hand"});
    page.run("MoveThread", moved).await;
    assert!(page.stored().contains("\"t1\""));
    let request = page.request("MoveThread", json!({"threadId": "t1", "groupId": "all"}));
    let answer: Value = request.send().await.unwrap().json().await.unwrap();
    assert!(
        answer["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("not a manual group")
    );
    page.run("MoveThread", json!({"threadId": "t1", "groupId": null}))
        .await;
    assert!(!page.stored().contains("\"t1\""));

    let preferences = json!({"showSettled": true, "compactRails": true, "toggledTiers": [2, 2, 99], "proxyPort": 5000});
    let saved = page
        .run("SavePreferences", json!({"preferences": preferences}))
        .await;
    let kept = &saved["savePreferences"]["config"]["preferences"];
    assert_eq!(kept["toggledTiers"], json!([2]));
    assert_eq!(kept["showSettled"], true);

    let applied = page.run("ApplyTemplate", json!({"template": "DEEP"})).await;
    assert_eq!(titles(&applied["applyTemplate"]["columns"][0])[0], "Hosts");

    let again = app::start(options(&page.home)).await.unwrap();
    let state: Value = page
        .http
        .get(format!("{}/api/state", again.deck_origin))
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
    keybindings["tiers"][1] = "C-".into();
    let check = json!({"keybindings": keybindings});
    let checked = page.run("CheckKeybindings", check.clone()).await;
    assert_eq!(
        checked["checkKeybindings"]["conflicts"],
        json!([{"stroke": "C-1..9", "first": "tier 2", "second": "threads"}])
    );
    let refused = page.run("SaveKeybindings", check).await;
    assert_eq!(
        refused["saveKeybindings"]["problems"],
        json!(["C-1..9 is bound to tier 2 and threads."])
    );
    keybindings["tiers"][1] = "s-C-".into();
    let saved = page
        .run("SaveKeybindings", json!({"keybindings": keybindings}))
        .await;
    assert_eq!(saved["saveKeybindings"]["shortcuts"]["digits"][1], "C-s-");
    let idle = json!({"awaiting": "IDLE", "tier": 0});
    let resolve = async |keybindings: Value| {
        let variables =
            json!({"stage": idle, "key": key("Digit2", "M"), "keybindings": keybindings});
        page.run("ResolveKey", variables).await["resolveKey"]["action"].take()
    };
    assert_eq!(resolve(Value::Null).await, "Select slot 2 of tier 1");
    keybindings["tiers"][0] = "".into();
    assert_eq!(resolve(keybindings).await, "Left to T3 Code");
    let templates = page.run("Templates", json!({})).await;
    for template in templates["templates"].as_array().unwrap() {
        let groups = json!({"groups": template["groups"]});
        assert_eq!(
            page.run("CheckGroups", groups).await["checkGroups"],
            Value::Null
        );
    }
}

#[tokio::test]
async fn only_the_deck_page_can_use_the_api() {
    let page = Page::open().await;
    for (origin, expected) in [
        (Some(page.running.deck_origin.as_str()), 200),
        (Some(page.running.proxy_origin.as_str()), 403),
        (Some("null"), 403),
        (Some("https://example.com"), 403),
        (None, 200),
    ] {
        let mut request = page.request("State", json!({}));
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        assert_eq!(
            request.send().await.unwrap().status(),
            expected,
            "{origin:?}"
        );
    }
}

#[tokio::test]
async fn a_change_reaches_the_events_at_once() {
    use futures_util::StreamExt;
    let page = Page::open().await;
    let events = page
        .http
        .get(format!("{}/api/events", page.running.deck_origin));
    let mut events = events.send().await.unwrap().bytes_stream();
    page.run("SelectItem", json!({"tier": 1, "id": "focus"}))
        .await;
    let mut seen = String::new();
    let wait = async {
        while !seen.contains("\"selected\":4") {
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
    let start = async |proxy_port| {
        app::start(Options {
            proxy_port,
            ..options(&home)
        })
        .await
        .map(|running| running.proxy_origin)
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
