//! Cursor's usage limit for the top bar: what the CLI's own `/usage` shows, asked of Cursor's server the way it asks
//! (api2.cursor.sh, DashboardService, with the account's access token). On the Mac the CLI keeps that token in the login
//! Keychain under "cursor-access-token"; it is read the way the CLI reads it, by running /usr/bin/security as a child
//! process (no Keychain call of our own). On Windows it is under %APPDATA%\Cursor (auth.json, or DPAPI-sealed in
//! auth.dpapi). The token lives in memory for one request: never logged, written down, shown or sent anywhere else.
//! Nothing is renewed or written to Cursor's credentials; without a login, or when the server says no (401/403), no limit
//! shows. The endpoint isn't a public API: when it changes, the limit just goes. The token goes to the address it was
//! asked for and nowhere else: a redirect is refused.

use orbiterm_base::paths;
use serde_json::{Value, json};
use std::io::Read;
#[cfg(windows)]
use std::path::PathBuf;
use std::time::Duration;

pub enum Outcome {
    /// The limit as the top bar takes it.
    Value(Value),
    /// No login, or the server refused the token: nothing to show.
    None,
    /// A failure that may pass (network, 429, a server error): what was shown stays, and the next ask waits this many
    /// seconds.
    Retry { after: f64 },
}

const BASE: &str = "https://api2.cursor.sh/aiserver.v1.DashboardService/";

/// A token as one word: nothing with a space in it, nothing blank, nothing huge.
fn clean(t: &str) -> Option<String> {
    let t = t.trim();
    (!t.is_empty() && t.len() < 16_384 && !t.chars().any(char::is_whitespace)).then(|| t.to_owned())
}

#[cfg(target_os = "macos")]
fn token() -> Option<String> {
    use crate::support::run_for_output;
    // A prompt of any kind would wait for ever: a few seconds, then it's no.
    let mut cmd = std::process::Command::new("/usr/bin/security");
    cmd.args(["find-generic-password", "-a", "cursor-user", "-s", "cursor-access-token", "-w"]);
    let (status, data) = run_for_output(cmd, Duration::from_secs(5))?;
    if !status.success() {
        return None;
    }
    clean(std::str::from_utf8(&data).ok()?)
}

/// Older CLIs keep the token in auth.json itself; newer ones write auth.json as `{ storedIn: "os-secret-store" }` and keep
/// it in auth.dpapi next to it, `{ version: 1, dpapi: "<base64 DPAPI blob for this user>" }` holding the tokens.
#[cfg(windows)]
fn token() -> Option<String> {
    use base64::Engine;
    let appdata = std::env::var_os("APPDATA").map_or_else(|| paths::home().join("AppData").join("Roaming"), PathBuf::from);
    let auth = appdata.join("Cursor").join("auth.json");
    let read = |p: &std::path::Path| -> Option<Value> {
        let text = std::fs::read_to_string(p).ok()?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
    };
    let j = read(&auth)?;
    if let Some(t) = j.get("accessToken").and_then(Value::as_str) {
        return clean(t);
    }
    if j.get("storedIn").and_then(Value::as_str) != Some("os-secret-store") {
        return None;
    }
    let w = read(&auth.with_file_name("auth.dpapi"))?;
    let b64 = w.get("dpapi").and_then(Value::as_str).filter(|s| s.len() <= 65_536)?;
    let blob = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let plain = unprotect(&blob)?;
    let inner: Value = serde_json::from_slice(&plain).ok()?;
    clean(inner.get("accessToken").and_then(Value::as_str)?)
}

