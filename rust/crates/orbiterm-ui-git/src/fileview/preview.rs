//! The Markdown preview: its text view, links, pictures and code colours.
use super::*;
use gpui_base::text::Typed;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::scope::cpx;

pub(super) type CodeColors = Arc<dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync>;

/// The pictures read from the text's own `data:` addresses, so that a page that draws again doesn't read them again.
pub(super) type Pictures = Arc<Mutex<Vec<(SharedUri, Arc<Image>)>>>;

pub(super) struct Preview {
    pub(super) state: Entity<TextViewState>,
    pub(super) text: Arc<str>,
    /// One for as long as the theme stays: the blocks' colours are kept by it.
    pub(super) code: (Hsla, CodeColors),
    pub(super) pictures: Pictures,
}

/// Where a picture of the preview is: beside the file (as the original, only a picture, and not too big), or on the web.
pub(super) fn picture(uri: &SharedUri, dir: &Path, pictures: &Pictures) -> ImageSource {
    let s: &str = uri.as_ref();
    if s.starts_with("http://") || s.starts_with("https://") {
        return uri.clone().into();
    }
    // A picture written into the text itself: `data:image/png;base64,…`.
    if let Some(rest) = s.strip_prefix("data:") {
        let Ok(mut pictures) = pictures.lock() else { return Path::new("").into() };
        let found = pictures.iter().find(|(u, _)| std::ptr::eq::<str>(u.as_ref(), s) || u == uri).map(|(_, i)| i.clone());
        let image = found.or_else(|| data_picture(rest).inspect(|image| pictures.push((uri.clone(), image.clone()))));
        return image.map_or_else(|| Path::new("").into(), ImageSource::Image);
    }
    let name = percent_decode(s.strip_prefix("file://").unwrap_or(s).split(['?', '#']).next().unwrap_or_default());
    let path = dir.join(&name);
    if files::is_picture(&name) && files::is_picture(&path.to_string_lossy()) { path.into() } else { Path::new("").into() }
}

/// The picture a `data:` address holds (after "data:"): its type, then `;base64,` and the bytes, or the bytes in percent signs.
pub(super) fn data_picture(rest: &str) -> Option<Arc<Image>> {
    let (head, body) = rest.split_once(',')?;
    // Not more than 24 MB.
    if body.len() > 24_000_000 {
        return None;
    }
    let mut parts = head.split(';');
    let mime = parts.next().unwrap_or_default().to_ascii_lowercase();
    let format = match mime.as_str() {
        "image/png" => ImageFormat::Png,
        "image/jpeg" | "image/jpg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::Webp,
        "image/gif" => ImageFormat::Gif,
        "image/svg+xml" => ImageFormat::Svg,
        "image/bmp" => ImageFormat::Bmp,
        "image/tiff" => ImageFormat::Tiff,
        "image/x-icon" | "image/vnd.microsoft.icon" => ImageFormat::Ico,
        _ => return None,
    };
    let bytes = if parts.any(|p| p.eq_ignore_ascii_case("base64")) { base64(body)? } else { percent_decode(body).into_bytes() };
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

/// Base64 (the plain alphabet or the URL one; blanks and the `=` at the end are left out).
pub(super) fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in text.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

pub(super) fn code_colors() -> (Hsla, CodeColors) {
    (look::code_fg(), Arc::new(|block| code_runs(&block.code(), block.lang().as_deref())))
}

/// A code block's colours, in the language its fence names.
pub(super) fn code_runs(code: &str, lang: Option<&str>) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(lang) = lang.and_then(highlight::by_name) else { return vec![] };
    highlight::lex(code, lang)
        .into_iter()
        .zip(code.split('\n').scan(0, |at, l| {
            let from = *at;
            *at += l.len() + 1;
            Some(from)
        }))
        .flat_map(|(runs, from)| runs.into_iter().map(move |(r, k)| (from + r.start..from + r.end, highlight::style(k))))
        .collect()
}

