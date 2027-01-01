//! Somebody's layout on their page: a small picture of it in their colours, and the button that makes it yours.

use crate::common::{self, opt, sans, u};
use crate::hero::Room;
use crate::profile::{Person, ProfilePage};
use crate::stats;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::layouts::Copied;
use orbiterm_base::{t, themes, tp};
use orbiterm_ui::controls::Look;
use orbiterm_ui::layout::{Layout, mini::mini, words};
use orbiterm_ui::{c, icon, icons, tip};
use orbiterm_ui_settings::layouts;

impl ProfilePage {
    /// None: it is yours, or they have an app from before the layouts.
    pub(crate) fn their_layout(&self, who: &Person, room: Room, cx: &mut Context<Self>) -> Option<Div> {
        let data = self.data.as_ref().filter(|_| !who.me)?;
        let theirs = Copied::theirs(&opt(data, "id")?, &who.name, data.get("layout")?, self.owner_theme().as_deref())?;
        let theme = themes::all().iter().find(|t| t.spec.id == theirs.worn.theme)?.spec.name.clone();
        let small = room == Room::Small;
        let mut picture = div()
            .map(|d| if small { d.w_full() } else { d.flex_1().min_w_0().max_w(u(420.0)) })
            .overflow_hidden()
            .rounded(u(6.0))
            .border_1()
            .border_color(who.rc.opacity(0.35))
            .child(mini(&theirs.of, &theirs.worn, if small { 1.15 } else { 1.3 }));
        picture.style().aspect_ratio = Some(1.6);
        let same = Layout::global(cx).read(cx).worn().same(&theirs.worn);
        let about = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(u(180.0))
            .items_start()
            .gap(u(6.0))
            .child(stats::heading(t("profile.layout"), None).mb(u(4.0)))
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(20.0)).line_height(u(26.0)).child(words(&theirs.of).0))
            .child(div().text_color(c("txt2")).text_size(u(14.0)).line_height(u(20.0)).child(tp("profile.layout.colours", &[("theme", &theme)])))
            .child(div().mt(u(10.0)).map(|d| {
                if same {
                    return d.flex().items_center().gap(u(8.0)).h(u(36.0)).text_color(c("txt2")).text_size(u(14.0)).child(icon(icons::CHECK, 1.0, c("green"))).child(t("profile.layout.same"));
                }
                d.child(common::act("pv-layout-copy", t("profile.layout.copy"), Look::Main).h(u(36.0)).px(u(22.0)).text_size(u(14.0)).tooltip(tip(t("profile.layout.copyTip"))).on_click(move |_, _, cx| layouts::copy(theirs.clone(), cx)))
            }))
            .child(div().flex_1())
            .child(div().text_color(c("txt3")).text_size(u(12.0)).line_height(u(17.0)).child(tp("profile.layout.sample", &[("name", &who.name)])));
        Some(stats::boxed(who.rc).font_family(sans()).p(u(20.0)).child(div().flex().gap(u(24.0)).when(small, |d| d.flex_col().gap(u(16.0))).child(picture).child(about)))
    }
}
