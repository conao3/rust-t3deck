//! The server of the deck itself: the sidebar page, the live state and pairing.

use crate::graph::DeckSchema;
use crate::pair;
use crate::proxy::has_host;
use crate::stream::Feed;
use async_graphql_axum::{GraphQLRequest, GraphQLResponse};
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ORIGIN, REFERRER_POLICY,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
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

pub struct Deck {
    pub feed: Arc<Feed>,
    pub schema: DeckSchema,
    pub origin: String,
}

/// The thread list of a remote host arrives in one request.
const MAX_REQUEST_BYTES: usize = 32 * 1024 * 1024;

impl Deck {
    pub fn router(self) -> Router {
        let deck = Arc::new(self);
        Router::new()
            .route("/api/state", get(state))
            .route("/api/events", get(events))
            .route("/api/graphql", post(graphql))
            .route("/api/pair-local", post(pair_local))
            .fallback(asset)
            .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES))
            .layer(middleware::from_fn_with_state(deck.clone(), guard))
            .with_state(deck)
    }
}

async fn guard(State(deck): State<Arc<Deck>>, request: Request, next: Next) -> Response {
    if !has_host(request.headers(), &deck.origin) {
        return (
            StatusCode::FORBIDDEN,
            format!("open {} instead\n", deck.origin),
        )
            .into_response();
    }
    let mut response = next.run(request).await;
    let policy = format!(
        "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         frame-src {}; frame-ancestors 'none'",
        deck.feed.proxy_origin
    );
    let headers = response.headers_mut();
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        headers.insert(CONTENT_SECURITY_POLICY, policy);
    }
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
/// the user. The embedded T3 Code has another origin and is refused with all other pages.
async fn graphql(
    State(deck): State<Arc<Deck>>,
    headers: HeaderMap,
    request: GraphQLRequest,
) -> Response {
    let origin = headers.get(ORIGIN).map(HeaderValue::as_bytes);
    if origin.is_some_and(|origin| origin != deck.origin.as_bytes()) {
        return refuse(StatusCode::FORBIDDEN, "only the deck page can use this API");
    }
    let answer = deck.schema.execute(request.into_inner()).await;
    GraphQLResponse::from(answer).into_response()
}

/// Issues a pairing token, which gives full access to T3 Code. Only the deck page may ask, and only
/// for the server of this user on this machine.
async fn pair_local(State(deck): State<Arc<Deck>>, headers: HeaderMap) -> Response {
    if headers.get(ORIGIN).map(HeaderValue::as_bytes) != Some(deck.origin.as_bytes()) {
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

async fn asset(uri: Uri) -> Response {
    let path = match uri.path().trim_start_matches('/') {
        "" => "index.html",
        path => path,
    };
    let Some(file) = Assets::get(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // Vite names the files in `assets/` by their content.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let kind = mime_guess::from_path(path).first_or_octet_stream();
    (
        [(CONTENT_TYPE, kind.as_ref()), (CACHE_CONTROL, cache)],
        file.data.into_owned(),
    )
        .into_response()
}
