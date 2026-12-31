//! Header rules of the reverse proxy. Pure functions, so the rules are testable without a server.

use axum::http::header::{
    ACCEPT_ENCODING, CONNECTION, CONTENT_SECURITY_POLICY, HOST, LOCATION, ORIGIN, REFERER,
    SET_COOKIE, X_FRAME_OPTIONS,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue};

/// The origins on both sides of the proxy and the only page that may embed it.
#[derive(Debug, Clone, Copy)]
pub struct Origins<'a> {
    pub upstream: &'a str,
    pub proxy: &'a str,
    pub deck: &'a str,
}

const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

fn remove_hop_by_hop(headers: &mut HeaderMap) {
    let named: Vec<HeaderName> = headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|name| name.trim().parse().ok())
        .collect();
    for name in named {
        headers.remove(name);
    }
    for name in HOP_BY_HOP {
        headers.remove(name);
    }
}

/// Moves `value` from one origin to another. Anything outside `from` gives `None`.
fn move_origin(value: &str, from: &str, to: &str) -> Option<String> {
    let rest = value.strip_prefix(from)?;
    (rest.is_empty() || rest.starts_with(['/', '?', '#'])).then(|| format!("{to}{rest}"))
}

fn rewrite(headers: &mut HeaderMap, name: HeaderName, from: &str, to: &str) {
    let moved = headers
        .get(&name)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| move_origin(value, from, to))
        .and_then(|value| HeaderValue::from_str(&value).ok());
    if let Some(value) = moved {
        headers.insert(name, value);
    }
}

/// The headers sent to `t3 serve`. The HTTP client adds `Host` from the upstream URL.
///
/// Only the origin of the proxy itself becomes the upstream origin. T3 Code accepts its session
/// cookie from its own origin only, and cookies span ports, so rewriting a foreign origin would
/// let any other local page act as the user.
pub fn upstream_request(incoming: &HeaderMap, origins: Origins<'_>) -> HeaderMap {
    let mut headers = incoming.clone();
    remove_hop_by_hop(&mut headers);
    // An uncompressed answer can take the bridge script as it is.
    headers.remove(ACCEPT_ENCODING);
    headers.remove(HOST);
    let forwarded: Vec<HeaderName> = headers
        .keys()
        .filter(|name| name.as_str() == "forwarded" || name.as_str().starts_with("x-forwarded-"))
        .cloned()
        .collect();
    for name in forwarded {
        headers.remove(name);
    }
    rewrite(&mut headers, ORIGIN, origins.proxy, origins.upstream);
    rewrite(&mut headers, REFERER, origins.proxy, origins.upstream);
    headers
}

/// The headers of an upgrade request. The WebSocket client writes the handshake itself.
pub fn upstream_upgrade(incoming: &HeaderMap, origins: Origins<'_>) -> HeaderMap {
    let mut headers = upstream_request(incoming, origins);
    for name in [
        "sec-websocket-key",
        "sec-websocket-version",
        "sec-websocket-accept",
        // The proxy reads and writes whole messages, so neither side may compress frames.
        "sec-websocket-extensions",
    ] {
        headers.remove(name);
    }
    headers
}

fn directives(policy: &str) -> impl Iterator<Item = &str> {
    policy.split(';').map(str::trim).filter(|d| !d.is_empty())
}

