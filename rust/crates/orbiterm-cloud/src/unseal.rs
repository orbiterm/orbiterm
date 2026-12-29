//! The messages sealed end to end before Orbiterm retired that (2026-11-15). The server encrypts messages itself now, but
//! can't open the ones sealed before. A computer that still has the keys Orbiterm 0.21 and 0.22 kept opens what it can and
//! hands the server each message's own key; the server checks it opens the message exactly as sealed. The key file is only
//! read until nothing is left for it to open: then it is deleted. Ports Unseal.swift and the Windows app's unseal.js.

use crate::client::{Client, unb64};
use crate::keyfile;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use hkdf::Hkdf;
use orbiterm_base::{now_ms, paths, prefs};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use x25519_dalek::{PublicKey, StaticSecret};

/// A pass at most this often once one went through.
pub const PASS_EVERY: Duration = Duration::from_secs(1800);

/// The parts of 0.22's key file read here (Data fields are base64 in its JSON).
#[derive(Deserialize, Default)]
#[serde(default)]
struct Vault {
    account: Option<String>,
    #[serde(rename = "devicePriv")]
    device_priv: Option<String>,
    seeds: HashMap<String, String>,
}

struct Memory {
    running: bool,
    passed_at: Option<Instant>,
    skip: HashSet<i64>,
}

fn memory() -> &'static Mutex<Memory> {
    static M: OnceLock<Mutex<Memory>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(Memory { running: false, passed_at: None, skip: HashSet::new() }))
}

/// The live line (re)connected: a pass, only with a key file, and at most every half hour once one went through. Blocking:
/// call it from a worker thread.
pub fn run(client: &Client) {
    let api = client.api_name();
    let file = format!("messages-{api}");
    {
        let mut m = memory().lock();
        if m.running || m.passed_at.is_some_and(|t| t.elapsed() < PASS_EVERY) {
            return;
        }
        m.running = true;
    }
    let own = keyfile::load(&file);
    let kept = Kept { name: &file, api: &api, own: own.is_some() };
    let vault = own.or_else(|| kept.old()).and_then(|d| serde_json::from_slice::<Vault>(&d).ok());
    let ok = vault.is_some_and(|v| pass(client, &v, &kept));
    let mut m = memory().lock();
    if ok {
        m.passed_at = Some(Instant::now());
    }
    m.running = false;
}

/// Where the keys are: this app's own file, or the old app's, which is only read, so what became of it is kept here.
struct Kept<'a> {
    name: &'a str,
    api: &'a str,
    own: bool,
}

impl Kept<'_> {
    fn mark(&self) -> String {
        format!("oldMessagesOpened.{}", self.name)
    }

    fn old(&self) -> Option<Vec<u8>> {
        let dir = paths::legacy_data().filter(|_| prefs::get(&self.mark()).is_none())?;
        #[cfg(windows)]
        return orbiterm_base::dpapi::safe_storage_open(&dir, &std::fs::read(dir.join(format!("e2ee-vault-{}", self.api))).ok()?);
        #[cfg(not(windows))]
        std::fs::read(dir.join("Keys").join(format!("messages-{}", self.api))).ok()
    }

    /// Nothing is left that these keys open.
    fn finish(&self) {
        if !self.own {
            prefs::set(&self.mark(), now_ms());
        } else if keyfile::remove(self.name) {
            tracing::info!("no sealed message is left, so the old message keys were deleted");
        }
    }
}

fn call(c: &Client, method: &str, path: &str, body: Option<&Value>) -> Option<Value> {
    c.call(method, path, body).ok()
}

fn b64(v: &Value, k: &str) -> Option<Vec<u8>> {
    v.get(k).and_then(Value::as_str).and_then(unb64)
}

