//! The screens of the other crates in this app: what each asks of it, and the ways from one to another.

use crate::{desk, pages};
use crate::ui::{icons, layer, sound};
use crate::watch::{self, Watch};
use crate::window;
use crate::{TRIAL, accounts, chats, cleanup, companion, corner, discord, feed, keys, look, mcp, me, moments, sharing, start, watchdog, worktrees};
use gpui::*;
use orbiterm_model::accounts::ClaudeAccounts;
use orbiterm_model::aicolors;
use orbiterm_model::launch::AccountPick;
use orbiterm_term::session::Launch;
use orbiterm_ui::online::Online;
use orbiterm_ui_community::{feedback, inbox, roadmap, welcome};
use orbiterm_ui_env as env;
use orbiterm_ui_messages::chat_window;
use orbiterm_ui_messages::friends::FriendsPage;
use orbiterm_ui_messages::store::{Messages, MessagesEvent};
use orbiterm_ui_notes as notes;
use orbiterm_ui_profile::{badge_art, leaderboard, profile};
use orbiterm_ui_settings::{self as settings, Changed};
use orbiterm_usage::savers::{Bundled, Savers};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// A file the app ships beside its program; in a build run from the sources, the Mac app's own.
pub fn resource(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let shipped = if cfg!(target_os = "macos") { dir.parent()?.join("Resources") } else { dir.join("resources") };
    let sources = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../mac/Resources");
    [shipped.join(name), PathBuf::from(sources).join(name)].into_iter().find(|p| p.exists())
}

pub fn savers() -> Arc<Savers> {
    static ONE: OnceLock<Arc<Savers>> = OnceLock::new();
    ONE.get_or_init(|| {
        let rtk = if cfg!(windows) { "rtk.exe" } else { "rtk" };
        Arc::new(Savers::new(Bundled { rtk: resource(rtk), caveman: resource("caveman") }))
    })
    .clone()
}

/// What the settings can't do by themselves.
struct ForSettings;

impl settings::Host for ForSettings {
    fn terminal_look_changed(&self, _: &mut App) {
        look::apply();
    }

    fn mcp(&self) -> Option<Arc<orbiterm_notes::mcp::Config>> {
        Some(Arc::new(mcp::config()))
    }

    fn savers(&self) -> Option<Arc<Savers>> {
        Some(savers())
    }

    fn sign_in(&self, account: &str, _: &mut Window, cx: &mut App) {
        let dir = ClaudeAccounts::account(Some(account)).and_then(|a| a.env_dir().map(PathBuf::from));
        let launch = Launch { cwd: orbiterm_base::paths::home().to_path_buf(), command: Some(["claude", "auth", "login"].map(str::to_owned).to_vec()), account_dir: dir };
        cx.defer(|cx| {
            if let Some(session) = desk::start(launch, cx) {
                desk::call(&session, orbiterm_base::t("dialog.signInClaude"), cx);
            }
        });
    }

    fn chats_running(&self, account: &str, cx: &App) -> usize {
        accounts::running(account, cx)
    }

    fn notes_ai_changed(&self, cx: &mut App) {
        mcp::refresh(cx);
        mcp::tell_ais(cx);
    }

    fn open_notes_ai(&self, window: &mut Window, cx: &mut App) {
        notes::open_ai(window, cx);
    }

    fn app_version(&self) -> String {
        crate::server::VERSION.to_owned()
    }

    fn open_cleanup(&self, window: &mut Window, cx: &mut App) {
        cleanup::open(window, cx);
    }

    fn discord(&self) -> Option<bool> {
        Some(discord::connected())
    }

    fn open_whats_new(&self, window: &mut Window, cx: &mut App) {
        whats_new(window, cx);
    }

    fn mascot_asset(&self, cx: &App) -> Option<settings::MascotAsset> {
        companion::asset(cx)
    }

    fn mascot_get(&self, cx: &mut App) {
        orbiterm_mascot::mascot_get(cx);
    }

    fn mascot_cancel(&self, cx: &mut App) {
        orbiterm_mascot::mascot_cancel(cx);
    }

    fn mascot_remove(&self, cx: &mut App) {
        orbiterm_mascot::mascot_remove(cx);
    }

    fn open_url(&self, url: &str, cx: &mut App) {
        cx.open_url(url);
    }
}

/// The env files of a project: over a terminal that is in it, else over a new one there.
struct ForEnv;

impl env::Host for ForEnv {
    fn open_env(&self, folder: &str, window: &mut Window, cx: &mut App) {
        let sync = env::sync(cx);
        let inside = |cwd: &str| cwd == folder || sync.link_for(cwd).is_some_and(|l| l.root == folder);
        let open = desk::Desk::global(cx).read(cx).workspaces().into_iter().find_map(|w| {
            let w = w.read(cx);
            w.panes.iter().map(|p| p.view.read(cx).session()).find(|s| inside(&s.current_dir().to_string_lossy())).map(|s| s.name())
        });
        if let Some(name) = open {
            desk::show(&name, window, cx);
            desk::with(&name, window, cx, |w, id, window, cx| w.show_env(id, window, cx));
            return;
        }
        let folder = folder.to_owned();
        window::with_main(window, cx, move |w, window, cx| {
            if let Some(name) = w.start(&folder, None, &AccountPick::Rule, window, cx) {
                desk::with(&name, window, cx, |w, id, window, cx| w.show_env(id, window, cx));
            }
        });
    }
}

