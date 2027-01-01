//! A chat's name written into its Claude transcript, on one thread of its own: the writes land one after another in the order
//! asked, and neither the window nor the engine waits for the file.

use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

enum Job {
    Line { path: String, line: String, keep_time: bool },
    /// Answered once everything queued before it is written.
    Flush(Sender<()>),
}

static QUEUE: OnceLock<Sender<Job>> = OnceLock::new();

fn queue() -> &'static Sender<Job> {
    QUEUE.get_or_init(|| {
        let (tx, jobs) = channel();
        let work = move || {
            for job in jobs {
                match job {
                    Job::Line { path, line, keep_time } => {
                        if let Err(e) = append(&path, &line, keep_time) {
                            tracing::warn!("a chat's name did not get into its transcript: {e}");
                        }
                    }
                    Job::Flush(done) => _ = done.send(()),
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("chat-names".into()).spawn(work) {
            tracing::warn!("no thread to write chat names: {e}");
        }
        tx
    })
}

/// Queues Claude's own custom-title line, its keys in its order.
pub(super) fn append_title(path: &str, id: &str, title: &str, keep_time: bool) {
    let line = format!("{{\"type\":\"custom-title\",\"customTitle\":{},\"sessionId\":{}}}\n", Value::from(title), Value::from(id));
    _ = queue().send(Job::Line { path: path.to_owned(), line, keep_time });
}

/// Returns once the queued lines are written, or after two seconds.
pub(super) fn flush() {
    let Some(queue) = QUEUE.get() else { return };
    let (tx, done) = channel();
    if queue.send(Job::Flush(tx)).is_ok() {
        _ = done.recv_timeout(Duration::from_secs(2));
    }
}

/// One whole line onto the end of a transcript, in a single append write as Claude makes its own, so neither lands inside the
/// other's. The file is never created: a deleted chat stays deleted. A last line with no newline yet (Claude mid-write, or cut
/// off) gets a moment to end, then is closed off first, as Claude does, so ours doesn't run on from it. `keep_time`: the
/// file's last change stays as it was.
fn append(path: &str, line: &str, keep_time: bool) -> std::io::Result<()> {
    let mut file = OpenOptions::new().read(true).append(true).open(path)?;
    let mut whole = ends_line(&mut file)?;
    for _ in 0..3 {
        if whole {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        whole = ends_line(&mut file)?;
    }
    let bytes = if whole { line.to_owned() } else { format!("\n{line}") };
    let time = keep_time.then(|| file.metadata().and_then(|m| m.modified()).ok()).flatten();
    // Not `write_all`, which would go on with a second write after a short one.
    let written = file.write(bytes.as_bytes())?;
    if written < bytes.len() {
        return Err(std::io::ErrorKind::WriteZero.into());
    }
    if let Some(time) = time
        && let Err(e) = file.set_modified(time)
    {
        tracing::warn!("a renamed chat's time was not put back: {e}");
    }
    Ok(())
}

/// Whether the file is empty or ends with a newline.
fn ends_line(file: &mut File) -> std::io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(true);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0u8];
    file.read_exact(&mut last)?;
    Ok(last[0] == b'\n')
}
