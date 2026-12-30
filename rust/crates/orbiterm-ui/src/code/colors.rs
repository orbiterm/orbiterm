//! The colours a line of code names: "#rgb" and "#rrggbb", with or without an alpha, rgb(…) and hsl(…), as Monaco's own finder has them.
//! An editor draws a box in its colour before each.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

static CALL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\b(rgb|hsl)(a?)\(\s*([\d.]+)\s*[\s,]\s*([\d.]+)(%?)\s*[\s,]\s*([\d.]+)(%?)\s*(?:[\s,/]\s*([\d.]+)\s*)?\)").ok());

/// Where each is, and the colour.
pub fn colors(line: &str) -> Vec<(Range<usize>, Hsla)> {
    let mut out: Vec<(Range<usize>, Hsla)> = vec![];
    for (i, _) in line.match_indices('#') {
        let before = line[..i].chars().next_back();
        let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
        let hex = &line[i..i + 1 + line.as_bytes()[i + 1..].iter().take_while(|b| word(b)).count()];
        if matches!(hex.len(), 4 | 5 | 7 | 9)
            && before.is_none_or(|c| matches!(c, '\'' | '"') || c.is_whitespace())
            && let Ok(color) = Rgba::try_from(hex)
        {
            out.push((i..i + hex.len(), color.into()));
        }
    }
    if line.contains("rgb") || line.contains("hsl") {
        for m in CALL.iter().flat_map(|find| find.captures_iter(line)) {
            let part = |n: usize| m.get(n).map_or("", |p| p.as_str());
            let number = |n: usize| part(n).parse::<f32>().ok();
            let alpha = if part(2).is_empty() == part(8).is_empty() { number(8).or(part(2).is_empty().then_some(1.0)) } else { None };
            let (Some(whole), Some(x), Some(y), Some(z), Some(a)) = (m.get(0), number(3), number(4), number(6), alpha.filter(|a| *a <= 1.0)) else { continue };
            let shares = [part(5), part(7)];
            if part(1) == "rgb" && shares == ["", ""] && [x, y, z].iter().all(|v| *v <= 255.0 && v.fract() == 0.0) {
                out.push((whole.range(), Rgba { r: x / 255.0, g: y / 255.0, b: z / 255.0, a }.into()));
            } else if part(1) == "hsl" && shares == ["%", "%"] && x <= 360.0 && y <= 100.0 && z <= 100.0 {
                out.push((whole.range(), hsla(x / 360.0, y / 100.0, z / 100.0, a)));
            }
        }
    }
    out.sort_by_key(|(r, _)| r.start);
    out
}