/// The welcome and the update sheet let no other dialog come over them.
fn taken(cx: &App) -> bool {
    start::welcoming(cx) || settings::update_open(cx)
}

/// Settings from the app's menu: not over another dialog.
pub fn settings(window: &mut Window, cx: &mut App) {
    if !taken(cx) && !layer::has_dialog(window, cx) {
        settings::open_settings(None, window, cx);
    }
}

pub fn whats_new(window: &mut Window, cx: &mut App) {
    if taken(cx) {
        return;
    }
    welcome::whatsnew::open_whats_new(None, window, cx, |cx| {
        let model = inbox::Model::global(cx);
        model.update(cx, |m, cx| m.set_whats_new_unread(false, cx));
    });
}

pub fn tips(window: &mut Window, cx: &mut App) {
    if taken(cx) {
        return;
    }
    welcome::whatsnew::open_tips(start::keys, window, cx);
}

pub fn friends(window: &mut Window, cx: &mut App) {
    let store = Messages::init(cx);
    pages::show("friends", window, cx, |window, cx| cx.new(|cx| FriendsPage::new(store, window, cx)));
}

/// The conversation with a friend, in the chats' own window.
pub fn chat_with(friend: &str, _: &mut Window, cx: &mut App) {
    chat_window::open(Some(friend), cx);
}

/// Something of the main window opened over all of it: the windows that ride above it step out of the way, and come back.
pub fn step_aside(aside: bool, cx: &mut App) {
    chat_window::step_aside(aside, cx);
    notes::window::step_aside(aside, cx);
    crate::ride::step_aside(aside, cx);
}

/// The friends' requests that wait for an answer, and the messages not read yet.
pub fn waiting(cx: &App) -> (usize, usize) {
    Messages::global(cx).map_or((0, 0), |m| {
        let m = m.read(cx);
        (m.incoming.len(), m.unread().max(0) as usize)
    })
}

/// The number on the friends' icon: the requests, and while none waits the unread messages. Never both added up: a request isn't
/// a message.
pub fn unread(cx: &mut App) -> usize {
    match waiting(cx) {
        (0, unread) => unread,
        (requests, _) => requests,
    }
}

pub fn feedback(window: &mut Window, cx: &mut App) {
    feedback::open(window, cx);
}

pub fn init(cx: &mut App) {
    orbiterm_ui_settings::init(cx);
    orbiterm_ui_profile::init(cx);
    if notes::init(cx).is_some()
        && let Some(library) = notes::state::library(cx)
    {
        mcp::init(library, cx);
    }
    settings::set_host(Rc::new(ForSettings), cx);
    let bus = settings::bus(cx);
    cx.subscribe(&bus, |_, what: &Changed, cx| match what {
        // The terminals' look was applied by `ForSettings` already.
        Changed::Theme | Changed::InterfaceFont => look::apply(),
        Changed::Shortcuts => keys::bind(cx),
        Changed::Language => {
            keys::bind(cx);
            // The words of the menu bar's sign.
            mcp::refresh(cx);
            // Source Control makes its group names and graph rows once: again in the new language.
            if let Some(scm) = orbiterm_ui_git::scm::open_page(cx) {
                scm.update(cx, |s, cx| s.language_changed(cx));
            }
            // Clean Up's rows are named by the engine's round.
            orbiterm_ui_overlay::watch::look_now();
        }
        Changed::Pref("mcpMode") => mcp::refresh(cx),
        Changed::Pref("notifyDone") => watch::switched(cx),
        Changed::Pref("powerSaveAuto") => orbiterm_map::map::power_changed(cx),
        Changed::Pref("endSessionsOnQuit") => orbiterm_term::host::set_end_on_drop(crate::quit::end_on_quit()),
        Changed::Pref("cleanupSuggest" | "cleanupSwapGB" | "cleanupIdleHours") => orbiterm_ui_overlay::watch::look_now(),
        Changed::Pref("claudeAccounts" | "soundOn") | Changed::InterfaceSize => cx.refresh_windows(),
        _ => {}
    })
    .detach();

    roadmap::set_hooks(
        roadmap::Hooks {
            idea: Rc::new(feedback),
            profile: Rc::new(orbiterm_ui_profile::open_profile),
            github: Rc::new(|window, cx| settings::open_settings(Some("account"), window, cx)),
        },
        cx,
    );
    inbox::set_hooks(
        inbox::Hooks {
            badge_art: Some(Rc::new(badge_art::lit)),
            badge_name: Some(Rc::new(badge_art::name)),
            tier_name: Some(Rc::new(badge_art::tier_name)),
            metal: Some(Rc::new(badge_art::glow)),
            open_board: Some(Rc::new(leaderboard::open)),
            open_roadmap: Some(Rc::new(roadmap::open)),
            open_inventory: Some(Rc::new(|window, cx| profile::open("me", window, cx))),
            open_comments: Some(Rc::new(profile::open_comments)),
            open_feedback: Some(Rc::new(feedback)),
            open_whatsnew: Some(Rc::new(whats_new)),
            open_chat: Some(Rc::new(chat_with)),
            open_note: Some(Rc::new(notes::open_shared)),
            env_invite: Some(Rc::new(env::invite)),
            week_card: Some(Rc::new(orbiterm_ui_profile::sharecard::week_card)),
            featured: Some(Rc::new(|cx| orbiterm_ui_profile::badges::store(cx).read(cx).displayed().map(|(id, _)| id))),
            feature: Some(Rc::new(|id, cx| orbiterm_ui_profile::badges::store(cx).update(cx, |s, cx| s.feature(Some(id.to_owned()), false, cx)))),
            replay_badge: Some(Rc::new(|id, tier, _, cx| {
                if let Some(m) = orbiterm_ui_moments::Moments::global(cx) {
                    m.update(cx, |m, cx| m.reveal(id, tier, 1, cx));
                }
            })),
            sign_in_card: Some(Rc::new(notes::sign_in_card)),
            note_sign_in: Some(Rc::new(|_, window, cx| settings::open_settings(Some("account"), window, cx))),
            env_sign_in: Some(Rc::new(|_, window, cx| settings::open_settings(Some("account"), window, cx))),
            env_tile: Some(Rc::new(|id, title, side, waiting, _| env::invite_tile(id, title, side, waiting))),
            env_face: Some(Rc::new(|id, name, avatar, side, cx| env::invite_face(env::EnvPerson { id: id.into(), name: name.into(), tag: None, avatar: avatar.map(str::to_owned) }, side, cx))),
            guest: Some({
                let mine = orbiterm_ui_profile::mine::mine(cx);
                Rc::new(move |cx| mine.read(cx).account.as_ref().is_some_and(|a| !a.signed_in))
            }),
            ..Default::default()
        },
        cx,
    );
    profile::on_message(chat_with, cx);
    settings::register_pane("account", "settings.g.account", icons::PERSON, |window, cx| cx.new(|cx| orbiterm_ui_profile::account::AccountPane::new(window, cx)).into(), cx);
}

