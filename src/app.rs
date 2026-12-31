//! Starts both servers and the thread stream.

use crate::deck::Deck;
use crate::proxy::Proxy;
use crate::stream::Feed;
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
    pub proxy_port: u16,
    pub auto_pair: bool,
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

fn serve(listener: TcpListener, router: Router) {
    tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, router).await {
            eprintln!("t3deck: the server stopped: {error}");
        }
    });
}

/// Must run inside a Tokio runtime, which keeps the servers alive.
pub async fn start(options: Options) -> Result<Running, Box<dyn std::error::Error>> {
    let (deck_listener, deck_origin) = bind(options.port).await?;
    let (proxy_listener, proxy_origin) = bind(options.proxy_port).await?;
    let upstream = Arc::new(Upstream::new(options.server_url, options.base_dir));
    let feed = Arc::new(Feed::new(
        upstream.clone(),
        proxy_origin.clone(),
        options.auto_pair,
    ));
    let proxy = Proxy::new(upstream, proxy_origin.clone(), deck_origin.clone())?;
    serve(proxy_listener, proxy.router());
    let deck = Deck {
        feed: feed.clone(),
        origin: deck_origin.clone(),
    };
    serve(deck_listener, deck.router());
    let publisher = feed.clone();
    tokio::spawn(async move { publisher.publish().await });
    tokio::spawn(async move { feed.follow().await });
    Ok(Running {
        deck_origin,
        proxy_origin,
    })
}