/// Windows' DPAPI for this user.
#[cfg(windows)]
fn unprotect(blob: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptUnprotectData};
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(blob.len()).ok()?, pbData: blob.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: `input` points at the caller's bytes for the call, and the call fills `out` with memory it allocated.
    let ok = unsafe { CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out) };
    if ok == 0 || out.pbData.is_null() {
        return None;
    }
    // SAFETY: on success `out` holds `cbData` bytes at `pbData`, freed with LocalFree once copied.
    unsafe {
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(bytes)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn token() -> Option<String> {
    None
}

/// The team a team account asks as (the CLI sends it too), from the CLI's own config.
fn team() -> Option<String> {
    let text = std::fs::read_to_string(crate::cursor_hooks::cursor_dir().join("cli-config.json")).ok()?;
    let j: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let id = j.get("authInfo")?.get("activeTeamId")?;
    let s = match id {
        Value::String(s) => s.clone(),
        Value::Null => return None,
        other => other.to_string(),
    };
    // It goes into a header: only what an id is made of.
    let ok = s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    (!s.is_empty() && s != "0" && s.chars().count() <= 64 && ok).then_some(s)
}

struct Answer {
    status: u16,
    json: Option<Value>,
    retry_after: Option<f64>,
}

/// One POST with an empty JSON body. Status 0: no answer. No redirect is followed, no cookie or cache kept.
fn post(method: &str, token: &str, team: Option<&str>) -> Answer {
    let agent = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(15)).build();
    let mut req = agent
        .post(&format!("{BASE}{method}"))
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {token}"));
    if let Some(team) = team {
        req = req.set("x-cursor-team-id", team);
    }
    let resp = match req.send_string("{}") {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return Answer { status: 0, json: None, retry_after: None },
    };
    let status = resp.status();
    let retry_after = resp.header("Retry-After").and_then(|v| v.trim().parse::<f64>().ok());
    let mut body = Vec::new();
    let _ = resp.into_reader().take(1 << 20).read_to_end(&mut body);
    let json = serde_json::from_slice::<Value>(&body).ok().filter(Value::is_object);
    Answer { status, json, retry_after }
}

fn number(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// One look: the plan's included usage in percent (`planUsage.totalPercentUsed`, missing when 0) and when the billing cycle
/// ends, as the top bar's "week" cell says it, with "monthly" for its words.
pub fn read() -> Outcome {
    // Only where Cursor is: its folder or its program (the Keychain isn't asked on a Mac without it).
    if cfg!(target_os = "macos") {
        let home = paths::home();
        if !home.join(".cursor").exists() && !crate::support::is_executable(&home.join(".local").join("bin").join("cursor-agent")) {
            return Outcome::None;
        }
    }
    let Some(mut t) = token() else { return Outcome::None };
    let team = team();
    let outcome = look(&t, team.as_deref());
    t.clear();
    outcome
}

fn look(token: &str, team: Option<&str>) -> Outcome {
    let usage = post("GetCurrentPeriodUsage", token, team);
    if usage.status == 401 || usage.status == 403 {
        return Outcome::None;
    }
    let (200, Some(json)) = (usage.status, usage.json) else { return Outcome::Retry { after: usage.retry_after.unwrap_or(0.0).max(600.0) } };
    // No plan usage at all (a team plan that has none): no limit to show.
    let Some(plan) = json.get("planUsage").filter(|p| p.is_object()) else { return Outcome::None };
    let pct = number(plan.get("totalPercentUsed")).unwrap_or(0.0).clamp(0.0, 100.0);
    let end = number(json.get("billingCycleEnd")).unwrap_or(0.0);
    let info = post("GetPlanInfo", token, team);
    let name: String = if info.status == 200 {
        info.json
            .as_ref()
            .and_then(|j| j.get("planInfo")?.get("planName")?.as_str().map(|n| n.chars().take(40).collect()))
            .unwrap_or_default()
    } else {
        String::new()
    };
    Outcome::Value(json!({
        "week": {"pct": pct, "resetsAt": end}, "windows": ["week"], "labels": {"week": "monthly"}, "monthly": true,
        "at": orbiterm_base::now_ms(), "plan": name, "source": "Cursor", "id": "cursor", "name": "cursor",
    }))
}
