//! Draws the Source Control page to a PNG without showing a window: `shot out.png seconds [dir…]`, the dirs standing in for
//! open terminals. `DIFF=repo-relative-path` opens that file's diff, `THEME`, `LANG` as the app reads them.

use gpui::*;
use orbiterm_ui_git as git;
use std::time::Duration;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("shot out.png seconds [dir…]");
    let seconds: f32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let dirs: Vec<String> = args.collect();
    tracing_subscriber::fmt().with_env_filter("warn").init();
    let (w, h) = std::env::var("SIZE").ok().and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().unwrap_or(1240.0), b.parse().unwrap_or(780.0)))).unwrap_or((1240.0, 780.0));
    gpui_platform::application().with_activation_policy(ActivationPolicy::Prohibited).run(move |cx| {
        if let Ok(l) = std::env::var("LANG_CODE") {
            orbiterm_base::i18n::set(&l);
        }
        if let Ok(th) = std::env::var("THEME") {
            orbiterm_base::themes::preview(&th);
        }
        gpui_base::init(cx);
        orbiterm_term::settings::load_fonts(cx);
        orbiterm_ui::hub::Hub::init(true, cx);
        orbiterm_ui::init(cx);
        git::init(cx);
        git::data::pin_dirs(dirs.clone());
        let bounds = Bounds { origin: point(px(0.0), px(0.0)), size: size(px(w), px(h)) };
        let options = WindowOptions { show: false, focus: false, window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let mut page = None;
        let mut holder = None;
        let window = cx
            .open_window(options, |window, cx| {
                let view = cx.new(|cx| git::scm::SourceControl::new("git", window, cx));
                page = Some(view.clone());
                let h = cx.new(|_| Holder(view.into()));
                holder = Some(h.clone());
                cx.new(|cx| gpui_base::Root::new(h, window, cx))
            })
            .expect("window");
        let window: AnyWindowHandle = window.into();
        let page = page.unwrap();
        let holder = holder.unwrap();
        cx.spawn(async move |cx| {
            let steps = (seconds * 10.0) as usize;
            for i in 0..steps {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if i == steps / 3 {
                    if let Ok(path) = std::env::var("DIFF") {
                        let (root, file) = path.split_once('|').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
                        let staged = std::env::var_os("STAGED").is_some();
                        let t0 = std::time::Instant::now();
                        let _ = cx.update_entity(&page, |p, cx| p.open_diff(git::diffpane::Spec { root, path: file, staged, commit: String::new(), parent: None, status: "M".into() }, cx));
                        loop {
                            cx.background_executor().timer(Duration::from_millis(2)).await;
                            let ready = cx.update(|cx| page.read(cx).diff_pane().is_some_and(|d| d.read(cx).has_view()));
                            if ready || t0.elapsed().as_secs() > 10 {
                                break;
                            }
                        }
                        eprintln!("PERF diff ready after {:?}", t0.elapsed());
                        let t1 = std::time::Instant::now();
                        let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                        eprintln!("PERF diff first draw {:?}", t1.elapsed());
                    }
                }
                if i == steps / 3 {
                    if let Ok(path) = std::env::var("FILE") {
                        let roots: Vec<String> = std::env::var("ROOTS").map(|r| r.split(':').map(String::from).collect()).unwrap_or_default();
                        let _ = window.update(cx, |_, window, cx| git::fileedit::open_file(&path, None, &roots, std::env::var_os("TERM_CLICK").is_some(), "", window, cx));
                    }
                }
                if i == 1 && std::env::var_os("SHEET").is_some() {
                    orbiterm_git::model_source::install();
                    if let Ok(top) = std::env::var("SHEET_DIR") {
                        orbiterm_git::model_source::ship().refresh(&top, false, true);
                    }
                }
                if i == steps / 3 && std::env::var_os("SHEET").is_some() {
                    let kind = std::env::var("SHEET").unwrap_or_default();
                    let dir = std::env::var("SHEET_DIR").unwrap_or_default();
                    let _ = window.update(cx, |_, window, cx| match kind.as_str() {
                        "new" => git::worktree_ui::new_worktree(&dir, std::rc::Rc::new(|_, _, _, _| {}), window, cx),
                        "create" => git::worktree_ui::ship(git::worktree_ui::ShipKind::Create, &dir, window, cx),
                        "merge" => git::worktree_ui::ship(git::worktree_ui::ShipKind::Merge, &dir, window, cx),
                        _ => git::worktree_ui::ship(git::worktree_ui::ShipKind::Delete, &dir, window, cx),
                    });
                }
                if i == steps / 3 && std::env::var_os("FILE").is_some() {
                    let t0 = std::time::Instant::now();
                    let files = cx.update(|cx| git::fileedit::files(cx));
                    loop {
                        cx.background_executor().timer(Duration::from_millis(2)).await;
                        let ids = cx.update(|cx| files.read(cx).open_ids());
                        if !ids.is_empty() || t0.elapsed().as_secs() > 5 {
                            break;
                        }
                    }
                    eprintln!("PERF page ready after {:?}", t0.elapsed());
                    let page = cx.update(|cx| files.read(cx).open_ids().first().and_then(|id| files.read(cx).page(*id)));
                    if let Some(p) = page {
                        let _ = cx.update_entity(&holder, |h, cx| {
                            h.0 = p.into();
                            cx.notify();
                        });
                    }
                    let t1 = std::time::Instant::now();
                    let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                    eprintln!("PERF first draw {:?}", t1.elapsed());
                    let t2 = std::time::Instant::now();
                    for _ in 0..5 {
                        let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                    }
                    eprintln!("PERF 5 more draws {:?}", t2.elapsed());
                }
                if false {
                    let files = cx.update(|cx| git::fileedit::files(cx));
                    let page = cx.update(|cx| files.read(cx).open_ids().first().and_then(|id| files.read(cx).page(*id)));
                    if let Some(p) = page {
                        let _ = cx.update_entity(&holder, |h, cx| {
                            h.0 = p.into();
                            cx.notify();
                        });
                    }
                }
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            let t3 = std::time::Instant::now();
            for _ in 0..5 {
                let _ = window.update(cx, |_, window, cx| window.draw(cx).clear(cx));
            }
            eprintln!("PERF steady 5 draws {:?}", t3.elapsed());
            let image = window.update(cx, |_, window, _| window.render_to_image()).expect("window").expect("image");
            image.save(&out).expect("png");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

struct Holder(AnyView);

impl Render for Holder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(self.0.clone()).children(orbiterm_ui::layer::layers(window, cx))
    }
}
