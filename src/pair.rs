//! Signs the embedded browser in to the local server.

use serde::Deserialize;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Issued {
    credential: String,
}

/// Issues a one-time token with the `t3` command. The token grants the standard client scopes and
/// is never logged.
pub async fn create_token(base_dir: &Path) -> Result<String, String> {
    let output = tokio::process::Command::new("t3")
        .args(["auth", "pairing", "create", "--base-dir"])
        .arg(base_dir)
        .args(["--ttl", "5m", "--label", "t3deck", "--json"])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(TIMEOUT, output)
        .await
        .map_err(|_| "t3 auth pairing create did not finish".to_string())?
        .map_err(|e| format!("cannot run t3 auth pairing create: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "t3 auth pairing create failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse(&output.stdout)
}

fn parse(output: &[u8]) -> Result<String, String> {
    serde_json::from_slice::<Issued>(output)
        .map(|issued| issued.credential)
        .map_err(|_| "t3 auth pairing create did not print a pairing token".to_string())
}

/// The page that exchanges the token for a session cookie. A query always loads the page again;
/// a fragment would not when T3 Code already shows `/`.
pub fn bootstrap_url(proxy_origin: &str, token: &str) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("token", token)
        .finish();
    format!("{proxy_origin}/?{query}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_comes_from_the_credential_field() {
        let token = parse(br#"{"id":"i","credential":"AB C","scopes":[]}"#).unwrap();
        assert_eq!(
            bootstrap_url("http://127.0.0.1:4001", &token),
            "http://127.0.0.1:4001/?token=AB+C"
        );
    }

    #[test]
    fn unexpected_output_is_not_repeated() {
        assert!(!parse(b"Token: SECRET").unwrap_err().contains("SECRET"));
    }
}
