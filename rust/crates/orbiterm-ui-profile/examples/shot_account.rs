//! Pictures of the account, share card and Wrap screens with made-up data: `shot_account <kind> out.png [w h]`.
//! kinds: out, in, code, hint, leave, leave-guest, merge, back, terms, menu, menu-out, danger, card, card-last, card-none, card-anon,
//! share, wrap-start, wrap-0 .. wrap-9.
#[path = "harness/mod.rs"]
mod harness;

use gpui::*;
use orbiterm_cloud::account::{AccountInfo, Device, Methods, Pending, Terms};
use orbiterm_cloud::orbs::Wrapped;
use orbiterm_ui_profile::{account, sharecard, wrapped};
use serde_json::json;

fn info(signed_in: bool) -> AccountInfo {
    AccountInfo {
        id: "a1".into(),
        name: Some("owen watts".into()),
        tag: Some(8049),
        signed_in,
        github: signed_in.then(|| "owenwatts".into()),
        email: signed_in.then(|| "owen@example.com".into()),
        terms: Terms { current: 2, accepted: 1 },
        devices: vec![
            Device { id: "d1".into(), os: Some("macOS 15.2".into()), app: Some("0.40.0".into()), last_seen: Some("2026-12-29T09:00:00Z".into()), current: true },
            Device { id: "d2".into(), os: Some("Windows 11".into()), app: Some("0.39.2".into()), last_seen: Some("2026-12-27T19:00:00Z".into()), current: false },
            Device { id: "d3".into(), os: Some("macOS 14.6".into()), app: Some("0.38.0".into()), last_seen: Some("2026-12-01T09:00:00Z".into()), current: false },
        ],
        methods: Methods { github: true, email: true, profile: true, github_calendar: true },
        ..Default::default()
    }
}

fn wrapped_data() -> Wrapped {
    let hod: Vec<f64> = (0..24).map(|h| if (21..24).contains(&h) { 0.12 } else if h < 3 { 0.07 } else if (9..18).contains(&h) { 0.05 } else { 0.01 }).collect();
    Wrapped {
        live: true,
        season: "2026".into(),
        data: Some(json!({
            "name": "owen watts", "tag": 8049, "joined": "2026-02-03", "activeDays": 211, "hours": 842.5,
            "daySeries": (0..120).map(|i| ((i * 7) % 11) as f64 / 2.0).collect::<Vec<_>>(),
            "fireDays": 64, "bestDay": {"day": "2026-09-14", "hours": 15.5}, "streak": 23,
            "topModel": {"id": "x", "name": "Opus 5", "share": 0.62}, "models": [{"name": "Opus 5", "share": 0.62}, {"name": "Sonnet 5.5", "share": 0.25}, {"name": "GPT-6 Astra", "share": 0.1}],
            "topEffort": "high", "tokens": 3_400_000_000u64, "reasoning": 410_000_000u64,
            "weeks": [12, 9, 7, 4, 3, 1, 2, 5], "weeksFirst": 1, "weeksTop": 5, "bestPlace": 1,
            "attacks": {"fired": 18, "received": 7, "orbSpent": 360},
            "hod": hod, "peakHour": 22, "persona": {"id": "night", "name": "Gece kuşu", "line": "Dünya uyurken sen kod yazıyorsun."},
            "rank": "Jonin", "level": 31, "badges": [1, 2, 3, 4, 5],
        })),
        ..Default::default()
    }
}

fn main() {
    let mut a = std::env::args().skip(1);
    let kind = a.next().expect("kind");
    let out = a.next().expect("out.png");
    let w: f32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    let k = kind.clone();
    let build = move |window: &mut Window, cx: &mut App| -> AnyView {
        match k.as_str() {
            "out" | "in" | "code" | "hint" => {
                let mut i = info(k != "out");
                if k == "hint" {
                    i.email = None;
                    i.email_hint = Some("owen@work.example".into());
                }
                let pane = cx.new(|cx| account::AccountPane::with_data(i, window, cx).with_sync(true, |_, _, _| {}));
                if k == "code" {
                    pane.update(cx, |p, cx| p.show_email(cx));
                }
                cx.new(|_| Page(pane.into())).into()
            }
            "danger" => {
                let d = cx.new(|_| account::DangerPane::with_data(true));
                cx.new(|_| Page(d.into())).into()
            }
            "leave" => {
                account::leave_sheet_with(&info(true), window, cx);
                empty(cx)
            }
            "leave-guest" => {
                account::leave_sheet_with(&info(false), window, cx);
                empty(cx)
            }
            "merge" | "back" => {
                let back = k == "back";
                let p = Pending {
                    id: "p1".into(),
                    kind: "github".into(),
                    mine: json!({"name": "owen watts", "tag": 8049, "level": 4, "rank": "Academy Student", "hours": 12, "friends": 1, "devices": 1}),
                    theirs: json!({"name": "ow", "tag": 1201, "level": 31, "rank": "Jonin", "hours": 842, "friends": 14, "devices": 2, "deleted": back, "keptUntil": "2027-01-10T00:00:00Z"}),
                };
                account::merge_sheet(p, None, window, cx);
                empty(cx)
            }
            "terms" => {
                account::terms_sheet(2, window, cx);
                empty(cx)
            }
            "menu" | "menu-out" => {
                let menu = account::account_menu(info(k == "menu"), account::MenuOptions { status: Some("online".into()), sync: Some(true) }, point(px(12.0), px(48.0)), window, cx);
                cx.new(|_| Page(menu.into())).into()
            }
            "card" | "card-last" | "card-none" | "card-anon" | "share" => {
                let mut d = sharecard::CardData::sample();
                match k.as_str() {
                    "card-last" => {
                        d.live = false;
                        d.final_ = true;
                        d.last = true;
                        d.week_label = "LAST WEEK".into();
                        d.rank = Some((1, 412));
                        d.fire = 0;
                    }
                    "card-none" => {
                        d.rank = None;
                        d.week_label = "ALL TIME".into();
                        d.week_range = String::new();
                        d.hours = Some(0);
                    }
                    "card-anon" => {
                        d.anon = true;
                        d.rank = Some((3, 412));
                        d.fire = 2;
                    }
                    _ => {}
                }
                if k == "share" {
                    sharecard::open_with(d, Some(["2026-12-14".into(), "2026-12-21".into()]), window, cx);
                    return empty(cx);
                }
                let svg = sharecard::card_svg(&d);
                let pix = sharecard::rasterize(&svg, 600).expect("card");
                let rgba = image::RgbaImage::from_raw(pix.width(), pix.height(), pix.data().to_vec()).expect("pixels");
                let mut bgra = rgba;
                for p in bgra.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
                let render = std::sync::Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(bgra), 1)));
                cx.new(|_| Pic(render)).into()
            }
            _ if k.starts_with("wrap") => {
                let at = k.strip_prefix("wrap-").and_then(|n| n.parse::<usize>().ok());
                wrapped::open_with(wrapped_data(), at, window, cx);
                empty(cx)
            }
            _ => panic!("unknown kind"),
        }
    };
    harness::run(w, h, build, vec![(out, None)]);
}

struct Page(AnyView);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().justify_center().p(px(24.0)).child(div().w(px(560.0)).child(self.0.clone()))
    }
}

struct Empty;
impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn empty(cx: &mut App) -> AnyView {
    cx.new(|_| Empty).into()
}

struct Pic(std::sync::Arc<RenderImage>);
impl Render for Pic {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().justify_center().child(img(self.0.clone()).w(px(600.0)).h(px(750.0)))
    }
}
