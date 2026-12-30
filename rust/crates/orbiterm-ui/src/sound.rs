//! The app's sounds. The tones the pages make as they play (sfx.js, app.js) are recorded once into `assets/sounds`, beside the
//! real recordings. The computer's audio is open only while something plays.

use orbiterm_base::prefs;
use parking_lot::Mutex;
use rodio::{Decoder, OutputStreamBuilder, Sink, Source};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

const FILES: &[(&str, &[u8])] = &[
    ("accept", include_bytes!("../assets/sounds/accept.m4a")),
    ("alarm", include_bytes!("../assets/sounds/alarm.m4a")),
    ("attack-alarm", include_bytes!("../assets/sounds/attack-alarm.m4a")),
    ("attack-boom", include_bytes!("../assets/sounds/attack-boom.m4a")),
    ("attack-confirm", include_bytes!("../assets/sounds/attack-confirm.m4a")),
    ("attack-crack", include_bytes!("../assets/sounds/attack-crack.m4a")),
    ("attack-flyby", include_bytes!("../assets/sounds/attack-flyby.m4a")),
    ("attack-hitmark", include_bytes!("../assets/sounds/attack-hitmark.m4a")),
    ("attack-lasers", include_bytes!("../assets/sounds/attack-lasers.m4a")),
    ("attack-launch", include_bytes!("../assets/sounds/attack-launch.m4a")),
    ("attack-rebuild", include_bytes!("../assets/sounds/attack-rebuild.m4a")),
    ("attack-shot", include_bytes!("../assets/sounds/attack-shot.m4a")),
    ("badge-equip", include_bytes!("../assets/sounds/badge-equip.m4a")),
    ("badge-impact", include_bytes!("../assets/sounds/badge-impact.m4a")),
    ("badge-shine", include_bytes!("../assets/sounds/badge-shine.m4a")),
    ("boom", include_bytes!("../assets/sounds/boom.m4a")),
    ("decline", include_bytes!("../assets/sounds/decline.m4a")),
    ("fire", include_bytes!("../assets/sounds/fire.m4a")),
    ("friend", include_bytes!("../assets/sounds/friend.m4a")),
    ("glitch", include_bytes!("../assets/sounds/glitch.m4a")),
    ("hit", include_bytes!("../assets/sounds/hit.m4a")),
    ("levelup", include_bytes!("../assets/sounds/levelup.m4a")),
    ("lockon", include_bytes!("../assets/sounds/lockon.m4a")),
    ("locktick", include_bytes!("../assets/sounds/locktick.m4a")),
    ("message", include_bytes!("../assets/sounds/message.m4a")),
    ("nudge", include_bytes!("../assets/sounds/nudge.m4a")),
    ("online", include_bytes!("../assets/sounds/online.m4a")),
    ("ping-done", include_bytes!("../assets/sounds/ping-done.m4a")),
    ("ping-idle", include_bytes!("../assets/sounds/ping-idle.m4a")),
    ("ping-waiting", include_bytes!("../assets/sounds/ping-waiting.m4a")),
    ("rankup", include_bytes!("../assets/sounds/rankup.m4a")),
    ("request", include_bytes!("../assets/sounds/request.m4a")),
    ("send", include_bytes!("../assets/sounds/send.m4a")),
    ("wait", include_bytes!("../assets/sounds/wait.m4a")),
    ("xp", include_bytes!("../assets/sounds/xp.m4a")),
];

/// The answers to what the user did: do not disturb doesn't silence them.
const YOURS: [&str; 15] = [
    "send", "accept", "decline", "levelup", "rankup", "glitch", "fire", "hit", "boom", "theme-kept", "locktick", "attack-launch",
    "attack-hitmark", "attack-confirm", "nudgeOut",
];

/// How long the computer's audio stays open after the last sound: the next one often follows at once.
const REST: Duration = Duration::from_millis(1500);

struct Play {
    file: &'static [u8],
    volume: f32,
    from: Duration,
}

