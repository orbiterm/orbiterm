//! Reading and writing one env file: what it is encoded in, its rights, and nothing lost when another program writes it too.
use super::*;

/// What the system says of a file, whole or not at all.
pub(super) struct Stat {
    pub(super) size: u64,
    pub(super) mtime: f64,
    pub(super) nlink: u64,
    pub(super) ino: u64,
    pub(super) is_file: bool,
}

impl Stat {
    /// What tells a file changed: "<mtime>-<size>-<id>".
    pub(super) fn sig(&self) -> String {
        format!("{:.9}-{}-{}", self.mtime, self.size, self.ino)
    }
}

#[cfg(unix)]
pub(super) fn stat_of(m: &std::fs::Metadata, _f: Option<&std::fs::File>) -> Stat {
    use std::os::unix::fs::MetadataExt;
    Stat { size: m.len(), mtime: m.mtime() as f64 + m.mtime_nsec() as f64 / 1e9, nlink: m.nlink(), ino: m.ino(), is_file: m.is_file() }
}

#[cfg(windows)]
pub(super) fn stat_of(m: &std::fs::Metadata, f: Option<&std::fs::File>) -> Stat {
    use std::os::windows::fs::MetadataExt;
    // 100 ns ticks since 1601 to seconds since 1970.
    let mtime = m.last_write_time() as f64 / 1e7 - 11_644_473_600.0;
    let (ino, nlink) = f.and_then(win::file_id).unwrap_or((0, 1));
    Stat { size: m.len(), mtime, nlink: nlink as u64, ino, is_file: m.is_file() }
}

/// The file's id and link count by its path (Windows has to open it to ask).
#[cfg(windows)]
pub(super) fn stat_path(path: &str) -> Option<Stat> {
    let f = std::fs::File::open(path).ok()?;
    let m = f.metadata().ok()?;
    Some(stat_of(&m, Some(&f)))
}

#[cfg(unix)]
pub(super) fn stat_path(path: &str) -> Option<Stat> {
    std::fs::metadata(path).ok().map(|m| stat_of(&m, None))
}

#[cfg(windows)]
pub(super) mod win {
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

    /// (file id, number of names) of an open file.
    pub fn file_id(f: &std::fs::File) -> Option<(u64, u32)> {
        use std::os::windows::io::AsRawHandle;
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle belongs to an open `File` and `info` is a plain struct the call fills.
        let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) };
        (ok != 0).then_some((((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64, info.nNumberOfLinks))
    }
}

/// How a file begins: no mark, UTF-8's, or (Windows only) UTF-16's with its byte order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Bom {
    #[default]
    None,
    Utf8,
    U16le,
    U16be,
}

/// `ino`: the file's id; `ours`: it is the very file this app last wrote (an atomic write makes a new one each time).
#[derive(Clone)]
pub struct Content {
    pub text: String,
    pub bom: Bom,
    pub mtime: f64,
    pub ino: u64,
    pub ours: bool,
    /// The file's signature when this was read (`signature`).
    pub sig: String,
}

/// What a write left: the file's date, id and signature, asked of the very file that was written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub mtime: f64,
    pub ino: u64,
    pub sig: String,
}

pub(super) fn wrote() -> &'static parking_lot::Mutex<std::collections::HashMap<String, u64>> {
    static W: OnceLock<parking_lot::Mutex<std::collections::HashMap<String, u64>>> = OnceLock::new();
    W.get_or_init(Default::default)
}

pub(super) fn note_wrote(real: &str, ino: u64) {
    let mut w = wrote().lock();
    if w.len() > 500 {
        w.clear();
    }
    w.insert(real.to_owned(), ino);
}

pub fn read(rel: &str, root: &str) -> Result<Content, Failure> {
    let info = check(rel, root).ok_or(Failure::NotAllowed)?;
    read_file(&info.real)
}

