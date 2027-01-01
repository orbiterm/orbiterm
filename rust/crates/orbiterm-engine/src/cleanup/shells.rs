//! What a process is: a shell someone types in, an AI, one of Windows' own.
use super::*;

pub(super) static SHELLS: [&str; 7] = ["zsh", "bash", "fish", "sh", "ksh", "tcsh", "csh"];

/// A program's name as it is told: lower case on Windows without its extension.
pub(super) fn program_name(pid: Pid) -> String {
    let n = proc::name(pid).unwrap_or_default();
    if cfg!(windows) {
        let l = n.to_lowercase();
        l.strip_suffix(".exe").map_or(l.clone(), str::to_owned)
    } else {
        n
    }
}

pub(super) fn base_of(p: &str) -> String {
    orbiterm_base::folders::last_part(p).to_owned()
}

/// Claude or another AI tool's own process, by what it runs as.
pub fn is_ai_process(pid: Pid) -> bool {
    is_claude(pid) || other_ai(pid).is_some()
}

pub(super) fn ai_name(pid: Pid) -> String {
    if is_claude(pid) { "Claude".into() } else { other_ai(pid).unwrap_or("AI").to_owned() }
}

// PowerShell's switches that run something (not a shell waiting for the user), and the ones that take a value.
pub(super) const PS_RUN: [&str; 9] = ["-c", "-command", "-encodedcommand", "-ec", "-e", "-file", "-f", "-commandwithargs", "-cwa"];

pub(super) const PS_VALUED: [&str; 19] = [
    "-executionpolicy", "-ep", "-ex", "-workingdirectory", "-wd", "-version", "-v", "-configurationname", "-config", "-windowstyle", "-w",
    "-outputformat", "-o", "-of", "-inputformat", "-if", "-settingsfile", "-custompipename", "-psconsolefile",
];

/// A shell that waits for the user (no `-c`, no script to run): one typed inside the session. A `zsh -c ...` is a
/// command's wrapper and `bash ./dev.sh` runs a script: both are programs' roots.
pub fn is_interactive_shell(pid: Pid) -> bool {
    let name = program_name(pid);
    let args = proc::arguments(pid).unwrap_or_default();
    let rest: Vec<String> = args.iter().skip(1).map(|a| if cfg!(windows) { a.to_lowercase() } else { a.clone() }).collect();
    if cfg!(windows) {
        if !["pwsh", "powershell", "cmd", "bash", "sh", "zsh", "fish", "nu"].contains(&name.as_str()) {
            return false;
        }
        if name == "cmd" {
            return rest.iter().any(|w| w == "/k") || !rest.iter().any(|w| w == "/c" || w == "/r");
        }
        if name == "pwsh" || name == "powershell" {
            if rest.iter().any(|w| w == "-noexit") {
                return true;
            }
            let mut i = 0;
            while i < rest.len() {
                if PS_VALUED.contains(&rest[i].as_str()) {
                    i += 2;
                    continue;
                }
                if !rest[i].starts_with('-') || PS_RUN.contains(&rest[i].as_str()) {
                    return false;
                }
                i += 1;
            }
            return true;
        }
    } else if !SHELLS.contains(&name.as_str()) {
        return false;
    }
    !rest.iter().any(|w| w == "-c" || (w.starts_with('-') && !w.starts_with("--") && w.contains('c'))) && rest.iter().all(|w| w.starts_with('-'))
}

pub(super) fn is_shell_name(name: &str) -> bool {
    if cfg!(windows) {
        let l = name.to_lowercase();
        let l = l.strip_suffix(".exe").unwrap_or(&l);
        ["pwsh", "powershell", "cmd", "bash", "sh", "zsh", "fish", "nu"].contains(&l)
    } else {
        SHELLS.contains(&name)
    }
}

/// Windows' own processes and the session host: never part of what Clean Up ends.
#[cfg(windows)]
pub(super) fn windows_refused(pid: Pid) -> bool {
    static SYSTEM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(system|idle|registry|smss|csrss|wininit|winlogon|services|lsass|lsaiso|svchost|dwm|explorer|sihost|fontdrvhost|ctfmon|taskhostw|runtimebroker|searchhost|searchindexer|startmenuexperiencehost|shellexperiencehost|textinputhost|dllhost|audiodg|spoolsv|msmpeng|securityhealthsystray|smartscreen|orbiterm)$").unwrap()
    });
    let name = proc::name(pid).unwrap_or_default();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    pid <= 4 || SYSTEM.is_match(stem) || stem.to_lowercase().starts_with("atalay-terminal-host")
}

#[cfg(not(windows))]
pub(super) fn windows_refused(_pid: Pid) -> bool {
    false
}

/// The name an app has in Activity Monitor: the outermost `.app` the process runs from (Chrome's helpers are Google
/// Chrome), else its own name.
pub(super) fn app_name(pid: Pid) -> String {
    let Some(path) = proc::path(pid) else { return proc::name(pid).unwrap_or_else(|| t("cleanupNative.name.other")) };
    if let Some(at) = path.find(".app/") {
        return base_of(&path[..at]);
    }
    proc::name(pid).unwrap_or_else(|| base_of(&path))
}
