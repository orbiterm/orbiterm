//! The sites (what a link may be) and the way an address is read.
use super::*;

pub struct Site {
    pub id: &'static str,
    pub label: &'static str,
    pub glyph: &'static str,
    pub(super) hosts: &'static [&'static str],
    /// What to tell when an address isn't one of the site's: how one looks.
    pub fix: &'static str,
}

/// In the order cards show them, GitHub first for developers.
pub const SITES: [Site; 6] = [
    Site { id: "github", label: "GitHub", glyph: GITHUB_SVG, hosts: &["github.com"], fix: "github.com/your-name" },
    Site { id: "linkedin", label: "LinkedIn", glyph: LINKEDIN_SVG, hosts: &["linkedin.com"], fix: "linkedin.com/in/your-name" },
    Site { id: "x", label: "X", glyph: X_SVG, hosts: &["x.com", "twitter.com"], fix: "x.com/your-name" },
    Site { id: "instagram", label: "Instagram", glyph: INSTAGRAM_SVG, hosts: &["instagram.com"], fix: "instagram.com/your-name" },
    Site { id: "youtube", label: "YouTube", glyph: YOUTUBE_SVG, hosts: &["youtube.com"], fix: "youtube.com/@your-channel" },
    Site { id: "website", label: "Website", glyph: WEBSITE_SVG, hosts: &[], fix: "https://your-site.com" },
];

pub const MAX_URL: usize = 200;

pub fn site(id: &str) -> Option<&'static Site> {
    SITES.iter().find(|s| s.id == id)
}

pub(super) struct Patterns {
    pub(super) handle: [Regex; 5],
    pub(super) path: [Regex; 5],
}

pub(super) static PATTERNS: LazyLock<Patterns> = LazyLock::new(|| {
    let r = |s: &str| Regex::new(s).expect("pattern");
    Patterns {
        handle: [r(r"^[A-Za-z0-9][A-Za-z0-9-]{0,38}$"), r(r"^[A-Za-z0-9_-]{3,100}$"), r(r"^[A-Za-z0-9_]{1,15}$"), r(r"^[A-Za-z0-9._]{1,30}$"), r(r"^@?[A-Za-z0-9._-]{3,30}$")],
        path: [
            r(r"^/([A-Za-z0-9][A-Za-z0-9-]{0,38})/?$"),
            r(r"^/in/([A-Za-z0-9_-]{3,100})/?$"),
            r(r"^/([A-Za-z0-9_]{1,15})/?$"),
            r(r"^/([A-Za-z0-9._]{1,30})/?$"),
            r(r"^/(@[A-Za-z0-9._-]{3,30})/?$"),
        ],
    }
});

pub(super) fn index(id: &str) -> Option<usize> {
    SITES.iter().position(|s| s.id == id).filter(|i| *i < 5)
}

pub(super) fn page(id: &str, name: &str) -> String {
    match id {
        "linkedin" => format!("/in/{name}"),
        "youtube" => format!("/@{}", name.trim_start_matches('@')),
        _ => format!("/{name}"),
    }
}

/// The site's own host as a page of it shows it (www. and m. too, LinkedIn's country ones as tr.), x.com for twitter.com.
pub(super) fn canon_host(s: &Site, host: &str) -> Option<&'static str> {
    let host = host.to_lowercase();
    let mut bare = host.as_str();
    for p in ["www.", "m.", "mobile."] {
        if let Some(rest) = bare.strip_prefix(p) {
            bare = rest;
            break;
        }
    }
    if s.id == "linkedin" && bare.len() > 3 && bare.as_bytes()[2] == b'.' && bare[..2].bytes().all(|b| b.is_ascii_lowercase()) {
        bare = &bare[3..];
    }
    s.hosts.contains(&bare).then(|| s.hosts[0])
}

pub(super) fn parse(v: &str, any_scheme: bool) -> Option<url::Url> {
    let has_scheme = if any_scheme {
        v.find(':').is_some_and(|i| i > 0 && v[..i].chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && v[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)))
    } else {
        v.to_lowercase().starts_with("http://") || v.to_lowercase().starts_with("https://")
    };
    url::Url::parse(&if has_scheme { v.to_owned() } else { format!("https://{v}") }).ok()
}

