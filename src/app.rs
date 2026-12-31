//! Starts both servers and the thread stream.

use crate::config::Config;
use crate::deck::Deck;
use crate::graph;
use crate::proxy::Proxy;
use crate::stream::{Feed, Settings};
use crate::upstream::Upstream;
use axum::Router;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use url::Url;

#[derive(Debug, Clone)]
pub struct Options {
    pub server_url: Option<Url>,
    pub base_dir: PathBuf,
    pub port: u16,
    /// Without a port, the preferred one of the settings is used when it is free
    pub proxy_port: Option<u16>,
    pub auto_pair: bool,
    /// The settings file
    pub config: PathBuf,
    /// Overrides the stored setting for this run
    pub show_settled: Option<bool>,
}

/// The addresses of a running deck. Both use 127.0.0.1 and never `localhost`, because the session
/// cookie of T3 Code reaches the embedded page only when both pages belong to one site.
#[derive(Debug, Clone)]
pub struct Running {
    pub deck_origin: String,
    pub proxy_origin: String,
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

/// Must run inside a Tokio runtime, which keeps the servers alive.
pub async fn start(options: Options) -> Result<Running, Box<dyn std::error::Error>> {
    let config = Config::load(&options.config)?;
    let (deck_listener, deck_origin) = bind(options.port).await?;
    let (proxy_listener, proxy_origin) = match options.proxy_port {
        Some(port) => bind(port).await?,
        None => bind_preferred(config.preferences.proxy_port).await?,
    };
    let upstream = Arc::new(Upstream::new(options.server_url, options.base_dir));
    let feed = Arc::new(Feed::new(
        upstream.clone(),
        proxy_origin.clone(),
        options.auto_pair,
        Settings {
            config,
            path: options.config,
            show_settled: options.show_settled,
        },
    ));
    let schema = graph::schema(feed.clone());
    feed.publish_once(&schema).await;
    let proxy = Proxy::new(upstream, proxy_origin.clone(), deck_origin.clone())?;
    serve(proxy_listener, proxy.router());
    let deck = Deck {
        feed: feed.clone(),
        schema: schema.clone(),
        origin: deck_origin.clone(),
    };
    serve(deck_listener, deck.router());
    let publisher = feed.clone();
    tokio::spawn(async move { publisher.publish(schema).await });
    tokio::spawn(async move { feed.follow().await });
    Ok(Running {
        deck_origin,
        proxy_origin,
    })
}
