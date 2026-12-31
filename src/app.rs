//! Starts the server and the thread stream.

use crate::config::Config;
use crate::deck::{self, Deck};
use crate::graph;
use crate::proxy::Proxy;
use crate::stream::{Feed, Settings};
use crate::upstream::Upstream;
use axum::Router;
use axum::extract::{Request, State};
use axum::http::header::HOST;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use url::Url;

#[derive(Debug, Clone)]
pub struct Options {
    pub server_url: Option<Url>,
    pub base_dir: PathBuf,
    /// Zero picks a free port. Without a port, the one of the settings is used when it is free
    pub port: Option<u16>,
    pub auto_pair: bool,
    /// The settings file
    pub config: PathBuf,
    /// Overrides the stored setting for this run
    pub show_settled: Option<bool>,
}

/// The addresses of a running deck. The deck page and the embedded T3 Code share one origin, because
/// WebKit keeps the storage of a frame from another origin in memory only.
#[derive(Debug, Clone)]
pub struct Running {
    pub deck_origin: String,
    /// The same as `deck_origin`
    pub proxy_origin: String,
    /// The page to open
    pub deck_url: String,
}

async fn bind(port: u16) -> std::io::Result<(TcpListener, String)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|e| std::io::Error::new(e.kind(), format!("cannot listen on port {port}: {e}")))?;
    let origin = format!("http://{}", listener.local_addr()?);
    Ok((listener, origin))
}

/// Uses the preferred port, or any free one when another program has it.
async fn bind_preferred(port: u16) -> std::io::Result<(TcpListener, String)> {
    match bind(port).await {
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
            eprintln!(
                "t3deck: {error}; T3 Code uses a free port in this run and does not find its \
                 stored settings"
            );
            bind(0).await
        }
        result => result,
    }
}

fn serve(listener: TcpListener, router: Router) {
    tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, router).await {
            eprintln!("t3deck: the server stopped: {error}");
        }
    });
}

/// Whether the request names this server. A website can point its own name at 127.0.0.1, and then
/// the browser treats this server as part of that website.
fn has_host(headers: &HeaderMap, origin: &str) -> bool {
    headers
        .get(HOST)
        .and_then(|host| host.to_str().ok())
        .is_some_and(|host| origin.strip_prefix("http://") == Some(host))
}

async fn guard(State(origin): State<Arc<str>>, request: Request, next: Next) -> Response {
    if has_host(request.headers(), &origin) {
        return next.run(request).await;
    }
    let message = format!("open {} instead\n", deck::url(&origin));
    (StatusCode::FORBIDDEN, message).into_response()
}

/// Must run inside a Tokio runtime, which keeps the server alive.
pub async fn start(options: Options) -> Result<Running, Box<dyn std::error::Error>> {
    let config = Config::load(&options.config)?;
    let (listener, origin) = match options.port {
        Some(port) => bind(port).await?,
        None => bind_preferred(config.preferences.proxy_port).await?,
    };
    let upstream = Arc::new(Upstream::new(options.server_url, options.base_dir));
    let feed = Arc::new(Feed::new(
        upstream.clone(),
        origin.clone(),
        options.auto_pair,
        Settings {
            config,
            path: options.config,
            show_settled: options.show_settled,
        },
    ));
    let schema = graph::schema(feed.clone());
    feed.publish_once(&schema).await;
    let proxy = Proxy::new(upstream, origin.clone())?;
    let deck = Deck {
        feed: feed.clone(),
        schema: schema.clone(),
        origin: origin.clone(),
        token: deck::random_hex::<32>()?,
    };
    // The proxy takes every path that the deck leaves.
    let router = deck.router().merge(proxy.router());
    let guard = middleware::from_fn_with_state(Arc::from(origin.as_str()), guard);
    serve(listener, router.layer(guard));
    let publisher = feed.clone();
    tokio::spawn(async move { publisher.publish(schema).await });
    tokio::spawn(async move { feed.follow().await });
    Ok(Running {
        deck_url: deck::url(&origin),
        deck_origin: origin.clone(),
        proxy_origin: origin,
    })
}