fn pass(c: &Client, vault: &Vault, kept: &Kept) -> bool {
    let mut seeds: HashMap<String, Vec<u8>> = vault.seeds.iter().filter_map(|(k, v)| Some((k.clone(), unb64(v)?))).collect();
    let me = call(c, "GET", "v1/e2ee/me", None);
    if let Some(me) = &me {
        unlock(me, vault.device_priv.as_deref().and_then(unb64), &mut seeds);
    }
    let mut clean = me.as_ref().is_some_and(|m| ours(vault, m));
    if seeds.is_empty() {
        done(c, clean, kept);
        return true;
    }
    let mut after = 0i64;
    for _ in 0..500 {
        let Some(page) = call(c, "GET", &format!("v1/messages/sealed?after={after}"), None) else { return false };
        let was = after;
        let mut xs: HashMap<String, Vec<u8>> = HashMap::new();
        for k in page.get("keys").and_then(Value::as_array).into_iter().flatten() {
            let (Some(kid), Some(x), Some(ed)) = (k.get("kid").and_then(Value::as_str), b64(k, "x"), b64(k, "ed")) else { continue };
            if kid_of(&x, &ed) == kid {
                xs.insert(kid.to_owned(), x);
            }
        }
        let mut keys: Vec<Value> = Vec::new();
        for m in page.get("messages").and_then(Value::as_array).into_iter().flatten() {
            let Some(id) = m.get("id").and_then(Value::as_i64) else {
                clean = false;
                continue;
            };
            after = after.max(id);
            if memory().lock().skip.contains(&id) {
                clean = false;
                continue;
            }
            match message_key(m, &seeds, &xs) {
                Some(key) => keys.push(json!({ "id": id, "key": base64::engine::general_purpose::STANDARD.encode(key) })),
                None => {
                    memory().lock().skip.insert(id);
                    clean = false;
                }
            }
        }
        for chunk in keys.chunks(100) {
            let Some(r) = call(c, "POST", "v1/messages/unseal", Some(&json!({ "keys": chunk }))) else { return false };
            for id in r.get("failed").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_i64) {
                memory().lock().skip.insert(id);
                clean = false;
            }
        }
        if page.get("more").and_then(Value::as_bool) != Some(true) {
            done(c, clean, kept);
            return true;
        }
        if after == was {
            return false;
        }
    }
    false
}

/// After a pass that opened every sealed message it met: once the server has none left, the key file is deleted.
fn done(c: &Client, clean: bool, kept: &Kept) {
    if !clean {
        return;
    }
    let Some(left) = call(c, "GET", "v1/messages/sealed?after=0", None) else { return };
    let empty = left.get("messages").and_then(Value::as_array).is_some_and(Vec::is_empty);
    if empty && left.get("more").and_then(Value::as_bool) != Some(true) {
        kept.finish();
    }
}

/// Whether all the key file holds is this account's.
fn ours(vault: &Vault, me: &Value) -> bool {
    let keys = me.get("keys").and_then(Value::as_array).cloned().unwrap_or_default();
    let kids: HashSet<&str> = keys.iter().filter_map(|k| k.get("kid").and_then(Value::as_str)).collect();
    let mut accounts: HashSet<&str> = keys.iter().filter_map(|k| k.get("account").and_then(Value::as_str)).collect();
    if let Some(a) = me.get("account").and_then(Value::as_str) {
        accounts.insert(a);
    }
    if !vault.account.as_deref().is_some_and(|a| accounts.contains(a)) {
        return false;
    }
    vault.seeds.iter().all(|(k, v)| kids.contains(k.as_str()) && unb64(v).and_then(|s| kid_of_seed(&s)).as_deref() == Some(k.as_str()))
}

fn derive(seed: &[u8], info: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    let _ = Hkdf::<Sha256>::new(Some(&[]), seed).expand(info.as_bytes(), &mut out);
    out
}

fn kid_of(x: &[u8], ed: &[u8]) -> String {
    let h = Sha256::digest([x, ed].concat());
    h.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn kid_of_seed(seed: &[u8]) -> Option<String> {
    if seed.len() != 32 {
        return None;
    }
    let x = PublicKey::from(&StaticSecret::from(derive(seed, "orbiterm e2ee account x25519")));
    let ed = ed25519_dalek::SigningKey::from_bytes(&derive(seed, "orbiterm e2ee account ed25519")).verifying_key();
    Some(kid_of(x.as_bytes(), ed.as_bytes()))
}

fn gcm_open(key: &[u8], combined: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    if combined.len() < 12 + 16 {
        return None;
    }
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    cipher.decrypt(Nonce::from_slice(&combined[..12]), Payload { msg: &combined[12..], aad }).ok()
}

/// A message's own key, as 0.22 sealed it: the conversation's key from this account's key and the friend's public key, then
/// the message's salt. Only a key that opens the message here.
fn message_key(m: &Value, seeds: &HashMap<String, Vec<u8>>, xs: &HashMap<String, Vec<u8>>) -> Option<Vec<u8>> {
    let ct = b64(m, "ct")?;
    let (sk, rk, uuid) = (m.get("sk")?.as_str()?, m.get("rk")?.as_str()?, m.get("uuid")?.as_str()?);
    if ct.len() <= 16 + 12 + 16 {
        return None;
    }
    let mine = m.get("mine").and_then(Value::as_bool).unwrap_or(false);
    let seed = seeds.get(if mine { sk } else { rk })?;
    let their: [u8; 32] = xs.get(if mine { rk } else { sk })?.as_slice().try_into().ok()?;
    let secret = StaticSecret::from(derive(seed, "orbiterm e2ee account x25519"));
    let shared = secret.diffie_hellman(&PublicKey::from(their));
    let mut conversation = [0u8; 32];
    Hkdf::<Sha256>::new(Some(&[]), shared.as_bytes()).expand(b"orbiterm e2ee dm", &mut conversation).ok()?;
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(&ct[..16]), &conversation).expand(b"orbiterm e2ee msg", &mut key).ok()?;
    let aad = format!("orbiterm e2ee msg v1\n{uuid}\n{sk}\n{rk}");
    gcm_open(&key, &ct[16..], aad.as_bytes())?;
    Some(key.to_vec())
}

