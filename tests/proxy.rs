//! The proxy and the deck page against a fake `t3 serve`.

use axum::extract::ws::{Message as WsMessage, WebSocketUpgrade};
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{any, get};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use t3deck::app::{self, Options, Running};
use t3deck::bridge::MARKER;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error as SocketError, Message};
use tokio_tungstenite::{connect_async, connect_async_with_config};

/// Frames above 16 MiB need raised limits in both WebSocket libraries.
const LIMIT: usize = 64 * 1024 * 1024;

const PAGE: &str = "<!doctype html><html><head><title>T3</title></head><body></body></html>";

fn text(headers: &HeaderMap, name: &str) -> Value {
    json!(headers.get(name).map(|value| value.to_str().unwrap()))
}

fn seen(headers: &HeaderMap, uri: &Uri) -> Value {
    json!({
        "uri": uri.to_string(),
        "host": text(headers, "host"),
        "origin": text(headers, "origin"),
        "cookie": text(headers, "cookie"),
        "acceptEncoding": text(headers, "accept-encoding"),
    })
}

async fn page() -> impl IntoResponse {
    (
        [
            (header::X_FRAME_OPTIONS, "DENY"),
            (header::CONTENT_SECURITY_POLICY, "frame-ancestors 'none'"),
            (header::ETAG, "\"1\""),
        ],
        Html(PAGE),
    )
}

async fn preview() -> impl IntoResponse {
    ([(header::CONTENT_SECURITY_POLICY, "sandbox")], Html(PAGE))
}

async fn echo(headers: HeaderMap, uri: Uri, body: String) -> Json<Value> {
    let mut answer = seen(&headers, &uri);
    answer["body"] = body.into();
    Json(answer)
}

async fn socket(headers: HeaderMap, uri: Uri, upgrade: WebSocketUpgrade) -> Response {
    if !headers.contains_key("cookie") {
        return (StatusCode::UNAUTHORIZED, "no session").into_response();
    }
    let greeting = seen(&headers, &uri).to_string();
    let upgrade = upgrade.protocols(["t3"]).max_frame_size(LIMIT);
    upgrade.on_upgrade(async move |mut socket| {
        let _ = socket.send(WsMessage::text(greeting)).await;
        while let Some(Ok(message)) = socket.recv().await {
            if matches!(message, WsMessage::Text(_) | WsMessage::Binary(_)) {
                let _ = socket.send(message).await;
            }
        }
    })
}

/// Starts a fake server and a deck in front of it. No base directory exists, so neither the real
/// T3 Code data nor the `t3` command is used.
async fn start() -> (String, Running) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new()
        .route("/", get(page))
        .route("/preview", get(preview))
        .route("/echo", any(echo))
        .route("/ws", get(socket));
    tokio::spawn(async move { axum::serve(listener, router).await });
    let running = app::start(Options {
        server_url: Some(upstream.parse().unwrap()),
        base_dir: "/nonexistent".into(),
        port: Some(0),
        auto_pair: false,
        config: "/nonexistent/config.toml".into(),
        show_settled: None,
    })
    .await
    .unwrap();
    (upstream, running)
}

fn http() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

#[tokio::test]
async fn the_page_can_be_framed_and_carries_one_bridge() {
    let (_, running) = start().await;
    let response = http()
        .get(format!("{}/", running.proxy_origin))
        .header("accept-encoding", "br, gzip")
        .send()
        .await
        .unwrap();
    let headers = response.headers().clone();
    assert!(!headers.contains_key("x-frame-options"));
    assert!(!headers.contains_key("etag"));
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["content-security-policy"], "frame-ancestors 'self'");
    let html = response.text().await.unwrap();
    assert_eq!(headers["content-length"], html.len().to_string());
    assert!(html.starts_with(&format!("<!doctype html><html><head><script {MARKER}>")));
    assert_eq!(html.matches(MARKER).count(), 1);
    assert!(html.contains(&format!("\"{}\"", running.deck_origin)));
}

#[tokio::test]
async fn sandboxed_documents_stay_untouched() {
    let (_, running) = start().await;
    let response = http()
        .get(format!("{}/preview", running.proxy_origin))
        .send()
        .await
        .unwrap();
    assert_eq!(response.headers()["content-security-policy"], "sandbox");
    assert_eq!(response.text().await.unwrap(), PAGE);
}

#[tokio::test]
async fn requests_reach_the_server_as_its_own() {
    let (upstream, running) = start().await;
    let answer: Value = http()
        .post(format!("{}/echo?a=1&b=%2F", running.proxy_origin))
        .header("origin", &running.proxy_origin)
        .header("cookie", "t3_session=1")
        .header("accept-encoding", "br")
        .body("hello")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        answer,
        json!({
            "uri": "/echo?a=1&b=%2F",
            "host": upstream.strip_prefix("http://").unwrap(),
            "origin": upstream,
            "cookie": "t3_session=1",
            "acceptEncoding": null,
            "body": "hello",
        })
    );
}

