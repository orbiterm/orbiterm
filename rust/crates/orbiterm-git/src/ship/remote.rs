//! Where the repository lives on the web: GitHub, GitLab, Bitbucket or something else.
use super::*;
use orbiterm_base::remote::{Address, address, is_azure};

/// The kind of host a remote is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteKind {
    Github,
    /// GitHub Enterprise: a host gh is signed in on that isn't github.com.
    Ghe,
    Gitlab,
    Bitbucket,
    Azure,
    Gitea,
    Other,
}

impl RemoteKind {
    /// The host's name for people ("GitHub").
    pub fn label(self) -> Option<&'static str> {
        match self {
            RemoteKind::Github | RemoteKind::Ghe => Some("GitHub"),
            RemoteKind::Gitlab => Some("GitLab"),
            RemoteKind::Bitbucket => Some("Bitbucket"),
            RemoteKind::Azure => Some("Azure DevOps"),
            RemoteKind::Gitea => Some("Gitea"),
            RemoteKind::Other => None,
        }
    }
}

/// A remote's address taken apart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GitRemote {
    pub name: String,
    /// Without the password an https address can carry; never sent to a page.
    #[serde(skip)]
    pub url: String,
    pub host: String,
    pub kind: RemoteKind,
    pub owner: String,
    pub repo: String,
}

impl GitRemote {
    /// "GitHub", or the host's own name.
    pub fn label(&self) -> String {
        self.kind.label().map(String::from).unwrap_or_else(|| self.host.clone())
    }
}

/// https, ssh://, git@host:path and a local path all come out as host + owner + repo, with the kind of host.
pub fn parse_remote(name: &str, url: &str) -> GitRemote {
    let Address { host, owner, repo } = address(url);
    let kind = if host.is_empty() {
        RemoteKind::Other
    } else if host == "github.com" {
        RemoteKind::Github
    } else if host.contains("gitlab") {
        RemoteKind::Gitlab
    } else if host == "bitbucket.org" {
        RemoteKind::Bitbucket
    } else if is_azure(&host) {
        RemoteKind::Azure
    } else if host == "codeberg.org" || host.starts_with("gitea.") || host.starts_with("forgejo.") {
        RemoteKind::Gitea
    } else {
        RemoteKind::Other
    };
    GitRemote { name: name.into(), url: without_password(url), host, kind, owner, repo }
}

/// Percent-encoding of everything but A-Z a-z 0-9 - . _ ~
pub fn enc(s: &str) -> String {
    orbiterm_base::text::percent_encode(s, b"-._~")
}

pub(super) fn enc_path(p: &str) -> String {
    p.split('/').map(|x| enc(x).replace("%3A", ":")).collect::<Vec<_>>().join("/")
}

/// The page of the host where the pull request form is, with what can be filled in (https only; None when the host has none).
pub fn browser_url(r: &GitRemote, branch: &str, into: &str, title: &str, body: &str) -> Option<String> {
    if r.host.is_empty() || r.kind == RemoteKind::Other {
        return None;
    }
    let h = if r.host == "ssh.dev.azure.com" { "dev.azure.com" } else { r.host.as_str() };
    let p = if r.owner.is_empty() { r.repo.clone() } else { format!("{}/{}", r.owner, r.repo) };
    match r.kind {
        RemoteKind::Github | RemoteKind::Ghe => {
            // GitHub's own quick_pull parameters; a long body is cut (the URL must stay under what browsers and servers take).
            let make = |b: &str| format!("https://{h}/{}/compare/{}...{}?quick_pull=1&title={}&body={}", enc_path(&p), enc_path(into), enc_path(branch), enc(title), enc(b));
            let mut b: Vec<char> = body.chars().collect();
            let mut url = make(&b.iter().collect::<String>());
            while url.chars().count() > 7000 && b.len() > 20 {
                b.truncate(b.len() * 8 / 10);
                b.push('…');
                url = make(&b.iter().collect::<String>());
            }
            Some(url)
        }
        RemoteKind::Gitlab => {
            let desc: String = body.chars().take(3000).collect();
            Some(format!(
                "https://{h}/{}/-/merge_requests/new?merge_request%5Bsource_branch%5D={}&merge_request%5Btarget_branch%5D={}&merge_request%5Btitle%5D={}&merge_request%5Bdescription%5D={}",
                enc_path(&p),
                enc(branch),
                enc(into),
                enc(title),
                enc(&desc)
            ))
        }
        RemoteKind::Bitbucket => Some(format!("https://{h}/{}/pull-requests/new?source={}&dest={}&t=1", enc_path(&p), enc(branch), enc(into))),
        RemoteKind::Azure => {
            let parts: Vec<&str> = r.owner.split('/').collect();
            if parts.len() != 2 {
                return None;
            }
            Some(format!("https://dev.azure.com/{}/{}/_git/{}/pullrequestcreate?sourceRef={}&targetRef={}", enc(parts[0]), enc(parts[1]), enc(&r.repo), enc(branch), enc(into)))
        }
        RemoteKind::Gitea => Some(format!("https://{h}/{}/compare/{}...{}", enc_path(&p), enc_path(into), enc_path(branch))),
        RemoteKind::Other => None,
    }
}
