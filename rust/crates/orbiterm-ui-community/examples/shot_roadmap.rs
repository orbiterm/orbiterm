//! Pictures of the roadmap with made-up data, drawn without a window: `shot_roadmap <scenario> out.png [theme lang w h]`.
//! scenarios: poll, poll-done, poll-empty, board, board-done, open, open-asked, open-locked, open-busy, open-nogh, mine, mine-late,
//! build, review, shipped, team, reward, reward-plain.

use gpui::*;
use orbiterm_ui_community::roadmap::*;
use std::time::Duration;

fn person(id: &str, name: &str, tag: i64, merges: i64) -> Person {
    Person { id: id.into(), name: name.into(), tag, avatar: None, merges }
}

fn poll(revealed: bool, mine: &[i64]) -> Poll {
    let titles = [
        ("Split panes that remember their size", "Every tab keeps the layout you left it in.", 41),
        ("A command palette", "Jump to any chat, file or setting from the keyboard.", 33),
        ("Dark and light themes that follow the system", "", 18),
        ("Open a chat on a second Mac", "Pick a chat up where you left it.", 9),
        ("Show the cost of a chat as it runs", "Tokens and dollars under the title.", 6),
    ];
    Poll {
        round: Round { n: 7, ends_at: Some("2027-01-06T12:00:00Z".into()), top: 2 },
        votes: 3,
        revealed,
        voters: 112,
        ballot: titles
            .iter()
            .enumerate()
            .map(|(i, (t, w, v))| Option_ { id: i as i64 + 1, title: (*t).into(), why: (*w).into(), by: (i == 1).then(|| person("p9", "mira", 412, 2)), votes: *v, mine: mine.contains(&(i as i64 + 1)) })
            .collect(),
        moved: vec![
            Moved { id: 20, title: "Faster terminal scroll".into(), status: "progress".into(), version: None, votes: 52, mine: true },
            Moved { id: 21, title: "Chat search across folders".into(), status: "planned".into(), version: None, votes: 40, mine: false },
            Moved { id: 22, title: "Drag a file into a chat".into(), status: "shipped".into(), version: Some("0.39.0".into()), votes: 61, mine: false },
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn job(id: i64, title: &str, size: i64, votes: i64) -> Job {
    Job { id, title: title.into(), why: "People asked for this in the last round.".into(), size, platform: "both".into(), votes, done: vec!["It works on Mac and Windows".into(), "The setting is remembered".into()], start: Some("mac/Sources/AtalayTerminal/Panes.swift\nwindows/src/panes.js".into()), ..Default::default() }
}

fn board(scenario: &str) -> Board {
    let mine = scenario.starts_with("mine");
    let late = scenario == "mine-late";
    let mut open = vec![job(31, "Show the git branch in the tab", 1, 14), job(32, "Remember window size per display", 2, 9), job(33, "Import settings from VS Code", 3, 22)];
    open[0].first = true;
    open[0].asks = 2;
    open[1].asked = scenario == "open-asked";
    open[2].locked = true;
    open[2].barred = scenario == "open-barred";
    let mut building = vec![Job { team: true, ..job(40, "Faster terminal scroll", 2, 52) }];
    building.push(Job { by: Some(person("p1", "kerem", 77, 3)), day: 3, days: 7, granted_at: Some("2026-12-26T09:00:00Z".into()), due_at: Some("2027-01-02T09:00:00Z".into()), last_update: Some(LastUpdate { status: "at_risk".into(), body: "Waiting on a review".into(), at: "2026-12-28T10:00:00Z".into() }), updates: 2, ..job(41, "Tabs that can be dragged out", 2, 30) });
    if mine {
        building.insert(
            0,
            Job { mine: true, by: Some(person("me", "owen watts", 8049, 0)), day: if late { 6 } else { 1 }, days: 7, granted_at: Some("2026-12-28T09:00:00Z".into()), due_at: Some("2027-01-03T09:00:00Z".into()), last_update: Some(LastUpdate { status: "on_track".into(), body: "Started".into(), at: "2026-12-29T08:00:00Z".into() }), updates: 1, ..job(42, "Notes can be pinned to a chat", 1, 19) },
        );
    }
    let review = vec![Job { by: Some(person("p2", "juno", 150, 0)), pr: Some(218), review_at: Some("2026-12-27T10:00:00Z".into()), granted_at: Some("2026-12-20T10:00:00Z".into()), pr_at: Some("2026-12-27T10:00:00Z".into()), ..job(50, "A shortcut to rename a tab", 1, 11) }];
    let shipped = vec![
        Job { by: Some(person("p3", "arda", 9, 5)), pr: Some(201), version: Some("0.39.0".into()), mine: scenario.starts_with("reward"), ..job(60, "Copy a code block with one click", 1, 24) },
        Job { by: Some(person("p4", "lena", 33, 1)), pr: Some(190), version: Some("0.38.0".into()), ..job(61, "Show elapsed time in the chat list", 1, 17) },
    ];
    let me = Me {
        task: mine.then(|| MyTask { id: 42, day: if late { 6 } else { 1 }, days: 7, due_at: Some("2027-01-03T09:00:00Z".into()), extended: false }),
        request: (scenario == "open-busy" && false).then_some(0),
        merges: if scenario.starts_with("reward") { 12 } else { 0 },
        github: scenario != "open-nogh",
    };
    Board { me, open, building, review, shipped, shipped_total: Some(14) }
}

fn updates() -> Vec<Update> {
    vec![
        Update { id: 3, status: "at_risk".into(), body: "The drag works, the drop target flickers on Windows.\nLooking at it tomorrow.".into(), at: "2026-12-28T10:00:00Z".into(), by: Some(person("p1", "kerem", 77, 3)), mine: false },
        Update { id: 2, status: "on_track".into(), body: "Picked it up. Started with the tab strip.".into(), at: "2026-12-26T12:00:00Z".into(), by: Some(person("p1", "kerem", 77, 3)), mine: false },
    ]
}

fn main() {
    let mut a = std::env::args().skip(1);
    let scenario = a.next().expect("scenario");
    let out = a.next().expect("out.png");
    let theme = a.next().unwrap_or_else(|| "orbiterm".into());
    let lang = a.next().unwrap_or_else(|| "en".into());
    let w: f32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(1240.0);
    let h: f32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(780.0);
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::init(cx);
        orbiterm_base::i18n::set(&lang);
        orbiterm_base::themes::choose(&theme);
        let sc = scenario.clone();
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), show: false, focus: false, ..Default::default() };
        let mut page = None;
        let window = cx
            .open_window(options, |window, cx| {
                window.set_rem_size(px(orbiterm_ui::TEXT));
                let store = store(cx);
                store.update(cx, |s, _| {
                    s.poll = Some(match sc.as_str() {
                        "poll-empty" => Poll { ballot: vec![], ..poll(false, &[]) },
                        "poll-done" | "board-done" => poll(true, &[1, 2, 5]),
                        "board" | "poll" => poll(false, &[2]),
                        _ => poll(true, &[1]),
                    });
                    if sc.starts_with("poll") {
                        s.board_gone = true;
                    } else {
                        s.board = Some(board(&sc));
                    }
                });
                let view = cx.new(|cx| Roadmap::new(window, cx));
                page = Some(view.clone());
                view.update(cx, |p, cx| {
                    let id = match sc.as_str() {
                        "open" | "open-asked" | "open-nogh" => 31,
                        "open-locked" | "open-barred" => 33,
                        "mine" | "mine-late" => 42,
                        "build" => 41,
                        "review" => 50,
                        "shipped" => 60,
                        "team" => 40,
                        _ => 0,
                    };
                    if id != 0 {
                        p.pick(id, window, cx);
                        if matches!(id, 41 | 42 | 50) {
                            p.preview_updates(id, updates());
                        }
                    }
                    if sc.starts_with("reward") {
                        p.preview_reward(60);
                    }
                });
                cx.new(|cx| gpui_base::Root::new(view, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        drop(page);
        cx.spawn(async move |cx| {
            for _ in 0..8 {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
