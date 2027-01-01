//! The app's end of the line to Orbiterm's server: what the heartbeat asks this computer (at work or not, with which AIs, the
//! tokens burned), sleep and network, the quit for an update.

use crate::hub::{Hub, HubEvent};
use crate::ui::online::Online;
use crate::{quit, sharing, vendor, window};
use gpui::*;
use orbiterm_base::{layouts, proc, themes};
use orbiterm_cloud::cloud::{Cloud, Host, UsageBatch};
use orbiterm_cloud::social::can;
use orbiterm_cloud::{activity, network};
use orbiterm_usage::token_ledger::{Batch, TokenLedger};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The build's number, from the packaging; 0 in one made by hand, which is never offered an update.
pub fn build() -> u32 {
    option_env!("ORBITERM_BUILD").and_then(|b| b.parse().ok()).unwrap_or(0)
}

/// Rows of usage in one call.
const ROWS: usize = 400;
/// A job counts as work from this share of a core on: a build or tests, not an idle dev server.
const BUSY: f64 = 0.05;

/// What the server's threads ask, as the window's thread last saw it.
struct AppHost {
    ledger: Arc<TokenLedger>,
    /// Batches on their way, until the server has them.
    sent: Mutex<HashMap<String, Batch>>,
    interrupts: AtomicBool,
    live: AtomicBool,
    leave: async_channel::Sender<()>,
}

fn key(b: &UsageBatch) -> String {
    serde_json::to_string(&b.days).unwrap_or_default()
}

impl Host for AppHost {
    fn theme(&self) -> Option<String> {
        Some(themes::chosen().spec.id.clone())
    }

    fn layout(&self) -> Option<Value> {
        Some(layouts::said())
    }

    fn mascot(&self) -> Option<i64> {
        crate::companion::level()
    }

    fn usage_batch(&self, from: Option<&str>) -> Option<UsageBatch> {
        let batch = self.ledger.batch(ROWS, from)?;
        let days = batch.rows.iter().filter_map(|r| serde_json::to_value(r).ok()).collect();
        let out = UsageBatch { source: batch.source.clone(), days };
        *self.sent.lock() = HashMap::from([(key(&out), batch)]);
        Some(out)
    }

    fn usage_sent(&self, batch: &UsageBatch) {
        if let Some(b) = self.sent.lock().remove(&key(batch)) {
            self.ledger.sent(&b);
        }
    }

    fn caps(&self) -> Vec<&'static str> {
        vec![can::NUDGE, can::NUDGE_CHAT, can::ATTACK_SCREEN, can::ATTACK_REVENGE]
    }

    // The releases are the installed app's; a trial beside it isn't replaced by them.
    fn takes_updates(&self) -> bool {
        option_env!("ORBITERM_RELEASE").is_some()
    }

    fn can_restart(&self) -> bool {
        !self.interrupts.load(Ordering::Relaxed)
    }

    fn has_live_sessions(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }

    fn quit_for_update(&self) -> bool {
        self.leave.try_send(()).is_ok()
    }
}

/// Starts the line to the server.
pub fn init(cx: &mut App) {
    let ledger = TokenLedger::new();
    let (leave, asked) = async_channel::bounded(1);
    let host = Arc::new(AppHost { ledger: ledger.clone(), sent: Mutex::default(), interrupts: AtomicBool::new(false), live: AtomicBool::new(false), leave });
    let (cloud, news) = Cloud::new(VERSION, build(), host.clone());
    Online::init(cloud.clone(), news, cx);

    cx.on_system_sleep({
        let cloud = cloud.clone();
        move |_| cloud.sleeping()
    })
    .detach();
    cx.on_system_wake({
        let cloud = cloud.clone();
        move |cx| {
            cloud.woke();
            sharing::back(cx);
        }
    })
    .detach();
    let (up, net) = async_channel::unbounded();
    network::watch({
        let cloud = cloud.clone();
        move |is_up| {
            cloud.network_changed(is_up);
            let _ = up.try_send(is_up);
        }
    });
    cx.spawn(async move |cx| {
        while let Ok(is_up) = net.recv().await {
            cx.update(|cx| sharing::network(is_up, cx));
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while asked.recv().await.is_ok() {
            cx.update(|cx| quit::quit(true, cx));
        }
    })
    .detach();

    let hub = Hub::global(cx);
    cx.subscribe(&hub, |hub, event: &HubEvent, cx| {
        if matches!(event, HubEvent::State) {
            note_work(hub.read(cx));
        }
    })
    .detach();
    // Jobs in the terminals: their use of the processor between two looks. A heartbeat asks about the last five minutes.
    cx.spawn(async move |cx| {
        let mut before: HashMap<proc::Pid, (u64, Instant)> = HashMap::new();
        loop {
            cx.background_executor().timer(Duration::from_secs(15)).await;
            let shells = cx.update(|cx| {
                // An update by itself waits for a job in a terminal, a push or merge under way, and edits of files or envs not saved yet.
                let busy = !window::interrupted(cx).is_empty() || orbiterm_git::model_source::ship().running() || orbiterm_ui_env::dirty(cx) || orbiterm_ui_git::fileedit::dirty(cx);
                host.interrupts.store(busy, Ordering::Relaxed);
                let hub = Hub::global(cx).read(cx);
                let shells = hub.shell_pids();
                // Those in the session host outlive the restart.
                host.live.store(orbiterm_term::session::live().iter().any(|s| !s.in_host()), Ordering::Relaxed);
                // A Claude at work says nothing new while it thinks; it is work all the same.
                note_work(hub);
                shells
            });
            before = cx.background_spawn(async move { look_at_jobs(shells, before) }).await;
        }
    })
    .detach();
    cloud.start();
    ledger.start();
}

pub fn cloud(cx: &App) -> Option<Cloud> {
    Online::global(cx).map(|o| o.read(cx).cloud.clone())
}

/// Whether the quit under way is a forced update's whose hour is over: it asks about nothing.
pub fn overdue(cx: &App) -> bool {
    cloud(cx).is_some_and(|c| c.overdue_forced_update())
}

/// A quit was called off.
pub fn stays(cx: &App) {
    if let Some(cloud) = cloud(cx) {
        cloud.quit_cancelled();
    }
}

fn note_work(hub: &Hub) {
    for b in hub.chats.briefs.values().filter(|b| b.live && b.status == "busy") {
        activity::work();
        let tool = if b.id.starts_with("ai:") { b.name.as_str() } else { "claude" };
        activity::tool_at_work(tool, vendor::genuine(tool, b.pid));
    }
}

fn look_at_jobs(shells: Vec<proc::Pid>, before: HashMap<proc::Pid, (u64, Instant)>) -> HashMap<proc::Pid, (u64, Instant)> {
    let mut now = HashMap::new();
    for shell in shells {
        let jobs = proc::descendants(shell, 8);
        if jobs.is_empty() {
            continue;
        }
        let used: u64 = jobs.iter().filter_map(|p| proc::info(*p)).map(|i| i.cpu_time).sum();
        let at = Instant::now();
        if let Some((was, then)) = before.get(&shell)
            && used.saturating_sub(*was) as f64 >= BUSY * at.duration_since(*then).as_nanos() as f64
        {
            activity::work();
        }
        now.insert(shell, (used, at));
    }
    now
}
