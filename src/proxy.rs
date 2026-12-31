//! The reverse proxy that gives the T3 Code web UI an origin of its own.

use crate::bridge;
use crate::headers::{
    Origins, downstream_response, is_isolated, upstream_request, upstream_upgrade,
};
use crate::upstream::{Upstream, origin_text};
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::ws::{self, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE, ETAG, HOST, LAST_MODIFIED,
    SEC_WEBSOCKET_PROTOCOL, TRANSFER_ENCODING, UPGRADE,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error as SocketError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_HTML_BYTES: usize = 16 * 1024 * 1024;
/// Thread snapshots arrive as one message.
const MAX_MESSAGE_BYTES: usize = 256 * 1024 * 1024;

pub struct Proxy {
    pub upstream: Arc<Upstream>,
    pub proxy_origin: String,
    pub deck_origin: String,
    bridge: String,
    http: reqwest::Client,
}

impl Proxy {
    pub fn new(
        upstream: Arc<Upstream>,
        proxy_origin: String,
        deck_origin: String,
    ) -> reqwest::Result<Self> {
        Ok(Self {
            upstream,
            proxy_origin,
            bridge: bridge::element(&deck_origin),
            deck_origin,
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(CONNECT_TIMEOUT)
                .build()?,
        })
    }

    pub fn router(self) -> Router {
        Router::new().fallback(handle).with_state(Arc::new(self))
    }
}

/// Whether the request names this server. A website can point its own name at 127.0.0.1, and then
/// the browser treats this server as part of that website.
pub fn has_host(headers: &HeaderMap, origin: &str) -> bool {
    headers
        .get(HOST)
        .and_then(|host| host.to_str().ok())
        .is_some_and(|host| origin.strip_prefix("http://") == Some(host))
}

fn unavailable(message: &str) -> Response {
    let message = message.replace('&', "&amp;").replace('<', "&lt;");
    let page = format!(
        "<!doctype html><meta charset=utf-8><meta http-equiv=refresh content=3><title>t3deck</title>\
         <style>body{{font:14px system-ui;background:#14171c;color:#e8eaed;padding:2rem}}</style>\
         <p>T3 Code is not reachable. This page tries again every 3 seconds.<p>{message}"
    );
    (
        StatusCode::BAD_GATEWAY,
        [(CACHE_CONTROL, "no-store")],
        Html(page),
    )
        .into_response()
}

async fn handle(State(proxy): State<Arc<Proxy>>, request: Request) -> Response {
    if !has_host(request.headers(), &proxy.proxy_origin) {
        return (
            StatusCode::FORBIDDEN,
            format!("open {} instead\n", proxy.proxy_origin),
        )
            .into_response();
    }
    let Some(upstream) = proxy.upstream.current() else {
        return unavailable("No running t3 serve was found.");
    };
    let upstream = origin_text(&upstream);
    let origins = Origins {
        upstream: &upstream,
        proxy: &proxy.proxy_origin,
        deck: &proxy.deck_origin,
    };
    let upgrade = request
        .headers()
        .get(UPGRADE)
        .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"websocket"));
    if upgrade {
        forward_socket(request, origins).await
    } else {
        proxy.forward(request, origins).await
    }
}

/// The path is appended as text, because joining a path such as `//host` would leave the origin.
fn target(origin: &str, request: &Request) -> String {
    let path = request
        .uri()
        .path_and_query()
        .map_or("/", |path| path.as_str());
    format!("{origin}{path}")
}

fn is_html(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("text/html"))
}

impl Proxy {
    async fn forward(&self, request: Request, origins: Origins<'_>) -> Response {
        let method = request.method().clone();
        let has_body = request.headers().contains_key(CONTENT_LENGTH)
            || request.headers().contains_key(TRANSFER_ENCODING);
        let mut outgoing = self
            .http
            .request(method.clone(), target(origins.upstream, &request))
            .headers(upstream_request(request.headers(), origins));
        if has_body {
            outgoing = outgoing.body(reqwest::Body::wrap_stream(
                request.into_body().into_data_stream(),
            ));
        }
        let answer = match outgoing.send().await {
            Ok(answer) => answer,
            Err(error) => return unavailable(&t3wire::server::root_cause(&error)),
        };
        let status = answer.status();
        let mut headers = downstream_response(answer.headers(), origins);
        let inject = method == Method::GET
            && status.is_success()
            && status != StatusCode::PARTIAL_CONTENT
            && is_html(&headers)
            && !headers.contains_key(CONTENT_ENCODING)
            && !is_isolated(&headers);
        let body = Body::from_stream(answer.bytes_stream());
        let body = if inject {
            match to_bytes(body, MAX_HTML_BYTES).await {
                Ok(html) => {
                    // The script names this run of the deck, so no cache may keep the page.
                    headers.remove(CONTENT_LENGTH);
                    headers.remove(ETAG);
                    headers.remove(LAST_MODIFIED);
                    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
                    Body::from(self.with_bridge(html))
                }
                Err(error) => return unavailable(&error.to_string()),
            }
        } else {
            body
        };
        let mut response = Response::new(body);
        *response.status_mut() = status;
        *response.headers_mut() = headers;
        response
    }

