//! A git remote's address taken apart.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Address {
    /// In small letters; empty for a folder of this computer.
    pub host: String,
    pub owner: String,
    pub repo: String,
}

/// https, ssh://, git@host:path and a local path all come out as host + owner + repo.
pub fn address(url: &str) -> Address {
    let bare = |h: &str| h[h.rfind('@').map_or(0, |at| at + 1)..].to_lowercase();
    let (mut host, path) = if let Some((_, rest)) = url.split_once("://") {
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        (bare(host).split(':').next().unwrap_or_default().to_owned(), path)
    } else if url.starts_with('/') || url.starts_with("\\\\") || is_drive(url) {
        // A folder (a drive letter's colon, C:\..., is no host's).
        (String::new(), "")
    } else {
        // scp-like git@host:path
        url.split_once(':').map_or((String::new(), ""), |(host, path)| (bare(host), path))
    };
    // An SSH alias for several accounts (github.com-work, gitlab.com-me) is still that host.
    if let Some(known) = ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"].into_iter().find(|h| host.strip_prefix(h).is_some_and(|rest| rest.starts_with('-'))) {
        host = known.to_owned();
    }
    let path = path.trim_matches('/');
    let mut parts: Vec<&str> = path.strip_suffix(".git").unwrap_or(path).split('/').filter(|p| !p.is_empty()).collect();
    if is_azure(&host) {
        // https://dev.azure.com/org/project/_git/repo, or git@ssh.dev.azure.com:v3/org/project/repo
        let mut plain = parts.clone();
        if plain.first() == Some(&"v3") {
            plain.remove(0);
        }
        plain.retain(|p| *p != "_git");
        if plain.len() >= 3 {
            plain.truncate(3);
            parts = plain;
        }
    }
    let repo = parts.pop().unwrap_or_default().to_owned();
    Address { host, owner: parts.join("/"), repo }
}

pub fn is_azure(host: &str) -> bool {
    host == "dev.azure.com" || host == "ssh.dev.azure.com" || host.ends_with(".visualstudio.com")
}

fn is_drive(url: &str) -> bool {
    matches!(url.as_bytes(), [d, b':', b'\\' | b'/', ..] if d.is_ascii_alphabetic())
}