/// The original's `.fe-md`: `below` is the empty space the page ends in.
pub(super) fn markdown_style(below: Pixels) -> TextViewStyle {
    let (hi, size) = (c("txt"), text_size());
    let height = size * 1.6;
    let page = PageStyle {
        width: cpx(880.0 + 2.0 * 26.0),
        padding: Edges { top: cpx(18.0), right: cpx(26.0), bottom: below, left: cpx(26.0) },
        line_height: if cfg!(target_os = "macos") { cpx(height).floor() } else { cpx(height) },
        strong: hi,
        stripe: ca("accent", 0.04),
        key: StyleRefinement::default().font_family(look::code_font()).text_size(u(size * 0.85)).px(u(5.0)).py(u(1.0)).border_1().border_color(hand::rim(0.32)).rounded(u(4.0)),
        typed: None,
    };
    let code = size * 0.9;
    let style = TextViewStyle::default()
        .with_foreground(look::code_fg())
        .with_muted_foreground(c("dim"))
        .with_link(c("accent"))
        .with_selection(ca("selection", 0.45))
        .with_code_background(ca("bg", 0.45))
        .with_border(hair())
        .with_table_cell(StyleRefinement::default().px(u(12.0)).py(u(5.0)));
    if hand::own() {
        return typed_style(page, style, size);
    }
    style
        .with_page(page)
        .with_heading(move |level| {
            let size = size * [2.0, 1.5, 1.25, 1.0, 0.875, 0.85][(level as usize).clamp(1, 6) - 1];
            let s = StyleRefinement::default().text_size(u(size));
            match level {
                1 | 2 => s.pb(u(size * 0.3)).border_b_1().border_color(hair()),
                6 => s.text_color(c("dim")),
                _ => s,
            }
        })
        .with_code_block(StyleRefinement::default().px(u(14.0)).py(u(12.0)).rounded(u(6.0)).font_family(look::code_font()).text_size(px(look::code_size())))
        .with_inline_code(HighlightStyle { background_color: Some(ca("accent", 0.1)), ..Default::default() })
        .with_inline_code_style(StyleRefinement::default().font_family(look::code_font()).text_size(u(code)).px(u(code * 0.35)).py(u(code * 0.15)).rounded(u(4.0)))
        .with_blockquote_style(StyleRefinement::default().border_l(u(3.0)).border_color(hand::rim(0.32)).px(u(14.0)))
        .with_table_head(StyleRefinement::default().font_weight(FontWeight::SEMIBOLD).text_color(hi))
}

fn text_size() -> f32 {
    hand::either(14.0, 13.0)
}

/// Markdown as a terminal shows it: titles no larger than the text, the signs typed. `size`: the text's.
fn typed_style(page: PageStyle, style: TextViewStyle, size: f32) -> TextViewStyle {
    let page = PageStyle {
        stripe: transparent_black(),
        key: StyleRefinement::default().text_size(u(size)).px(u(7.0)).py(u(1.0)).text_color(c("amber")).border_color(transparent_black()).as_key(),
        typed: Some(Typed {
            titles: hand::characters().then(|| c("dim")),
            items: c("orange"),
            open: c("dim"),
            done: c("accent"),
            dashes: hand::characters().then(|| (cpx(5.0), cpx(8.0))),
        }),
        ..page
    };
    style
        .with_page(page)
        .with_link(c("sky"))
        .with_heading(move |level| {
            let color = match (hand::blocks(), level) {
                (true, 2) => "magenta",
                (true, _) => "hi",
                (_, 1) => "accent",
                _ => "amber",
            };
            let title = StyleRefinement::default().font_weight(FontWeight::BOLD).text_color(c(color));
            if level == 1 { title.text_size(u(size * 1.15)).pb(u(size * 0.5)) } else { title.text_size(u(size)) }
        })
        .with_code_block(StyleRefinement::default().px(u(14.0)).py(u(10.0)).font_family(look::code_font()).text_size(px(look::code_size())).border_color(orbiterm_ui::line()).as_field())
        .with_inline_code(HighlightStyle { color: Some(c("amber")), ..Default::default() })
        .with_inline_code_style(StyleRefinement::default().font_family(look::code_font()).text_size(u(size)))
        .with_blockquote_style(StyleRefinement::default().border_l(cpx(1.0)).border_color(c("amber")).px(u(14.0)))
        .with_table_head(StyleRefinement::default().font_weight(FontWeight::BOLD).text_color(c("amber")))
}

