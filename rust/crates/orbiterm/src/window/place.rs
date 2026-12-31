//! Where the main window was last, on disk.
use super::*;

pub(super) fn place_file() -> PathBuf {
    paths::data().join("window.json")
}

/// The least the main window can be made, and what it is at the very first start, where the screen has room for it.
pub const LEAST: Size<Pixels> = size(px(980.0), px(600.0));
const FIRST: Size<Pixels> = size(px(1480.0), px(900.0));

/// Where the main window was when the app was last used.
pub fn last_place(cx: &App) -> WindowBounds {
    let saved: Value = std::fs::read(place_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).or_else(|| older_place(cx)).unwrap_or_default();
    let kept = desk::placed(&saved["bounds"], cx).map(|b| if b.size == b.size.max(&LEAST) { b } else { desk::whole_near(Bounds::new(b.origin, b.size.max(&LEAST)), b.center(), cx) });
    let bounds = kept.unwrap_or_else(|| {
        let b = Bounds::centered(None, FIRST, cx);
        desk::whole_near(b, b.center(), cx)
    });
    match saved["state"].as_str() {
        Some("full") => WindowBounds::Fullscreen(bounds),
        Some("max") => WindowBounds::Maximized(bounds),
        _ => WindowBounds::Windowed(bounds),
    }
}

/// Where the older app's dashboard was, as `write_place` would have kept it. The Mac's text has the place from below and the
/// screen's own after it; Windows' has names.
pub(super) fn older_place(cx: &App) -> Option<Value> {
    let kept = orbiterm_base::prefs::get(orbiterm_model::import::PLACE)?;
    let [x, y, w, h] = match kept.as_str() {
        Some(text) => {
            let n: Vec<f64> = text.split_whitespace().take(4).filter_map(|n| n.parse().ok()).collect();
            let [x, y, w, h] = n[..] else { return None };
            [x, f64::from(f32::from(cx.primary_display()?.bounds().size.height)) - y - h, w, h]
        }
        None => {
            let n = |k: &str| kept[k].as_f64();
            [n("x")?, n("y")?, n("width")?, n("height")?]
        }
    };
    let b = desk::placed(&json!([x, y, w, h]), cx)?;
    Some(json!({ "bounds": orbiterm_ui::system::numbers(desk::whole_near(b, b.center(), cx)), "state": if kept["maximized"] == true { "max" } else { "" } }))
}

pub(super) fn write_place(place: WindowBounds) {
    let state = match place {
        WindowBounds::Fullscreen(_) => "full",
        WindowBounds::Maximized(_) => "max",
        WindowBounds::Windowed(_) => "",
    };
    let text = json!({ "bounds": orbiterm_ui::system::numbers(place.get_bounds()), "state": state }).to_string();
    if let Err(e) = paths::write_private(&place_file(), text.as_bytes()) {
        tracing::warn!("cannot keep the window's place: {e}");
    }
}
