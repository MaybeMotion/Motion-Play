//! Web requests: Steam's store and Web API, SteamGridDB, IGDB, and artwork
//! downloads. Always called from background threads, with short timeouts so
//! a slow network never holds anything up.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

const MAX_JSON_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 40 * 1024 * 1024;

/// Why a request failed. `Offline` is worth trying again later; `NotFound`
/// and `Refused` aren't.
#[derive(Debug, Clone, PartialEq)]
pub enum NetError {
    Offline(String),
    NotFound,
    Refused(String),
    Other(String),
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::Offline(why) => write!(f, "couldn't connect ({why})"),
            NetError::NotFound => write!(f, "not found"),
            NetError::Refused(why) => write!(f, "{why}"),
            NetError::Other(why) => write!(f, "{why}"),
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("MotionPlay/", env!("CARGO_PKG_VERSION")))
        .build()
}

fn map_err(e: ureq::Error) -> NetError {
    match e {
        ureq::Error::Status(401 | 403, _) => NetError::Refused("the server refused the key (check it in Settings)".into()),
        ureq::Error::Status(404, _) => NetError::NotFound,
        ureq::Error::Status(429, _) => NetError::Offline("asked to slow down".into()),
        ureq::Error::Status(code, _) if code >= 500 => NetError::Offline(format!("server error {code}")),
        ureq::Error::Status(code, _) => NetError::Other(format!("the server answered {code}")),
        ureq::Error::Transport(t) => NetError::Offline(t.kind().to_string()),
    }
}

fn read_json(resp: ureq::Response) -> Result<serde_json::Value, NetError> {
    let mut body = Vec::new();
    resp.into_reader()
        .take(MAX_JSON_BYTES)
        .read_to_end(&mut body)
        .map_err(|e| NetError::Offline(e.to_string()))?;
    serde_json::from_slice(&body).map_err(|e| NetError::Other(format!("unexpected reply ({e})")))
}

/// GETs a URL and parses the reply as JSON.
pub fn get_json(url: &str) -> Result<serde_json::Value, NetError> {
    get_json_with(url, &[])
}

/// GET with extra headers (e.g. `("Authorization", "Bearer …")`).
pub fn get_json_with(url: &str, headers: &[(&str, &str)]) -> Result<serde_json::Value, NetError> {
    let mut req = agent().get(url);
    for (k, v) in headers {
        req = req.set(k, v);
    }
    read_json(req.call().map_err(map_err)?)
}

/// POSTs a text body (IGDB queries, token requests) and parses the JSON reply.
pub fn post_json(url: &str, headers: &[(&str, &str)], body: &str) -> Result<serde_json::Value, NetError> {
    let mut req = agent().post(url);
    for (k, v) in headers {
        req = req.set(k, v);
    }
    read_json(req.send_string(body).map_err(map_err)?)
}

/// Downloads a picture to `dest` (written whole or not at all). Checks it
/// really is an image before keeping it.
pub fn download_image(url: &str, dest: &Path) -> Result<(), NetError> {
    let resp = agent().get(url).call().map_err(map_err)?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(MAX_IMAGE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| NetError::Offline(e.to_string()))?;
    if image::guess_format(&bytes).is_err() {
        return Err(NetError::Other("not a picture".into()));
    }
    crate::paths::write_atomic(dest, &bytes).map_err(|e| NetError::Other(e.to_string()))
}

/// Encodes text for a URL path or query (`Risk of Rain 2` → `Risk%20of%20Rain%202`).
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding() {
        assert_eq!(encode("Risk of Rain 2"), "Risk%20of%20Rain%202");
        assert_eq!(encode("Café/ü"), "Caf%C3%A9%2F%C3%BC");
    }
}