/// Opens without following a link and without blocking (a FIFO swapped in is refused), looks at what it opened, and reads at
/// most 1 MB and a byte.
pub(super) fn read_file(real_path: &str) -> Result<Content, Failure> {
    use std::io::Read;
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NONBLOCK | no_links());
    }
    let f = o.open(real_path).map_err(|_| Failure::Failed)?;
    let m = f.metadata().map_err(|_| Failure::Failed)?;
    let st = stat_of(&m, Some(&f));
    if !st.is_file {
        return Err(Failure::NotAllowed);
    }
    if st.size > MAX_SIZE as u64 {
        return Err(Failure::TooBig);
    }
    let mut data = Vec::new();
    f.take(MAX_SIZE as u64 + 1).read_to_end(&mut data).map_err(|_| Failure::Failed)?;
    if data.len() > MAX_SIZE {
        return Err(Failure::TooBig);
    }
    let (text, bom) = decode_bytes(&data)?;
    let ours = st.ino != 0 && wrote().lock().get(real_path) == Some(&st.ino);
    Ok(Content { text, bom, mtime: st.mtime, ino: st.ino, ours, sig: st.sig() })
}

#[cfg(unix)]
pub(super) fn no_links() -> i32 {
    #[cfg(target_os = "macos")]
    {
        libc::O_NOFOLLOW_ANY
    }
    #[cfg(not(target_os = "macos"))]
    {
        libc::O_NOFOLLOW
    }
}

/// A file's bytes as text: UTF-8 with or without its mark. Windows also takes UTF-16 with a mark (what PowerShell 5.1's `>`
/// writes) and writes it back the way it came; elsewhere that is "not text", as on the Mac.
pub(super) fn decode_bytes(data: &[u8]) -> Result<(String, Bom), Failure> {
    if cfg!(windows) {
        let le = data.len() >= 2 && data[0] == 0xff && data[1] == 0xfe;
        let be = data.len() >= 2 && data[0] == 0xfe && data[1] == 0xff;
        if le || be {
            // UTF-32 LE starts with the same two bytes and then two NULs: not text for this app.
            if le && data.len() >= 4 && data[2] == 0 && data[3] == 0 {
                return Err(Failure::NotText);
            }
            let body = &data[2..];
            if !body.len().is_multiple_of(2) {
                return Err(Failure::NotText);
            }
            let units: Vec<u16> = body.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
            let text = String::from_utf16(&units).map_err(|_| Failure::NotText)?;
            return Ok((text, if le { Bom::U16le } else { Bom::U16be }));
        }
    }
    if data[..data.len().min(8192)].contains(&0) {
        return Err(Failure::NotText);
    }
    let bom = data.starts_with(&[0xEF, 0xBB, 0xBF]);
    let text = std::str::from_utf8(if bom { &data[3..] } else { data }).map_err(|_| Failure::NotText)?;
    Ok((text.to_owned(), if bom { Bom::Utf8 } else { Bom::None }))
}

pub(super) fn encode_text(text: &str, bom: Bom) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 3);
    match bom {
        Bom::U16le => {
            out.extend_from_slice(&[0xff, 0xfe]);
            text.encode_utf16().for_each(|u| out.extend_from_slice(&u.to_le_bytes()));
        }
        Bom::U16be => {
            out.extend_from_slice(&[0xfe, 0xff]);
            text.encode_utf16().for_each(|u| out.extend_from_slice(&u.to_be_bytes()));
        }
        Bom::Utf8 => {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(text.as_bytes());
        }
        Bom::None => out.extend_from_slice(text.as_bytes()),
    }
    out
}

/// When the file last changed (seconds); None when it is gone or not allowed any more.
pub fn modified(rel: &str, root: &str) -> Option<f64> {
    check(rel, root).map(|i| i.mtime)
}

/// What tells a file changed (its date, size and id); None when it is gone or not allowed.
pub fn signature(rel: &str, root: &str) -> Option<String> {
    let info = check(rel, root)?;
    Some(stat_path(&info.real)?.sig())
}

/// What to watch to hear of a change to a file: the file it really is (when it is there), and the folders its name and that
/// file are in. A folder that is gone gives way to the nearest one above it that is there.
pub fn watch_paths(rel: &str, root: &str) -> (Option<PathBuf>, Vec<PathBuf>) {
    let Some(parts) = rel_parts(rel) else { return (None, Vec::new()) };
    let named = parts.iter().fold(PathBuf::from(root), |p, s| p.join(s));
    let mut dirs = Vec::new();
    let mut dir = named.parent();
    while let Some(d) = dir {
        if d.is_dir() {
            dirs.push(d.to_path_buf());
            break;
        }
        dir = d.parent();
    }
    let file = check(rel, root).map(|i| PathBuf::from(i.real));
    if let Some(p) = file.as_deref().and_then(Path::parent)
        && !dirs.iter().any(|d| d == p) {
            dirs.push(p.to_path_buf());
        }
    (file, dirs)
}

