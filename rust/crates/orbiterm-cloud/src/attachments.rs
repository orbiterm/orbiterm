//! Files of shared notes, to and from the server's storage. Every error is a code: the API's own, or one of these.

use crate::Client;
use crate::client::sha256_hex;
use orbiterm_base::text::percent_decode;
use serde_json::json;
use std::time::Duration;

/// The API's own limit for a file.
const MAX_FILE: u64 = 20 << 20;

/// A file as the server gave it, checked against what the API says it has.
pub struct Received {
    pub data: Vec<u8>,
    pub sha: String,
    /// The server's name for it, as it came.
    pub name: Option<String>,
}

/// The API checks and signs, the bytes go straight to the storage with the headers it signed, the API looks at what arrived.
/// Gives the attachment's id.
pub fn upload(client: &Client, data: &[u8], sha: &str, note: &str, name: &str, mime: &str) -> Result<String, String> {
    if sha256_hex(data) != sha {
        return Err("changed".into());
    }
    let ask = json!({ "name": name, "size": data.len(), "mime": mime, "sha256": sha });
    let made = client.call("POST", &format!("v1/notes/{note}/attachments"), Some(&ask)).map_err(|e| e.code)?;
    let id = made["id"].as_str().ok_or("bad_answer")?.to_owned();
    // The same file is in this note already: nothing to send.
    if made["done"] == true {
        return Ok(id);
    }
    let (url, headers) = made["url"].as_str().zip(made["headers"].as_object()).ok_or("bad_answer")?;
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(20)).timeout(Duration::from_secs(300)).try_proxy_from_env(true).build();
    let mut put = agent.put(url);
    for (k, v) in headers.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("content-length")) {
        put = put.set(k, v.as_str().ok_or("bad_answer")?);
    }
    match put.send_bytes(data) {
        Ok(_) => {}
        Err(ureq::Error::Status(status, _)) => return Err(format!("put_{status}")),
        Err(_) => return Err("offline".into()),
    }
    client.call("POST", &format!("v1/attachments/{id}/done"), Some(&json!({}))).map_err(|e| e.code)?;
    Ok(id)
}

pub fn download(client: &Client, attachment: &str) -> Result<Received, String> {
    let path = format!("v1/attachments/{attachment}/file");
    let mut tries = 0;
    let (data, headers) = loop {
        match client.file_data(&path, MAX_FILE) {
            Ok(got) => break got,
            // Another computer of the account has both places.
            Err(e) if e.code == "too_many_downloads" && tries < 40 => {
                tries += 1;
                std::thread::sleep(Duration::from_secs(3));
            }
            Err(e) => return Err(e.code),
        }
    };
    let header = |k: &str| headers.get(k).map(String::as_str);
    let sha = header("x-attachment-sha256").filter(|s| s.len() == 64).ok_or("bad_answer")?.to_owned();
    let size: usize = header("x-attachment-size").and_then(|s| s.parse().ok()).ok_or("bad_answer")?;
    if data.len() != size || sha256_hex(&data) != sha {
        return Err("damaged".into());
    }
    let name = header("x-attachment-name").map(percent_decode);
    Ok(Received { data, sha, name })
}