/// Opens what was sealed to an X25519 key: a one-time public key, then AES-GCM.
fn open_sealed(s: &[u8], priv_key: &StaticSecret, context: &str) -> Option<Vec<u8>> {
    if s.len() <= 32 + 12 + 16 {
        return None;
    }
    let once: [u8; 32] = s[..32].try_into().ok()?;
    let shared = priv_key.diffie_hellman(&PublicKey::from(once));
    let salt = [&s[..32], PublicKey::from(priv_key).as_bytes().as_slice()].concat();
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes()).expand(format!("orbiterm e2ee seal\n{context}").as_bytes(), &mut key).ok()?;
    gcm_open(&key, &s[32..], context.as_bytes())
}

/// The account keys this computer can still get at that its file doesn't have (device boxes, older generations in a newer
/// one's chain, a merged account's imports). In memory only.
fn unlock(me: &Value, device_priv: Option<Vec<u8>>, seeds: &mut HashMap<String, Vec<u8>>) {
    struct Key {
        kid: String,
        account: String,
        generation: i64,
        chain: Option<Vec<u8>>,
    }
    let keys: Vec<Key> = me
        .get("keys")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|k| {
            Some(Key { kid: k.get("kid")?.as_str()?.to_owned(), account: k.get("account")?.as_str()?.to_owned(), generation: k.get("gen")?.as_i64()?, chain: b64(k, "chain") })
        })
        .collect();
    let device = me.get("device").and_then(Value::as_str).unwrap_or("");
    let take = |seeds: &mut HashMap<String, Vec<u8>>, kid: &str, seed: Option<Vec<u8>>| -> bool {
        match seed {
            Some(s) if !seeds.contains_key(kid) && kid_of_seed(&s).as_deref() == Some(kid) => {
                seeds.insert(kid.to_owned(), s);
                true
            }
            _ => false,
        }
    };
    if let Some(raw) = device_priv.and_then(|r| <[u8; 32]>::try_from(r).ok()) {
        let dpriv = StaticSecret::from(raw);
        for b in me.get("boxes").and_then(Value::as_array).into_iter().flatten() {
            let (Some(kid), Some(boxed)) = (b.get("kid").and_then(Value::as_str), b64(b, "box")) else { continue };
            let Some(k) = keys.iter().find(|k| k.kid == kid) else { continue };
            let opened = open_sealed(&boxed, &dpriv, &format!("box\n{}\n{kid}\n{device}", k.account));
            take(seeds, kid, opened);
        }
    }
    let imports = me.get("imports").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut more = true;
    while more {
        more = false;
        for k in &keys {
            let (Some(chain), Some(newer)) = (k.chain.as_deref(), seeds.get(&k.kid).cloned()) else { continue };
            let Some(older) = keys.iter().find(|o| o.account == k.account && o.generation == k.generation - 1) else { continue };
            if seeds.contains_key(&older.kid) {
                continue;
            }
            let seed = gcm_open(&derive(&newer, "orbiterm e2ee account chain"), chain, format!("chain\n{}\n{}", k.account, k.kid).as_bytes());
            if take(seeds, &older.kid, seed) {
                more = true;
            }
        }
        for i in &imports {
            let (Some(kid), Some(to)) = (i.get("kid").and_then(Value::as_str), i.get("to").and_then(Value::as_str)) else { continue };
            let (Some(holder), Some(boxed)) = (seeds.get(to).cloned(), b64(i, "box")) else { continue };
            if seeds.contains_key(kid) {
                continue;
            }
            let hx = StaticSecret::from(derive(&holder, "orbiterm e2ee account x25519"));
            let opened = open_sealed(&boxed, &hx, &format!("import\n{kid}\n{to}"));
            if take(seeds, kid, opened) {
                more = true;
            }
        }
    }
}
