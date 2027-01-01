//! A person's picture (avatar, cover) from the web.

use crate::client::is_picture;
use anyhow::{Result, bail};
use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

/// Bytes one picture may have.
const BIGGEST: u64 = 8 * 1024 * 1024;

/// The picture's file. Every address on the way is checked, not only the first.
pub fn fetch(url: &str) -> Result<Vec<u8>> {
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).redirects(0).try_proxy_from_env(true).build());
    let mut at = url::Url::parse(url)?;
    for _ in 0..4 {
        if !is_picture(&at) {
            break;
        }
        // The error says the address, which names a person: only its kind goes on.
        let answer = AGENT.request_url("GET", &at).call().map_err(|e| anyhow::anyhow!("{:?}", e.kind()))?;
        if let Some(next) = answer.header("location").filter(|_| (300..400).contains(&answer.status())) {
            at = at.join(next)?;
            continue;
        }
        let mut bytes = Vec::new();
        answer.into_reader().take(BIGGEST + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > BIGGEST {
            bail!("too big");
        }
        return Ok(bytes);
    }
    bail!("not an address for pictures")
}