/// What was typed (a name, @name, an address with or without https://) as the page's full https address: Some("") for nothing,
/// None for something that isn't a page of that site.
pub fn normalize(id: &str, raw: &str) -> Option<String> {
    let s = site(id)?;
    let v = raw.trim();
    if v.is_empty() {
        return Some(String::new());
    }
    if v.len() > MAX_URL {
        return None;
    }
    if id == "website" {
        let u = parse(v, true)?;
        let host = u.host_str()?;
        let tld_ok = host.rsplit_once('.').is_some_and(|(_, t)| t.len() >= 2 && t.chars().all(|c| c.is_ascii_alphabetic()));
        if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() || !tld_ok {
            return None;
        }
        return (u.as_str().len() <= MAX_URL).then(|| u.to_string());
    }
    let i = index(id)?;
    let name = if id == "youtube" { v } else { v.strip_prefix('@').filter(|r| !r.is_empty()).unwrap_or(v) };
    if PATTERNS.handle[i].is_match(name) && !name.contains('/') {
        return Some(format!("https://{}{}", s.hosts[0], page(id, name)));
    }
    let u = parse(v, false)?;
    if !u.username().is_empty() || u.password().is_some() || u.port().is_some_and(|p| p != 443) {
        return None;
    }
    let host = canon_host(s, u.host_str()?)?;
    let caps = PATTERNS.path[i].captures(u.path())?;
    Some(format!("https://{host}{}", page(id, &caps[1])))
}

/// A site and its link, or what's wrong with an address typed into "Add a link".
pub enum Detect {
    /// A bare name: the sites it could be a page of (none: it isn't one).
    Names(Vec<&'static str>),
    Error { id: Option<&'static str>, text: String },
    Ok { id: &'static str, url: String },
}

pub fn detect(raw: &str) -> Option<Detect> {
    let v = raw.trim();
    if v.is_empty() {
        return None;
    }
    if v.len() > MAX_URL {
        return Some(Detect::Error { id: None, text: tp("profile.detect.tooLong", &[("max", &MAX_URL.to_string())]) });
    }
    if !v.contains(['.', '/', ':']) {
        return Some(Detect::Names(SITES.iter().filter(|s| s.id != "website" && normalize(s.id, v).is_some_and(|u| !u.is_empty())).map(|s| s.id).collect()));
    }
    let Some(u) = parse(v, true) else {
        return Some(Detect::Error { id: None, text: tp("profile.detect.notAddress", &[("fix", SITES[5].fix)]) });
    };
    let host = u.host_str().unwrap_or_default().to_owned();
    let s = SITES.iter().find(|x| !x.hosts.is_empty() && canon_host(x, &host).is_some()).unwrap_or(&SITES[5]);
    if let Some(url) = normalize(s.id, v).filter(|u| !u.is_empty()) {
        return Some(Detect::Ok { id: s.id, url });
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Some(Detect::Error { id: Some(s.id), text: t("profile.detect.credentials") });
    }
    if s.id == "website" && u.scheme() == "http" {
        let rest = if u.path() == "/" { String::new() } else { u.path().to_owned() };
        return Some(Detect::Error { id: Some(s.id), text: tp("profile.detect.httpsOnly", &[("fix", &format!("https://{}{}", u.host_str().unwrap_or_default(), rest))]) });
    }
    Some(Detect::Error { id: Some(s.id), text: tp("profile.detect.wrongSite", &[("what", &s.what()), ("fix", s.fix)]) })
}

/// Someone's link as a card shows it: made again by `normalize`, so a card only links to an address of these sites.
pub fn safe(id: &str, url: &str) -> Option<String> {
    normalize(id, url).filter(|u| !u.is_empty())
}

pub fn short_text(id: &str, url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else { return url.to_owned() };
    if id == "website" {
        return u.host_str().unwrap_or_default().trim_start_matches("www.").to_owned();
    }
    let p = u.path().trim_start_matches('/');
    let p = p.strip_prefix("in/").unwrap_or(p).trim_end_matches('/');
    p.to_owned()
}

impl Site {
    /// "a GitHub profile".
    pub fn what(&self) -> String {
        t(&format!("profile.site.{}.what", self.id))
    }
}