    fn with_bridge(&self, html: Bytes) -> Bytes {
        match std::str::from_utf8(&html) {
            Ok(text) => bridge::inject(text, &self.bridge).into(),
            Err(_) => html,
        }
    }
}

type Upstreamed = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Connects to the server first, so that its refusal reaches the browser as the HTTP answer.
async fn forward_socket(request: Request, origins: Origins<'_>) -> Response {
    let url = target(origins.upstream, &request).replacen("http", "ws", 1);
    let (mut parts, _) = request.into_parts();
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    let mut outgoing = match url.into_client_request() {
        Ok(outgoing) => outgoing,
        Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
    };
    outgoing
        .headers_mut()
        .extend(upstream_upgrade(&parts.headers, origins));
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_MESSAGE_BYTES));
    let connect = connect_async_with_config(outgoing, Some(config), true);
    let (upstream, answer) = match tokio::time::timeout(CONNECT_TIMEOUT, connect).await {
        Ok(Ok(connected)) => connected,
        Ok(Err(SocketError::Http(refusal))) => {
            let (refusal, body) = refusal.into_parts();
            let mut response = Response::new(Body::from(body.unwrap_or_default()));
            *response.status_mut() = refusal.status;
            *response.headers_mut() = downstream_response(&refusal.headers, origins);
            // The body can be shorter than announced, because the client stops reading early.
            response.headers_mut().remove(CONTENT_LENGTH);
            return response;
        }
        Ok(Err(error)) => return unavailable(&error.to_string()),
        Err(_) => return unavailable("The WebSocket connection timed out."),
    };
    let protocol = answer
        .headers()
        .get(SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let upgrade = upgrade
        .max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES);
    match protocol {
        Some(protocol) => upgrade.protocols([protocol]),
        None => upgrade,
    }
    .on_upgrade(move |browser| relay(browser, upstream))
}

async fn relay(browser: WebSocket, upstream: Upstreamed) {
    let (mut to_browser, mut from_browser) = browser.split();
    let (mut to_upstream, mut from_upstream) = upstream.split();
    let up = async {
        while let Some(Ok(message)) = from_browser.next().await {
            if to_upstream.send(to_tungstenite(message)).await.is_err() {
                break;
            }
        }
        let _ = to_upstream.close().await;
    };
    let down = async {
        while let Some(Ok(message)) = from_upstream.next().await {
            let Some(message) = to_axum(message) else {
                continue;
            };
            if to_browser.send(message).await.is_err() {
                break;
            }
        }
        let _ = to_browser.close().await;
    };
    tokio::pin!(up, down);
    // When one side ends, the other gets a moment for its closing handshake.
    tokio::select! {
        () = &mut up => { let _ = tokio::time::timeout(CLOSE_TIMEOUT, down).await; }
        () = &mut down => { let _ = tokio::time::timeout(CLOSE_TIMEOUT, up).await; }
    }
}

fn to_tungstenite(message: ws::Message) -> Message {
    match message {
        ws::Message::Text(text) => Message::text(text.as_str()),
        ws::Message::Binary(data) => Message::Binary(data),
        ws::Message::Ping(data) => Message::Ping(data),
        ws::Message::Pong(data) => Message::Pong(data),
        ws::Message::Close(frame) => Message::Close(frame.map(|frame| CloseFrame {
            code: frame.code.into(),
            reason: frame.reason.as_str().into(),
        })),
    }
}

fn to_axum(message: Message) -> Option<ws::Message> {
    Some(match message {
        Message::Text(text) => ws::Message::text(text.as_str()),
        Message::Binary(data) => ws::Message::Binary(data),
        Message::Ping(data) => ws::Message::Ping(data),
        Message::Pong(data) => ws::Message::Pong(data),
        Message::Close(frame) => ws::Message::Close(frame.map(|frame| ws::CloseFrame {
            code: frame.code.into(),
            reason: frame.reason.as_str().into(),
        })),
        Message::Frame(_) => return None,
    })
}
