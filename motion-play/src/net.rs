//! Web requests (Steam Web API now; artwork and metadata in Stage 3). Always
//! called from background threads, with short timeouts so a slow network
//! never holds anything up.

use std::io::Read;
use std::time::Duration;

const MAX_BYTES: u64 = 32 * 1024 * 1024;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("MotionPlay/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// GETs a URL and parses the reply as JSON. Errors are short, readable sentences.
pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let resp = agent().get(url).call().map_err(|e| match e {
        ureq::Error::Status(401 | 403, _) => "the server refused the key (check it in Settings)".to_string(),
        ureq::Error::Status(code, _) => format!("the server answered {code}"),
        ureq::Error::Transport(t) => format!("couldn't connect ({})", t.kind()),
    })?;
    let mut body = Vec::new();
    resp.into_reader().take(MAX_BYTES).read_to_end(&mut body).map_err(|e| e.to_string())?;
    serde_json::from_slice(&body).map_err(|e| format!("unexpected reply ({e})"))
}
