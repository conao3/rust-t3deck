//! The part of the server under `/__t3deck__/`: the sidebar page, the live state and pairing.

use crate::bridge;
use crate::graph::DeckSchema;
use crate::pair;
use crate::stream::Feed;
use async_graphql_axum::{GraphQLRequest, GraphQLResponse};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ORIGIN, REFERRER_POLICY,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{Stream, StreamExt};
use rust_embed::RustEmbed;
use serde_json::json;
use std::convert::Infallible;
use std::sync::Arc;
use tokio_stream::wrappers::WatchStream;

#[derive(RustEmbed)]
#[folder = "$OUT_DIR/frontend"]
struct Assets;

const INDEX: &str = "index.html";

/// The paths of the deck. T3 Code has all others.
macro_rules! path {
    ($rest:literal) => {
        concat!("/__t3deck__", $rest)
    };
}

/// Carries the token of the deck page.
pub const TOKEN_HEADER: HeaderName = HeaderName::from_static("x-t3deck-token");

const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; \
                      img-src 'self' data:; frame-src 'self'; frame-ancestors 'none'";

pub struct Deck {
    pub feed: Arc<Feed>,
    pub schema: DeckSchema,
    pub origin: String,
    /// Only the page of this run knows it
    pub token: String,
}

/// The address of the deck page.
pub fn url(origin: &str) -> String {
    format!("{origin}{}", path!("/"))
}

/// Random bytes of the operating system in hexadecimal digits.
pub fn random_hex<const BYTES: usize>() -> Result<String, String> {
    let mut bytes = [0; BYTES];
    getrandom::fill(&mut bytes).map_err(|e| format!("cannot get random bytes: {e}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The thread list of a remote host arrives in one request.
const MAX_REQUEST_BYTES: usize = 32 * 1024 * 1024;

impl Deck {
    pub fn router(self) -> Router {
        let deck = Arc::new(self);
        Router::new()
            .route(path!(""), get(Redirect::permanent(path!("/"))))
            .route(path!("/"), get(index))
            .route(path!("/{*path}"), get(asset))
            .route(path!("/api/state"), get(state))
            .route(path!("/api/events"), get(events))
            .route(path!("/api/graphql"), post(graphql))
            .route(path!("/api/pair-local"), post(pair_local))
            .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES))
            .layer(middleware::map_response(protect))
            .with_state(deck)
    }

    /// Whether the deck page of this run sent the request.
    fn is_page(&self, headers: &HeaderMap) -> bool {
        let is = |name: HeaderName, expected: &str| {
            headers.get(name).map(HeaderValue::as_bytes) == Some(expected.as_bytes())
        };
        is(ORIGIN, &self.origin) && is(TOKEN_HEADER, &self.token)
    }
}

async fn protect(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    response
}

async fn state(State(deck): State<Arc<Deck>>) -> impl IntoResponse {
    let text = deck.feed.subscribe().borrow().to_string();
    (
        [
            (CONTENT_TYPE, "application/json"),
            (CACHE_CONTROL, "no-store"),
        ],
        text,
    )
}

async fn events(
    State(deck): State<Arc<Deck>>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let states = WatchStream::new(deck.feed.subscribe())
        .map(|text| Ok(Event::default().event("state").data(&*text)));
    Sse::new(states).keep_alive(KeepAlive::default())
}

fn refuse(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({"message": message.into()}))).into_response()
}

/// Browsers name the origin of every POST request, so a request without one comes from a program of
/// the user.
async fn graphql(
    State(deck): State<Arc<Deck>>,
    headers: HeaderMap,
    request: GraphQLRequest,
) -> Response {
    if headers.contains_key(ORIGIN) && !deck.is_page(&headers) {
        return refuse(StatusCode::FORBIDDEN, "only the deck page can use this API");
    }
    let answer = deck.schema.execute(request.into_inner()).await;
    GraphQLResponse::from(answer).into_response()
}

/// Issues a pairing token, which gives full access to T3 Code. Only the deck page may ask, and only
/// for the server of this user on this machine.
async fn pair_local(State(deck): State<Arc<Deck>>, headers: HeaderMap) -> Response {
    if !deck.is_page(&headers) {
        return refuse(StatusCode::FORBIDDEN, "only the deck page can pair");
    }
    if deck.feed.upstream.local().is_none() {
        return refuse(
            StatusCode::CONFLICT,
            "pairing needs a local t3 serve; open T3 Code and enter a pairing token instead",
        );
    }
    match pair::create_token(&deck.feed.upstream.base_dir).await {
        Ok(token) => (
            [(CACHE_CONTROL, "no-store")],
            Json(json!({
                "bootstrapUrl": pair::bootstrap_url(&deck.feed.proxy_origin, &token),
            })),
        )
            .into_response(),
        Err(message) => refuse(StatusCode::BAD_GATEWAY, message),
    }
}

/// The page with the token of this run, so no cache may keep it.
async fn index(State(deck): State<Arc<Deck>>) -> Response {
    let Some(file) = Assets::get(INDEX) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let token = format!("<meta name=\"t3deck-token\" content=\"{}\">", deck.token);
    let html = bridge::inject(&String::from_utf8_lossy(&file.data), &token);
    ([(CACHE_CONTROL, "no-store")], Html(html)).into_response()
}

async fn asset(Path(path): Path<String>) -> Response {
    // The page has one address, which adds the token.
    let Some(file) = Assets::get(&path).filter(|_| path != INDEX) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // Vite names the files in `assets/` by their content.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let kind = mime_guess::from_path(&path).first_or_octet_stream();
    (
        [(CONTENT_TYPE, kind.as_ref()), (CACHE_CONTROL, cache)],
        file.data.into_owned(),
    )
        .into_response()
}