static PLAYER: Mutex<Option<Sender<Play>>> = Mutex::new(None);
static QUIET: AtomicBool = AtomicBool::new(false);

/// Do not disturb: what comes from others makes no sound.
pub fn set_quiet(on: bool) {
    QUIET.store(on, Ordering::Relaxed);
}

/// Whether the app pings when a chat needs you or finished its turn (the top bar's switch).
pub fn pings() -> bool {
    prefs::bool("soundOn", false)
}

pub fn set_pings(on: bool) {
    prefs::set("soundOn", on);
    if on {
        sample("ping-idle", 1.0, 0.0);
    }
}

/// A chat's news: "done", "waiting" or "idle".
pub fn ping(kind: &str) {
    if pings() {
        sample(&format!("ping-{kind}"), 1.0, 0.0);
    }
}

pub fn play(name: &str) {
    if QUIET.load(Ordering::Relaxed) && !YOURS.contains(&name) {
        return;
    }
    // Two chats writing one file sound as a chat that needs you.
    sample(match name { "clash" => "wait", "nudgeOut" => "nudge", n => n }, 1.0, 0.0);
}

/// Where in a recording its moment is, in seconds: the reveal of a badge starts it that much earlier.
pub fn moment(name: &str) -> f32 {
    match name {
        "badge-impact" => 1.62,
        "badge-shine" => 1.07,
        "badge-equip" => 0.36,
        _ => 0.0,
    }
}

fn decode(file: &'static [u8]) -> Result<Decoder<Cursor<&'static [u8]>>, rodio::decoder::DecoderError> {
    // An .m4a's table of contents is at its end: it is only found when the decoder may look there.
    Decoder::builder().with_data(Cursor::new(file)).with_byte_len(file.len() as u64).with_seekable(true).with_hint("m4a").build()
}

/// Plays a sound at a level, from `from` seconds into it, whatever do not disturb says. A hidden run is silent.
pub fn sample(name: &str, volume: f32, from: f32) {
    if orbiterm_base::paths::hidden() {
        return;
    }
    let Some((_, file)) = FILES.iter().find(|(n, _)| *n == name) else { return };
    let mut play = Play { file, volume, from: Duration::from_secs_f32(from.max(0.0)) };
    let mut player = PLAYER.lock();
    if let Some(tx) = player.as_ref() {
        match tx.send(play) {
            Ok(()) => return,
            Err(back) => play = back.0,
        }
    }
    let (tx, asked) = channel::<Play>();
    let _ = tx.send(play);
    *player = Some(tx);
    let thread = std::thread::Builder::new().name("sounds".into()).spawn(move || {
        let mut out = match OutputStreamBuilder::open_default_stream() {
            Ok(out) => out,
            Err(e) => {
                tracing::warn!("no sound: {e}");
                *PLAYER.lock() = None;
                return;
            }
        };
        out.log_on_drop(false);
        let mut playing: Vec<Sink> = Vec::new();
        let start = |p: Play, playing: &mut Vec<Sink>| match decode(p.file) {
            Ok(sound) => {
                let sink = Sink::connect_new(out.mixer());
                sink.set_volume(p.volume);
                sink.append(sound.skip_duration(p.from));
                playing.push(sink);
            }
            Err(e) => tracing::warn!("a sound can't be read: {e}"),
        };
        loop {
            match asked.recv_timeout(REST) {
                Ok(p) => start(p, &mut playing),
                Err(RecvTimeoutError::Timeout) => {
                    playing.retain(|s| !s.empty());
                    if !playing.is_empty() {
                        continue;
                    }
                    // Held while this thread leaves: a sound asked for in that moment is played by this one or the next.
                    let mut player = PLAYER.lock();
                    match asked.try_recv() {
                        Ok(p) => start(p, &mut playing),
                        Err(_) => {
                            *player = None;
                            return;
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    if thread.is_err() {
        *player = None;
    }
}