/// A Markdown text's headings: the name GitHub links them by, and where each is in the source.
pub(super) fn headings(text: &str) -> Vec<(String, Range<usize>)> {
    let mut out: Vec<(String, Range<usize>)> = vec![];
    let mut seen: HashMap<String, usize> = HashMap::new();
    let (mut at, mut fence) = (0, None);
    for line in text.split_inclusive('\n') {
        let from = at;
        at += line.len();
        let bare = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| bare.starts_with(m));
        if mark.is_some() && (fence.is_none() || fence == mark) {
            fence = if fence.is_some() { None } else { mark };
            continue;
        }
        let level = bare.bytes().take_while(|b| *b == b'#').count();
        if fence.is_some() || !(1..=6).contains(&level) || !bare[level..].starts_with([' ', '\t']) {
            continue;
        }
        // A link's address isn't part of the name.
        let mut name = String::new();
        let mut rest = bare[level..].trim().trim_end_matches('#');
        while let Some(i) = rest.find("](") {
            name.push_str(&rest[..i]);
            rest = rest[i + 2..].split_once(')').map_or("", |x| x.1);
        }
        name.push_str(rest);
        let slug: String = name.trim().to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-')).map(|c| if c == ' ' { '-' } else { c }).collect();
        let n = seen.entry(slug.clone()).or_insert(0);
        let start = from + (line.len() - bare.len()) + level + 1;
        out.push((if *n > 0 { format!("{slug}-{n}") } else { slug }, start..from + line.trim_end().len()));
        *n += 1;
    }
    out
}

impl FileView {
    pub(super) fn markdown(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((text, path)) = self.files.upgrade().and_then(|f| f.read(cx).editor.tab(self.id).map(|t| (t.text().clone(), t.path.clone().unwrap_or_default()))) else {
            return div().into_any_element();
        };
        match &mut self.preview {
            Some(p) if Arc::ptr_eq(&p.text, &text) || p.text == text => {}
            Some(p) => {
                p.text = text.clone();
                if let Ok(mut pictures) = p.pictures.lock() {
                    pictures.retain(|(uri, _)| text.contains(uri.as_ref()));
                }
                p.state.update(cx, |s, cx| s.set_text(&text, cx));
            }
            None => {
                let state = cx.new(|cx| TextViewState::markdown(&text, cx).selectable(true).scrollable(true));
                self.preview = Some(Preview { state, text: text.clone(), code: code_colors(), pictures: Pictures::default() });
            }
        }
        if let Some(p) = self.preview.as_mut().filter(|p| p.code.0 != look::code_fg()) {
            p.code = code_colors();
        }
        let Some(p) = &self.preview else { return div().into_any_element() };
        let list = p.state.read(cx).list_state().clone();
        if let Some(share) = self.share.filter(|_| list.item_count() > 0) {
            self.share = None;
            list.scroll_to(ListOffset { item_ix: (share * list.item_count() as f64).round() as usize, offset_in_item: px(0.0) });
        }
        let body = if text.trim().is_empty() {
            div().w_full().max_w(u(932.0)).px(u(26.0)).py(u(18.0)).italic().text_color(c("dim")).child(t("editor.empty")).into_any_element()
        } else {
            let this = cx.weak_entity();
            let dir = Path::new(&path).parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let pictures = p.pictures.clone();
            let view = TextView::new(&p.state)
                .style(markdown_style(window.viewport_size().height * 0.4))
                .selectable(true)
                .scrollable(true)
                .markdown_raw_html(true)
                .image_source(move |uri| picture(uri, &dir, &pictures))
                .shared_code_block_highlighter(p.code.1.clone())
                .on_link_click(move |link, _, window, cx| {
                    let link = link.to_string();
                    let _ = this.update(cx, |this, cx| this.follow(&link, window, cx));
                });
            div().size_full().child(view).into_any_element()
        };
        div()
            .id("fe-preview")
            .track_focus(&self.preview_focus)
            .size_full()
            .flex()
            .justify_center()
            .overflow_hidden()
            .font_family(look::font())
            .text_size(u(text_size()))
            .line_height(relative(1.6))
            .text_color(look::code_fg())
            .child(body)
            .into_any_element()
    }

    /// A link of the preview, clicked: a heading, a page in the browser, or a file beside this one.
    pub(super) fn follow(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(files) = self.files.upgrade() else { return };
        let (href, cwd) = {
            let e = &files.read(cx).editor;
            (e.href(self.id, link), e.tab(self.id).map(|t| t.cwd.clone()).unwrap_or_default())
        };
        match href {
            Href::Anchor(name) => self.reveal(&name, cx),
            Href::Web(url) => cx.open_url(&url),
            Href::File { path, line } => {
                let id = self.id;
                // The model may show another file at once: not while this one is being drawn.
                window.defer(cx, move |window, cx| files.update(cx, |f, cx| f.ask(&path, line, Some(id), &[], &cwd, window, cx)));
            }
            Href::Nothing => {}
        }
    }
}
