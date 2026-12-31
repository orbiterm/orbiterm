//! The folder strip above the board: which folder is shown.
use orbiterm_ui::hand::Looks;
use super::*;

/// A folder and what in it answers to the pointer over it.
const CHIP: &str = "note-scope";

impl NotesBoard {
    /// A project's folder, and whether it is gone.
    pub(super) fn folder(&self, dir: &str) -> String {
        if self.lost.contains(dir) { format!("{dir} · {}", t("notes.project.gone")) } else { dir.to_owned() }
    }

    pub(super) fn scopes(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.projects.is_empty() {
            return None;
        }
        // The one picked is always among those in view.
        let mut order: Vec<&ProjectRow> = self.projects.iter().collect();
        if let Some(i) = order.iter().position(|p| Some(&p.dir) == self.scope.as_ref()).filter(|i| *i >= CHIPS) {
            order.swap(CHIPS - 1, i);
        }
        // css's 18ch: as many zeros of the page's font.
        let size = orbiterm_ui::scope::em_size(window.viewport_size().width);
        let font = window.text_system().resolve_font(&font(orbiterm_ui::mono()));
        let widest = window.text_system().ch_advance(font, size).unwrap_or(size * 0.6) * 18.0 + px(0.5);
        let chip = |id: SharedString, label: String, on: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(pt(6.0))
                .h(pt(24.0))
                .px(pt(9.0))
                .border_1()
                .whitespace_nowrap()
                .cursor(shape::pointer())
                .role(Role::Button)
                .aria_label(label)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .transition(orbiterm_ui::motion::ms(200).only(&[Fading::Text, Fading::Border, Fading::Background]).calm())
                .map(|d| {
                    if orbiterm_ui::hand::own() {
                        // Plain words, the picked one on its band.
                        let d = d.border_color(transparent_black());
                        return if on { d.as_chosen().font_weight(FontWeight::BOLD) } else { d.text_color(c("sky")).hover(|s| s.bg(orbiterm_ui::hand::touch(0.1)).text_color(orbiterm_ui::hand::on())) };
                    }
                    if on {
                        d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD)
                    } else {
                        d.border_color(crate::line()).text_color(c("txt3")).hover(|s| s.border_color(c("accent")).text_color(c("hi")).shadow(crate::glow(0.35)))
                    }
                })
        };
        let number = |n: usize| div().text_size(crate::em(0.9)).opacity(0.8).child(n.to_string());
        let all = chip("scope-all".into(), t("notes.scope.all"), self.scope.is_none()).on_click(cx.listener(|b, _, _, cx| b.pick(None, cx))).child(t("notes.scope.all")).child(number(self.notes.len()));
        let shown = order.iter().take(CHIPS).map(|p| {
            let on = self.scope.as_ref() == Some(&p.dir);
            let (dir, gone) = (p.dir.clone(), self.lost.contains(&p.dir));
            chip(format!("scope-{dir}").into(), p.label.clone(), on)
                .tooltip(orbiterm_ui::tip(self.folder(&dir)))
                .on_click(cx.listener(move |b, _, _, cx| b.pick(Some(dir.clone()), cx)))
                .group(CHIP)
                .child(folder_icon(on).transition(orbiterm_ui::motion::ms(200).calm()).when(!on && !orbiterm_ui::hand::own(), |s| s.group_hover(CHIP, |s| s.text_color(c("hi")))))
                .child(orbiterm_ui::one_line(p.label.clone()).max_w(widest).when(gone, |d| d.text_color(c("dim")).line_through()))
                .child(number(p.count))
        });
        let shown: Vec<_> = shown.collect();
        let rest: Vec<(String, String, usize)> = order.iter().skip(CHIPS).map(|p| (p.dir.clone(), p.label.clone(), p.count)).collect();
        let more = (!rest.is_empty()).then(|| {
            let aria = tp("notes.scope.moreAria", &[("count", &rest.len().to_string())]);
            chip("scope-more".into(), aria, false)
                .on_click(cx.listener(move |b, ev: &ClickEvent, window, cx| {
                    let this = cx.weak_entity();
                    let items = rest.iter().map(|(dir, label, count)| {
                        let (this, dir) = (this.clone(), dir.clone());
                        Item::new(label.clone(), move |_, cx| drop(this.update(cx, |b, cx| b.pick(Some(dir.clone()), cx)))).icon(glyph::FOLDER).keys(count.to_string())
                    });
                    b.show_menu(items.collect(), ev.position() + point(px(-8.0), px(12.0)), window, cx);
                }))
                .child(t("notes.scope.more"))
                .child(glyph::sign(glyph::DOWN, 12.0))
        });
        Some(div().id("scopes").role(Role::Group).aria_label(t("notes.board.project")).flex().flex_none().flex_wrap().items_center().gap(pt(6.0)).mt(pt(10.0)).child(all).children(shown).children(more).into_any_element())
    }

    pub(super) fn pick(&mut self, scope: Option<String>, cx: &mut Context<Self>) {
        self.scope = scope;
        self.list.0.borrow().base_handle.set_offset(Point::default());
        cx.notify();
    }
}

/// The folder before a project's name, in the name's own colour where the theme has icons of its own.
fn folder_icon(on: bool) -> Svg {
    match shape::hand() {
        shape::Hand::Usual => crate::panel::svg_icon(glyph::FOLDER, 12.0, c(if on { "ink" } else { "txt3" })),
        shape::Hand::Characters => crate::panel::svg_icon(glyph::FOLDER, 16.0, if on { orbiterm_ui::hand::on() } else { c("sky") }),
        shape::Hand::Blocks => crate::panel::svg_icon(glyph::FOLDER, 16.0, c(if on { "ink" } else { "sky" })),
    }
}
