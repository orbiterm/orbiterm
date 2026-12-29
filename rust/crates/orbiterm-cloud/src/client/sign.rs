//! How a request proves which app sent it.
use super::*;

pub(super) type HmacSha256 = Hmac<Sha256>;

/// The key released builds sign with: its id and its secret, taken out of the masked copies in the program.
pub(super) struct ClientKey {
    pub(super) id: String,
    pub(super) secret: Vec<u8>,
}

pub(super) fn embedded_key() -> Option<ClientKey> {
    // The index is worked out at run time, so the compiler keeps every key in the program (ClientKey.key).
    let argc = std::env::args_os().count();
    let i = if argc > 1_000_000 { argc % EMBEDDED.len().max(1) } else { SLOT };
    let (id, mask, data) = EMBEDDED.get(i)?;
    Some(ClientKey { id: (*id).to_owned(), secret: mask.iter().zip(*data).map(|(a, b)| a ^ b).collect() })
}

/// Signs the calls: `x-at-key`, `x-at-time`, `x-at-nonce` and `x-at-sig`, HMAC-SHA256 of "v2", the time, a new random nonce,
/// the method, the path with query, the body's SHA-256 and the Authorization header's SHA-256. The API takes each nonce
/// once and only with that token, so a call copied off the wire can't be sent again or under another account.
pub struct Signer {
    pub(super) key: Option<ClientKey>,
    /// How far the API's clock is ahead of this computer's, in seconds (f64 bits): a computer set to the wrong time still
    /// signs with a time the API accepts.
    pub(super) skew: AtomicU64,
}

/// The four headers of a signed call.
#[derive(Debug, Clone, PartialEq)]
pub struct Signature {
    pub key: String,
    pub time: String,
    pub nonce: String,
    pub sig: String,
}

impl Signer {
    /// The release's key (made into the program by build.rs), or a development one: `ORBITERM_CLIENT_KEY_FILE` at run time,
    /// only in a build that may redirect (never a release).
    pub fn new() -> Self {
        let mut key = embedded_key();
        if key.is_none() && (cfg!(debug_assertions) || cfg!(feature = "staging")) {
            key = std::env::var_os("ORBITERM_CLIENT_KEY_FILE").and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| {
                let (id, secret) = t.trim().split_once(':')?;
                Some(ClientKey { id: id.to_owned(), secret: decode_hex(secret)? })
            });
        }
        Self { key, skew: AtomicU64::new(0f64.to_bits()) }
    }

    pub(super) fn skew(&self) -> f64 {
        f64::from_bits(self.skew.load(Ordering::Relaxed))
    }

    /// The text that is signed: "v2", the time, the nonce, the method, the path with query, the body's and the
    /// Authorization header's SHA-256, one to a line.
    pub fn text(time: &str, nonce: &str, method: &str, target: &str, body: &[u8], authorization: &str) -> String {
        ["v2", time, nonce, method, target, &sha256_hex(body), &sha256_hex(authorization.as_bytes())].join("\n")
    }

    /// The HMAC-SHA256 of `text`, hex.
    pub fn mac(&self, text: &str) -> Option<String> {
        let key = self.key.as_ref()?;
        let mut m = HmacSha256::new_from_slice(&key.secret).ok()?;
        m.update(text.as_bytes());
        Some(hex(&m.finalize().into_bytes()))
    }

    /// For a call: None when nothing is signed (no key).
    pub fn sign(&self, method: &str, url: &Url, body: &[u8], authorization: &str) -> Option<Signature> {
        let key = self.key.as_ref()?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let time = format!("{}", (now + self.skew()).trunc() as i64);
        let mut n = [0u8; 16];
        getrandom::fill(&mut n).ok()?;
        let nonce = hex(&n);
        let target = match url.query() {
            Some(q) => format!("{}?{q}", url.path()),
            None => url.path().to_owned(),
        };
        let sig = self.mac(&Self::text(&time, &nonce, method, &target, body, authorization))?;
        Some(Signature { key: key.id.clone(), time, nonce, sig })
    }

    /// Keeps up with the API's clock from a reply's Date header.
    pub fn learn(&self, date_header: Option<&str>) {
        let Some(date) = date_header.and_then(|d| chrono::DateTime::parse_from_rfc2822(d).ok()) else { return };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let skew = date.timestamp() as f64 - now;
        self.skew.store(skew.to_bits(), Ordering::Relaxed);
    }
}

impl Default for Signer {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// The shared staging API answers only requests that carry its access key (its src/gate.ts); anything else gets a plain
/// 404. A staging build holds it (build.rs); a release, and a staging build pointed at a local API, has none.
pub struct AccessKey(pub(super) Option<String>);

impl AccessKey {
    pub fn new() -> Self {
        let mut value = (!ACCESS_DATA.is_empty()).then(|| String::from_utf8_lossy(&ACCESS_MASK.iter().zip(ACCESS_DATA).map(|(a, b)| a ^ b).collect::<Vec<u8>>()).into_owned());
        if value.is_none() && (cfg!(debug_assertions) || cfg!(feature = "staging")) {
            value = std::env::var("ATALAY_ACCESS_KEY").ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        }
        Self(value)
    }

    pub fn none() -> Self {
        Self(None)
    }

    pub fn header(&self) -> Option<&str> {
        self.0.as_deref()
    }

    /// A page's or the live line's WebSocket may not carry a header, so the address carries this instead: an HMAC of its
    /// one-use ticket under the key. It proves the key without giving it away, and is no use for any other ticket.
    pub fn proof(&self, ticket: &str) -> Option<String> {
        let key = self.0.as_ref()?;
        let mut m = HmacSha256::new_from_slice(key.as_bytes()).ok()?;
        m.update(ticket.as_bytes());
        Some(hex(&m.finalize().into_bytes()))
    }
}

impl Default for AccessKey {
    fn default() -> Self {
        Self::new()
    }
}
