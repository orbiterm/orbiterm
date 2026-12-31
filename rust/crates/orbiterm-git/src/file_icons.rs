//! File icons of the Material Icon Theme (MIT, see `data/file-icons.json`), matched as VS Code does: the file's name,
//! then its longest extension, else the plain file.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Deserialize)]
struct Icons {
    svg: HashMap<String, String>,
    names: HashMap<String, String>,
    ext: HashMap<String, String>,
}

fn icons() -> &'static Icons {
    static I: OnceLock<Icons> = OnceLock::new();
    I.get_or_init(|| {
        serde_json::from_str(include_str!("../data/file-icons.json")).unwrap_or_else(|e| {
            tracing::error!("file icons: {e}");
            Icons { svg: HashMap::new(), names: HashMap::new(), ext: HashMap::new() }
        })
    })
}

/// The icon's name for a file path ("typescript", "json", "file" when nothing matches).
pub fn icon_for(path: &str) -> &'static str {
    let g = icons();
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    let mut icon = g.names.get(&name);
    let parts: Vec<&str> = name.split('.').collect();
    let mut i = 1;
    while icon.is_none() && i < parts.len() {
        icon = g.ext.get(&parts[i..].join("."));
        i += 1;
    }
    match icon {
        Some(n) if g.svg.contains_key(n) => n.as_str(),
        _ => "file",
    }
}

/// The SVG source of an icon by name.
pub fn svg(name: &str) -> Option<&'static str> {
    icons().svg.get(name).map(|s| s.as_str())
}