fn directive_name(directive: &str) -> String {
    directive
        .split_ascii_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Removes `frame-ancestors` from one `Content-Security-Policy` value, which can hold several
/// policies. `None` means that nothing else was in it.
pub fn strip_frame_ancestors(value: &str) -> Option<String> {
    let policies: Vec<String> = value
        .split(',')
        .map(|policy| {
            directives(policy)
                .filter(|directive| directive_name(directive) != "frame-ancestors")
                .collect::<Vec<_>>()
                .join("; ")
        })
        .filter(|policy| !policy.is_empty())
        .collect();
    (!policies.is_empty()).then(|| policies.join(", "))
}

/// Whether the response is a locked-down document, such as a file preview or an OAuth approval
/// page, instead of the app. Those keep their own framing rules and never get the bridge.
pub fn is_isolated(headers: &HeaderMap) -> bool {
    headers
        .get_all(CONTENT_SECURITY_POLICY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .flat_map(directives)
        .any(|directive| {
            directive_name(directive) == "sandbox"
                || directive.eq_ignore_ascii_case("default-src 'none'")
        })
}

/// The headers returned to the browser.
///
/// The framing ban of the app is narrowed to the deck instead of dropped, because the proxy would
/// otherwise let every website frame a signed-in T3 Code.
pub fn downstream_response(upstream: &HeaderMap, origins: Origins<'_>) -> HeaderMap {
    let mut headers = upstream.clone();
    remove_hop_by_hop(&mut headers);
    rewrite(&mut headers, LOCATION, origins.upstream, origins.proxy);
    if origins.upstream.starts_with("https:") {
        drop_secure_cookies(&mut headers);
    }
    if is_isolated(&headers) {
        return headers;
    }
    let policies: Vec<String> = headers
        .get_all(CONTENT_SECURITY_POLICY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_string)
        .collect();
    let restricted = headers.remove(X_FRAME_OPTIONS).is_some()
        || policies
            .iter()
            .flat_map(|value| value.split(','))
            .flat_map(directives)
            .any(|directive| directive_name(directive) == "frame-ancestors");
    if !restricted {
        return headers;
    }
    headers.remove(CONTENT_SECURITY_POLICY);
    let kept = policies
        .iter()
        .filter_map(|value| strip_frame_ancestors(value));
    let framing = format!("frame-ancestors 'self' {}", origins.deck);
    for policy in kept.chain([framing]) {
        if let Ok(value) = HeaderValue::from_str(&policy) {
            headers.append(CONTENT_SECURITY_POLICY, value);
        }
    }
    headers
}

/// The proxy speaks HTTP on loopback, where a browser may refuse the `Secure` cookies of an HTTPS
/// server.
fn drop_secure_cookies(headers: &mut HeaderMap) {
    let cookies: Vec<HeaderValue> = headers
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|value| {
            let kept: Vec<&str> = value
                .to_str()
                .ok()?
                .split(';')
                .map(str::trim)
                .filter(|part| !part.eq_ignore_ascii_case("secure"))
                .collect();
            HeaderValue::from_str(&kept.join("; ")).ok()
        })
        .collect();
    headers.remove(SET_COOKIE);
    for cookie in cookies {
        headers.append(SET_COOKIE, cookie);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINS: Origins<'static> = Origins {
        upstream: "http://127.0.0.1:3774",
        proxy: "http://127.0.0.1:4001",
        deck: "http://127.0.0.1:4000",
    };

    fn map(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(*name, value.parse().unwrap());
        }
        headers
    }

    fn policies(headers: &HeaderMap) -> Vec<&str> {
        headers
            .get_all(CONTENT_SECURITY_POLICY)
            .iter()
            .map(|value| value.to_str().unwrap())
            .collect()
    }

    #[test]
    fn requests_of_the_proxy_origin_look_like_requests_of_the_upstream_origin() {
        let headers = upstream_request(
            &map(&[
                ("host", "127.0.0.1:4001"),
                ("origin", "http://127.0.0.1:4001"),
                ("referer", "http://127.0.0.1:4001/env/thread?x=1"),
                ("cookie", "t3_session_3774_x=1"),
                ("accept-encoding", "gzip, br"),
                ("connection", "keep-alive, x-private"),
                ("x-private", "1"),
                ("x-forwarded-host", "evil.example"),
                ("forwarded", "host=evil.example"),
            ]),
            ORIGINS,
        );
        assert_eq!(
            headers,
            map(&[
                ("origin", "http://127.0.0.1:3774"),
                ("referer", "http://127.0.0.1:3774/env/thread?x=1"),
                ("cookie", "t3_session_3774_x=1"),
            ])
        );
    }

    #[test]
    fn foreign_origins_reach_the_upstream_unchanged() {
        for origin in [
            "http://127.0.0.1:40010",
            "http://127.0.0.1:5173",
            "https://evil.example",
            "null",
        ] {
            let headers = upstream_request(&map(&[("origin", origin)]), ORIGINS);
            assert_eq!(headers, map(&[("origin", origin)]));
        }
    }

    #[test]
    fn upgrades_keep_the_subprotocol_and_leave_the_handshake_to_the_client() {
        let headers = upstream_upgrade(
            &map(&[
                ("connection", "Upgrade"),
                ("upgrade", "websocket"),
                ("sec-websocket-key", "k"),
                ("sec-websocket-version", "13"),
                ("sec-websocket-extensions", "permessage-deflate"),
                ("sec-websocket-protocol", "t3"),
                ("origin", "http://127.0.0.1:4001"),
            ]),
            ORIGINS,
        );
        assert_eq!(
            headers,
            map(&[
                ("sec-websocket-protocol", "t3"),
                ("origin", "http://127.0.0.1:3774"),
            ])
        );
    }

    #[test]
    fn frame_ancestors_is_removed_from_every_policy() {
        for (value, expected) in [
            ("frame-ancestors 'none'", None),
            (
                "default-src 'self'; Frame-Ancestors 'none'; img-src data:",
                Some("default-src 'self'; img-src data:"),
            ),
            (
                "frame-ancestors 'none', script-src 'self';",
                Some("script-src 'self'"),
            ),
            ("script-src 'self'", Some("script-src 'self'")),
        ] {
            assert_eq!(strip_frame_ancestors(value).as_deref(), expected, "{value}");
        }
    }

    #[test]
    fn the_app_can_be_framed_by_the_deck_only() {
        let headers = downstream_response(
            &map(&[
                ("x-frame-options", "DENY"),
                (
                    "content-security-policy",
                    "frame-ancestors 'none'; img-src data:",
                ),
            ]),
            ORIGINS,
        );
        assert!(!headers.contains_key(X_FRAME_OPTIONS));
        assert_eq!(
            policies(&headers),
            [
                "img-src data:",
                "frame-ancestors 'self' http://127.0.0.1:4000"
            ]
        );
    }

    #[test]
    fn isolated_documents_keep_their_policy() {
        for policy in [
            "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'",
            "sandbox allow-scripts",
        ] {
            let upstream = map(&[
                ("x-frame-options", "DENY"),
                ("content-security-policy", policy),
            ]);
            assert!(is_isolated(&upstream));
            assert_eq!(downstream_response(&upstream, ORIGINS), upstream);
        }
        assert!(!is_isolated(&map(&[(
            "content-security-policy",
            "frame-ancestors 'none'"
        )])));
    }

    #[test]
    fn unrestricted_responses_get_no_policy() {
        let upstream = map(&[("content-type", "text/css")]);
        assert_eq!(downstream_response(&upstream, ORIGINS), upstream);
    }

    #[test]
    fn redirects_stay_on_the_proxy() {
        for (location, expected) in [
            ("http://127.0.0.1:3774/pair", "http://127.0.0.1:4001/pair"),
            ("/pair", "/pair"),
            ("http://127.0.0.1:37740/", "http://127.0.0.1:37740/"),
        ] {
            let headers = downstream_response(&map(&[("location", location)]), ORIGINS);
            assert_eq!(headers[LOCATION], expected);
        }
    }

    #[test]
    fn only_cookies_of_an_https_server_lose_secure() {
        let cookie = map(&[("set-cookie", "a=1; Path=/; Secure; HttpOnly")]);
        assert_eq!(downstream_response(&cookie, ORIGINS), cookie);
        let remote = Origins {
            upstream: "https://t3.example",
            ..ORIGINS
        };
        assert_eq!(
            downstream_response(&cookie, remote)[SET_COOKIE],
            "a=1; Path=/; HttpOnly"
        );
    }
}
