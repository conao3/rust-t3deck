//! Which `t3 serve` the deck shows.

use std::path::PathBuf;
use t3wire::server::{Endpoint, local_endpoint};
use tokio::sync::watch;
use url::Url;

/// The one server of this process. Without `--server-url` it is the running local server, whose
/// port can change when it restarts.
pub struct Upstream {
    pub server_url: Option<Url>,
    pub base_dir: PathBuf,
    current: watch::Sender<Option<Url>>,
}

/// The origin without a trailing slash, as a browser writes it.
pub fn origin_text(url: &Url) -> String {
    url.origin().ascii_serialization()
}

fn is_same_server(a: &Endpoint, b: &Endpoint) -> bool {
    a.origin == b.origin
        || (a.is_loopback()
            && b.is_loopback()
            && a.origin.scheme() == b.origin.scheme()
            && a.origin.port_or_known_default() == b.origin.port_or_known_default())
}

impl Upstream {
    pub fn new(server_url: Option<Url>, base_dir: PathBuf) -> Self {
        let first = server_url
            .clone()
            .or_else(|| local_endpoint(&base_dir).ok().map(|found| found.origin));
        Self {
            server_url,
            base_dir,
            current: watch::Sender::new(first),
        }
    }

    pub fn current(&self) -> Option<Url> {
        self.current.borrow().clone()
    }

    pub fn set_current(&self, origin: Url) {
        self.current.send_replace(Some(origin));
    }

    /// The running server of `base_dir` on this machine, if it is the one shown here. Its owner can
    /// issue credentials with the `t3` command.
    pub fn local(&self) -> Option<Endpoint> {
        let found = local_endpoint(&self.base_dir).ok()?;
        if !found.is_loopback() {
            return None;
        }
        match &self.server_url {
            None => Some(found),
            Some(url) => {
                let given = Endpoint {
                    origin: url.clone(),
                    local: false,
                };
                is_same_server(&found, &given).then_some(found)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(text: &str) -> Endpoint {
        Endpoint {
            origin: Url::parse(text).unwrap(),
            local: false,
        }
    }

    #[test]
    fn loopback_names_of_one_port_are_one_server() {
        let local = endpoint("http://127.0.0.1:3774");
        for (other, same) in [
            ("http://127.0.0.1:3774/", true),
            ("http://localhost:3774", true),
            ("http://[::1]:3774", true),
            ("http://127.0.0.1:3775", false),
            ("https://127.0.0.1:3774", false),
            ("http://t3.example:3774", false),
        ] {
            assert_eq!(is_same_server(&local, &endpoint(other)), same, "{other}");
        }
    }

    #[test]
    fn a_server_is_local_only_when_the_base_dir_runs_it() {
        let upstream = Upstream::new(
            Some(Url::parse("http://127.0.0.1:3774").unwrap()),
            "/nonexistent".into(),
        );
        assert!(upstream.local().is_none());
        assert_eq!(
            origin_text(&upstream.current().unwrap()),
            "http://127.0.0.1:3774"
        );
    }
}