fn log(done: anyhow::Result<()>) {
    if let Err(e) = done {
        tracing::warn!("{e:#}");
    }
}

/// The app came to the front, went behind other windows, or the user went from one of its windows to another.
pub fn looked_at(cx: &mut App) {
    cx.defer(|cx| {
        let here = cx.active_window().is_some_and(|w| !corner::is(w, cx));
        let changed = Watch::global(cx).update(cx, |w, cx| w.set_here(here, cx));
        watch::recheck(cx);
        watchdog::set_front(here, cx);
        moments::set_front(here, cx);
        feed::set_front(here, cx);
        cleanup::set_active(here, cx);
        env::set_active(here, cx);
        worktrees::look(cx);
        crate::keys::sync(cx);
        if here && changed {
            notes::focused(cx);
            env::kick(cx);
        }
    });
}

/// Once the line to the server is there.
pub fn online(window: &mut Window, cx: &mut App) {
    let messages = Messages::init(cx);
    let handle = window.window_handle();
    cx.subscribe(&messages, move |messages, event: &MessagesEvent, cx| match event {
        MessagesEvent::Friends => sound::set_quiet(messages.read(cx).dnd()),
        MessagesEvent::Profile(id) => {
            let id = id.clone();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| orbiterm_ui_profile::open_profile(&id, window, cx));
            });
        }
        MessagesEvent::ProfileFrom(id, from) => {
            let (id, from) = (id.clone(), from.to_string());
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| orbiterm_ui_profile::open_profile_from(&id, &from, window, cx));
            });
        }
        _ => {}
    })
    .detach();
    chat_window::start(cx);
    chat_window::set_main(window, cx);
    notes::window::reopen_windows(cx);
    chats::empty_trash(cx);
    moments::init(cx);
    corner::init(cx);
    corner::after_update(cx);
    crate::map::init(cx);
    companion::init(window, cx);
    feed::init(cx);
    start::init(window, cx);
    me::init(cx);
    sharing::init(cx);
    discord::init(cx);
    env::init(!TRIAL, cx);
    env::set_host(Rc::new(ForEnv), cx);
    window::follow_envs(cx);
    let store = roadmap::store(cx);
    cx.spawn(async move |cx| {
        // The app's own start first; then every ten minutes.
        cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
        loop {
            cx.update(|cx| {
                if Online::global(cx).is_some_and(|o| o.read(cx).state.registered == Some(true)) {
                    store.update(cx, |s, cx| s.load(cx));
                }
            });
            cx.background_executor().timer(std::time::Duration::from_secs(600)).await;
        }
    })
    .detach();
    if !TRIAL {
        cx.background_spawn(async {
            savers().auto_start();
            log(aicolors::auto_start());
        })
        .detach();
    }
}
