//! Orbiterm's server for the screens: who is signed in, what the live line says, and calls that answer on the window's thread.

use gpui::*;
use orbiterm_cloud::client::{ApiError, ApiResult, Client};
use orbiterm_cloud::cloud::{Cloud, CloudEvent, State};
use serde_json::Value;

pub enum OnlineEvent {
    /// Signed in or out, renamed, XP, the link up or down, an update: read `Online::state`.
    State,
    /// Something happened on the live line (a message, a friend, a note…), as the server sent it.
    Live(Value),
    UpdateReady { version: String, forced: bool },
    /// A forced update restarts the app at this time (milliseconds) at the soonest.
    ForceWarning { version: String, at_ms: f64 },
    /// That restart isn't coming any more.
    ForceOver,
}

pub struct Online {
    pub cloud: Cloud,
    pub state: State,
}

struct Current(Entity<Online>);
impl Global for Current {}

impl EventEmitter<OnlineEvent> for Online {}

impl Online {
    /// Takes the app's line to the server. The caller starts it (`Cloud::start`); a program that only draws doesn't.
    pub fn init(cloud: Cloud, news: async_channel::Receiver<CloudEvent>, cx: &mut App) {
        let state = cloud.state();
        let online = cx.new(|cx| {
            cx.spawn(async move |this: WeakEntity<Online>, cx| {
                while let Ok(event) = news.recv().await {
                    if this.update(cx, |online, cx| online.take(event, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
            Online { cloud, state }
        });
        cx.set_global(Current(online));
    }

    /// None in a program without a server (a picture of one screen).
    pub fn global(cx: &App) -> Option<Entity<Online>> {
        Some(cx.try_global::<Current>()?.0.clone())
    }

    /// The app this one replaces runs beside it, and says and sounds all of it already.
    pub fn beside(cx: &App) -> bool {
        Online::global(cx).is_some_and(|o| o.read(cx).state.beside)
    }

    fn take(&mut self, event: CloudEvent, cx: &mut Context<Self>) {
        let event = match event {
            CloudEvent::State => {
                self.state = self.cloud.state();
                cx.notify();
                OnlineEvent::State
            }
            CloudEvent::Live(v) => OnlineEvent::Live(v),
            CloudEvent::UpdateReady { version, forced } => OnlineEvent::UpdateReady { version, forced },
            CloudEvent::ForceWarning { version, at_ms } => OnlineEvent::ForceWarning { version, at_ms },
            CloudEvent::ForceOver => OnlineEvent::ForceOver,
        };
        cx.emit(event);
    }
}

/// Asks the server in the background: `ask` runs on a thread, the answer comes back to await in `cx.spawn`. Offline when the
/// program has no server.
pub fn ask<T: Send + 'static>(cx: &App, ask: impl FnOnce(&Client) -> ApiResult<T> + Send + 'static) -> Task<ApiResult<T>> {
    let client = Online::global(cx).map(|o| o.read(cx).cloud.client().clone());
    cx.background_spawn(async move {
        match client {
            Some(client) => ask(&client),
            None => Err(ApiError::offline()),
        }
    })
}