/// A new, empty env file for sharing: the same name and place checks as `check`; the parent folder must already exist and be
/// no link (a missing folder is never made). Mode 0600, and an existing name is not touched.
pub fn create(rel: &str, root: &str) -> Result<(), Failure> {
    let real_root = real(root);
    let parts = rel_parts(rel).ok_or(Failure::NotAllowed)?;
    if kind_of(parts[parts.len() - 1]) != Some(Kind::Env) {
        return Err(Failure::NotAllowed);
    }
    if is_shallow(&real_root) && parts.len() > 1 {
        return Err(Failure::NotAllowed);
    }
    if parts.len() - 1 > MAX_DEPTH || parts[..parts.len() - 1].iter().any(|d| hidden_or_skipped(d)) {
        return Err(Failure::NotAllowed);
    }
    let prefix = if Path::new(&real_root).parent().is_none() { real_root.clone() } else { with_sep(&real_root) };
    let parent = if parts.len() == 1 { real_root.clone() } else { format!("{prefix}{}", parts[..parts.len() - 1].join(&SEP.to_string())) };
    let m = std::fs::symlink_metadata(&parent).map_err(|_| Failure::Failed)?;
    if !m.is_dir() || real(&parent) != parent {
        return Err(Failure::Failed);
    }
    let file = Path::new(&parent).join(parts[parts.len() - 1]);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    o.open(&file).map_err(|_| Failure::Failed)?;
    #[cfg(windows)]
    {
        let key = file.to_string_lossy().to_lowercase();
        let mut owned = owned().lock();
        if owned.len() > 500 {
            owned.clear();
        }
        owned.insert(key);
        drop(owned);
        owner_only(&file);
    }
    Ok(())
}

/// Whether the API takes this path in a share (its path rule: at most 5 parts, no hidden or skipped folder, an env name that is
/// no template; `.envrc` is not shared).
pub fn can_share(rel: &str) -> bool {
    if rel.chars().count() > 255 {
        return false;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if !(1..=5).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.chars().count() > 100 || p.contains('\\')) {
        return false;
    }
    if kind_of(parts[parts.len() - 1]) != Some(Kind::Env) {
        return false;
    }
    !parts[..parts.len() - 1].iter().any(|d| hidden_or_skipped(d))
}

#[cfg(unix)]
pub(super) mod unix {
    use super::super::*;
    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;

    fn cstr(s: &std::ffi::OsStr) -> Result<CString, Failure> {
        CString::new(s.as_bytes()).map_err(|_| Failure::Failed)
    }

    fn fd_mtime(st: &libc::stat) -> f64 {
        st.st_mtime as f64 + st.st_mtime_nsec as f64 / 1e9
    }

