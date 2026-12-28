//! Whether a process that looks like an AI tool runs that tool's own program, before its time goes to the tool's badge. The
//! native Claude Code, Codex and Antigravity are signed by their makers, so another program renamed after one of them doesn't
//! pass for it. A tool run as a script (an npm install) can't be told apart this way and passes; Gemini CLI's own builds
//! aren't signed, so it isn't checked. A program is read once per file, in the background; until that is done the tool counts.

use orbiterm_base::proc;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::SystemTime;

/// A program's file as it was when its signature was read: another build in its place is read again.
type File = (String, u64, Option<SystemTime>);

/// None while it is being read.
static KNOWN: LazyLock<Mutex<HashMap<(File, &'static str), Option<bool>>>> = LazyLock::new(Mutex::default);

pub fn genuine(tool: &str, pid: Option<proc::Pid>) -> bool {
    let tool = tool.to_lowercase();
    let path = pid.and_then(proc::path);
    // Cursor's CLI runs a Node of its own in cursor-agent/versions/…: the folder is what tells it.
    if tool == "cursor" {
        return path.is_some_and(|p| p.replace('\\', "/").contains("/cursor-agent"));
    }
    let Some(maker) = sys::maker(&tool) else { return true };
    let Some(path) = path else { return sys::UNREAD };
    let name = std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if matches!(name.as_str(), "node" | "bun" | "deno") || name.starts_with("python") {
        return true;
    }
    let meta = std::fs::metadata(&path).ok();
    let file = (path, meta.as_ref().map_or(0, |m| m.len()), meta.and_then(|m| m.modified().ok()));
    let mut known = KNOWN.lock();
    if let Some(answer) = known.get(&(file.clone(), maker)) {
        return answer.unwrap_or(true);
    }
    known.insert((file.clone(), maker), None);
    drop(known);
    std::thread::spawn(move || {
        let ok = sys::signed(&file.0, maker);
        KNOWN.lock().insert((file, maker), Some(ok));
    });
    true
}

#[cfg(target_os = "macos")]
mod sys {
    use core_foundation::base::{CFTypeRef, OSStatus, TCFType};
    use core_foundation::string::{CFString, CFStringRef};
    use core_foundation::url::{CFURL, CFURLRef};

    pub const UNREAD: bool = false;

    /// The maker's team, as Apple numbers it.
    pub fn maker(tool: &str) -> Option<&'static str> {
        match tool {
            "claude" => Some("Q6L2SF6YDW"),
            "codex" => Some("2DC432GLL2"),
            "antigravity" => Some("EQHXZ8M8AV"),
            _ => None,
        }
    }

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecStaticCodeCreateWithPath(path: CFURLRef, flags: u32, code: *mut CFTypeRef) -> OSStatus;
        fn SecRequirementCreateWithString(text: CFStringRef, flags: u32, requirement: *mut CFTypeRef) -> OSStatus;
        fn SecStaticCodeCheckValidity(code: CFTypeRef, flags: u32, requirement: CFTypeRef) -> OSStatus;
    }
    const CHECK_ALL_ARCHITECTURES: u32 = 1;

    /// A whole, valid signature from an Apple-issued Developer ID certificate of `team`.
    pub fn signed(path: &str, team: &str) -> bool {
        let Some(url) = CFURL::from_path(path, false) else { return false };
        let text = CFString::new(&format!("anchor apple generic and certificate leaf[subject.OU] = \"{team}\""));
        let (mut code, mut requirement): (CFTypeRef, CFTypeRef) = (std::ptr::null(), std::ptr::null());
        // SAFETY: both calls give an object of ours to release, or an error and nothing.
        unsafe {
            let ok = SecStaticCodeCreateWithPath(url.as_concrete_TypeRef(), 0, &mut code) == 0
                && SecRequirementCreateWithString(text.as_concrete_TypeRef(), 0, &mut requirement) == 0
                && SecStaticCodeCheckValidity(code, CHECK_ALL_ARCHITECTURES, requirement) == 0;
            for made in [code, requirement] {
                if !made.is_null() {
                    core_foundation::base::CFRelease(made);
                }
            }
            ok
        }
    }
}

#[cfg(windows)]
mod sys {
    use std::os::windows::process::CommandExt;

    /// What can't be read counts: a PC whose PowerShell may not run the lookup lost every tool's time otherwise.
    pub const UNREAD: bool = true;
    const NO_WINDOW: u32 = 0x0800_0000;

    /// The organisation in the maker's certificate.
    pub fn maker(tool: &str) -> Option<&'static str> {
        match tool {
            "claude" => Some("Anthropic, PBC"),
            "codex" => Some("OpenAI OpCo, LLC"),
            "antigravity" => Some("Google LLC"),
            _ => None,
        }
    }

    pub fn signed(path: &str, maker: &str) -> bool {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let shell = format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe");
        // The path goes in the environment: it can hold any character. Without PSModulePath, which one left by PowerShell 7
        // points at modules this one can't load.
        let script = "$s = Get-AuthenticodeSignature -LiteralPath $env:ATL_VENDOR_FILE; \"$($s.Status)|$($s.SignerCertificate.Subject)\"";
        let out = std::process::Command::new(shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env_remove("PSModulePath")
            .env("ATL_VENDOR_FILE", path)
            .creation_flags(NO_WINDOW)
            .output();
        let Ok(out) = out else { return UNREAD };
        let text = String::from_utf8_lossy(&out.stdout);
        let Some((status, subject)) = text.trim().split_once('|') else { return UNREAD };
        status == "Valid" && (subject.contains(&format!("O=\"{maker}\"")) || subject.split(", ").any(|part| part.strip_prefix("O=") == Some(maker)))
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod sys {
    pub const UNREAD: bool = true;
    pub fn maker(_: &str) -> Option<&'static str> {
        None
    }
    pub fn signed(_: &str, _: &str) -> bool {
        true
    }
}