#[tokio::test]
async fn a_foreign_origin_is_not_disguised() {
    let (_, running) = start().await;
    let answer: Value = http()
        .get(format!("{}/echo", running.proxy_origin))
        .header("origin", "http://127.0.0.1:5173")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(answer["origin"], "http://127.0.0.1:5173");
}

#[tokio::test]
async fn other_host_names_are_refused() {
    let (_, running) = start().await;
    for path in ["/", "/__t3deck__", "/__t3deck__/", "/__t3deck__/api/state"] {
        let status = http()
            .get(format!("{}{path}", running.deck_origin))
            .header("host", "evil.example")
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}

#[tokio::test]
async fn sockets_are_relayed_with_query_cookie_origin_and_protocol() {
    let (upstream, running) = start().await;
    let url = running.proxy_origin.replacen("http", "ws", 1) + "/ws?orchestrationProtocol=2";
    let mut request = url.into_client_request().unwrap();
    for (name, value) in [
        ("cookie", "t3_session=1"),
        ("origin", running.proxy_origin.as_str()),
        ("sec-websocket-protocol", "t3"),
    ] {
        request.headers_mut().insert(name, value.parse().unwrap());
    }
    let config = WebSocketConfig::default().max_frame_size(Some(LIMIT));
    let (mut socket, answer) = connect_async_with_config(request, Some(config), false)
        .await
        .unwrap();
    assert_eq!(answer.headers()["sec-websocket-protocol"], "t3");
    let greeting = socket.next().await.unwrap().unwrap().into_text().unwrap();
    let greeting: Value = serde_json::from_str(&greeting).unwrap();
    assert_eq!(greeting["uri"], "/ws?orchestrationProtocol=2");
    assert_eq!(greeting["origin"], upstream);
    assert_eq!(greeting["cookie"], "t3_session=1");
    let large = "x".repeat(20 * 1024 * 1024);
    for message in [
        Message::text("hello"),
        Message::binary(vec![0, 255]),
        Message::text(large),
    ] {
        socket.send(message.clone()).await.unwrap();
        assert!(socket.next().await.unwrap().unwrap() == message);
    }
    socket.close(None).await.unwrap();
    while let Some(Ok(message)) = socket.next().await {
        assert!(message.is_close());
    }
}

#[tokio::test]
async fn a_refused_socket_answers_with_the_status_of_the_server() {
    let (_, running) = start().await;
    let url = running.proxy_origin.replacen("http", "ws", 1) + "/ws";
    match connect_async(url).await {
        Err(SocketError::Http(response)) => assert_eq!(response.status(), 401),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn the_deck_page_shares_the_origin_of_t3_code() {
    let (_, running) = start().await;
    assert_eq!(running.deck_origin, running.proxy_origin);
    assert_eq!(
        running.deck_url,
        format!("{}/__t3deck__/", running.deck_origin)
    );
    let http = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let get = async |path: &str| {
        let url = format!("{}{path}", running.deck_origin);
        http.get(url).send().await.unwrap()
    };
    let redirect = get("/__t3deck__").await;
    assert_eq!(redirect.status(), StatusCode::PERMANENT_REDIRECT);
    assert_eq!(redirect.headers()["location"], "/__t3deck__/");

    let page = get("/__t3deck__/").await;
    assert_eq!(page.status(), StatusCode::OK);
    let headers = page.headers().clone();
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(
        headers["content-security-policy"],
        "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         frame-src 'self'; frame-ancestors 'none'"
    );
    let html = page.text().await.unwrap();
    assert_eq!(html.matches("<meta name=\"t3deck-token\"").count(), 1);
    assert!(!html.contains(MARKER));
}

#[tokio::test]
async fn paths_of_the_deck_never_reach_t3_code() {
    let (_, running) = start().await;
    let status = async |method, path: &str| {
        let url = format!("{}{path}", running.deck_url);
        http().request(method, url).send().await.unwrap().status()
    };
    for path in ["index.html", "unknown", "api/unknown", "assets/unknown.js"] {
        assert_eq!(status(Method::GET, path).await, StatusCode::NOT_FOUND);
    }
    for path in ["", "api/state"] {
        let status = status(Method::POST, path).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    }
}

#[tokio::test]
async fn the_deck_publishes_its_state() {
    let (_, running) = start().await;
    let state: Value = http()
        .get(format!("{}api/state", running.deck_url))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(state["proxyOrigin"], running.proxy_origin);
    assert_eq!(state["canPair"], false);
    let mut events = http()
        .get(format!("{}api/events", running.deck_url))
        .send()
        .await
        .unwrap()
        .bytes_stream();
    let first = events.next().await.unwrap().unwrap();
    assert!(first.starts_with(b"event: state\ndata: {"));
}