    pub fn write(text: &str, bom: Bom, rel: &str, root: &str, base: Option<f64>) -> Result<Written, Failure> {
        let info = check(rel, root).ok_or(Failure::NotAllowed)?;
        let data = encode_text(text, bom);
        if data.len() > MAX_SIZE {
            return Err(Failure::TooBig);
        }
        let real = Path::new(&info.real);
        let dir = real.parent().ok_or(Failure::Failed)?;
        let name = real.file_name().ok_or(Failure::Failed)?;
        let cdir = cstr(dir.as_os_str())?;
        let cname = cstr(name)?;
        // The folder's own descriptor: a folder swapped for a link meanwhile changes nothing.
        // SAFETY: plain system calls on C strings that live through the call; every descriptor is closed by its owner.
        let dfd = unsafe { libc::open(cdir.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | no_links()) };
        if dfd < 0 {
            return Err(Failure::Failed);
        }
        let dfd = unsafe { OwnedFd::from_raw_fd(dfd) };
        let d = dfd.as_raw_fd();
        let mut now: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstatat(d, cname.as_ptr(), &mut now, libc::AT_SYMLINK_NOFOLLOW) } != 0 || (now.st_mode & libc::S_IFMT) != libc::S_IFREG {
            return Err(Failure::NotAllowed);
        }
        // A hard-linked file is shared with another name: a write would replace this name only and cut the link.
        if now.st_nlink != 1 {
            return Err(Failure::HardLinked);
        }
        if unsafe { libc::faccessat(d, cname.as_ptr(), libc::W_OK, 0) } != 0 {
            return Err(Failure::ReadOnly);
        }
        if let Some(base) = base
            && (fd_mtime(&now) - base).abs() > 0.0005 {
                return Err(Failure::Conflict);
            }
        let tmp_name = format!(".orbiterm-env-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let ctmp = CString::new(tmp_name).map_err(|_| Failure::Failed)?;
        let fd = unsafe { libc::openat(d, ctmp.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o600 as libc::c_uint) };
        if fd < 0 {
            return Err(Failure::Failed);
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut done = false;
        let result = (|| {
            let src = unsafe { libc::openat(d, cname.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
            if src >= 0 {
                #[cfg(target_os = "macos")]
                // SAFETY: both descriptors are open; it copies extended attributes and the access list only.
                unsafe {
                    libc::fcopyfile(src, fd.as_raw_fd(), std::ptr::null_mut(), libc::COPYFILE_XATTR | libc::COPYFILE_ACL);
                }
                unsafe { libc::close(src) };
            }
            let raw = fd.as_raw_fd();
            unsafe { libc::fchown(raw, now.st_uid, now.st_gid) };
            if unsafe { libc::fchmod(raw, now.st_mode & 0o7777) } != 0 {
                return Err(Failure::Failed);
            }
            let mut offset = 0usize;
            while offset < data.len() {
                let n = unsafe { libc::write(raw, data[offset..].as_ptr().cast(), data.len() - offset) };
                if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                if n <= 0 {
                    return Err(Failure::Failed);
                }
                offset += n as usize;
            }
            if unsafe { libc::fsync(raw) } != 0 {
                return Err(Failure::Failed);
            }
            Ok(())
        })();
        // Looked at once more right before the swap: another program may have written the file while the copy was made. This
        // app's own writes (a save, a friend's change) go one at a time here.
        static GATE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
        let _gate = GATE.lock();
        let result = result.and_then(|()| {
            let mut again: libc::stat = unsafe { std::mem::zeroed() };
            if unsafe { libc::fstatat(d, cname.as_ptr(), &mut again, libc::AT_SYMLINK_NOFOLLOW) } != 0
                || again.st_ino != now.st_ino
                || again.st_size != now.st_size
                || fd_mtime(&again) != fd_mtime(&now)
            {
                return Err(Failure::Conflict);
            }
            Ok(())
        });
        let result = result.and_then(|()| {
            if unsafe { libc::renameat(d, ctmp.as_ptr(), d, cname.as_ptr()) } != 0 { Err(Failure::Failed) } else { Ok(()) }
        });
        if result.is_ok() {
            done = true;
        }
        if !done {
            unsafe { libc::unlinkat(d, ctmp.as_ptr(), 0) };
        }
        result?;
        // Asked of the file written here, not of the name: another program may have put its own there already.
        let file = std::fs::File::from(fd);
        let st = file.metadata().map(|m| stat_of(&m, None)).map_err(|_| Failure::Failed)?;
        note_wrote(&info.real, st.ino);
        Ok(Written { mtime: st.mtime, ino: st.ino, sig: st.sig() })
    }
}

#[cfg(windows)]
pub(super) fn owned() -> &'static parking_lot::Mutex<HashSet<String>> {
    static O: OnceLock<parking_lot::Mutex<HashSet<String>>> = OnceLock::new();
    O.get_or_init(Default::default)
}

/// Windows' 0600: no inherited entries, full control for the account, SYSTEM and Administrators only (well-known SIDs, so any
/// language works). Best effort: a failure never fails the write and never says a path or a value.
#[cfg(windows)]
pub(super) fn owner_only(file: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static SID: OnceLock<Option<String>> = OnceLock::new();
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let sys = |n: &str| Path::new(&root).join("System32").join(n);
    let sid = SID.get_or_init(|| {
        let out = Command::new(sys("whoami.exe")).args(["/user", "/fo", "csv", "/nh"]).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).into_owned();
        let start = s.find("S-1-5-")?;
        let end = s[start..].find('"').map_or(s.len(), |e| start + e);
        Some(s[start..end].to_owned())
    });
    let Some(sid) = sid else { return false };
    Command::new(sys("icacls.exe"))
        .arg(file)
        .args(["/inheritance:r", "/grant:r", &format!("*{sid}:F"), "*S-1-5-18:F", "*S-1-5-32-544:F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

/// Windows: the new text goes into a new file beside the file, flushed, and Windows' ReplaceFileW puts it in the file's place,
/// keeping the file's access list and attributes (the Mac's fcopyfile). A read-only or hard-linked file is refused, and so is
/// one the account's permissions don't let it change (`Denied`, told apart from a file another program holds: `Busy`).
#[cfg(windows)]
pub(super) fn write_windows(text: &str, bom: Bom, rel: &str, root: &str, base: Option<f64>) -> Result<Written, Failure> {
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    // The saves go one at a time: the date check and the replace of one can't run between those of another (the Mac's
    // writes all run on its main thread).
    static GATE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _gate = GATE.lock();
    let info = check(rel, root).ok_or(Failure::NotAllowed)?;
    let key = info.real.to_lowercase();
    let data = encode_text(text, bom);
    if data.len() > MAX_SIZE {
        return Err(Failure::TooBig);
    }
    let m = std::fs::symlink_metadata(&info.real).map_err(|_| Failure::NotAllowed)?;
    if !m.is_file() {
        return Err(Failure::NotAllowed);
    }
    // A hard-linked file is shared with another name: a write would replace this name only and cut the link.
    if info.nlink > 1 {
        return Err(Failure::HardLinked);
    }
    if m.permissions().readonly() {
        return Err(Failure::ReadOnly);
    }
    // Opened for writing with every kind of sharing allowed: only the file's permissions can refuse it, or a program holding
    // it without sharing (a sharing violation). Nothing is written here.
    if let Err(e) = std::fs::OpenOptions::new().read(true).write(true).open(&info.real) {
        return Err(match e.raw_os_error() {
            Some(32) => Failure::Busy,
            Some(5) => Failure::Denied,
            _ => Failure::Failed,
        });
    }
    if base.is_some_and(|base| (info.mtime - base).abs() > 0.0005) {
        return Err(Failure::Conflict);
    }
    let real = Path::new(&info.real);
    let tmp = real.with_file_name(format!("{}.orbiterm-{}", real.file_name().unwrap_or_default().to_string_lossy(), &uuid::Uuid::new_v4().simple().to_string()[..8]));
    // A folder on the way swapped for a link or a junction since the check is refused right before the replace.
    let parent = real.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let still = || if self::real(&parent) == parent { Ok(()) } else { Err(Failure::NotAllowed) };
    still()?;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|_| Failure::Failed)?;
    let wrote_ok = f.write_all(&data).and_then(|()| f.sync_all());
    drop(f);
    if wrote_ok.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(Failure::Failed);
    }
    // Looked at once more right before the swap: another program may have written the file while the copy was made.
    let same = || match stat_path(&info.real) {
        Some(s) if s.size == info.size && s.mtime == info.mtime => Ok(()),
        _ => Err(Failure::Conflict),
    };
    if let Err(e) = still().and_then(|()| same()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(std::iter::once(0)).collect() };
    let (to, from) = (wide(real), wide(&tmp));
    // SAFETY: both are NUL-ended wide strings that live through the call; the other arguments are optional and null.
    let ok = unsafe { ReplaceFileW(to.as_ptr(), from.as_ptr(), std::ptr::null(), 0, std::ptr::null(), std::ptr::null()) };
    if ok == 0 {
        let code = std::io::Error::last_os_error().raw_os_error();
        let _ = std::fs::remove_file(&tmp);
        return Err(match code {
            Some(32) => Failure::Busy,
            Some(5) => Failure::Denied,
            _ => Failure::Failed,
        });
    }
    if owned().lock().contains(&key) {
        owner_only(real);
    }
    let Some(st) = stat_path(&info.real) else { return Ok(Written::default()) };
    note_wrote(&info.real, st.ino);
    Ok(Written { mtime: st.mtime, ino: st.ino, sig: st.sig() })
}

/// Writes the file whole and atomically: a new file next to it, the same permissions, owner, attributes and access list,
/// fsynced, then renamed over it. `base` is the mtime the text was read at: a file changed since is a conflict (None forces).
/// A link inside the folder is written through to the file it points at. A read-only file is refused.
pub fn write(text: &str, bom: Bom, rel: &str, root: &str, base: Option<f64>) -> Result<Written, Failure> {
    #[cfg(unix)]
    {
        unix::write(text, bom, rel, root, base)
    }
    #[cfg(windows)]
    {
        write_windows(text, bom, rel, root, base)
    }
}

impl fmt::Debug for Content {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Content").field("bytes", &self.text.len()).finish()
    }
}
