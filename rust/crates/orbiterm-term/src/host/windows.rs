//! Windows' half of the session host: the named pipe only this user can open, the job object each session's programs are
//! in, and the host's own program: a copy of the app's exe in a folder of its own, outside the app's folder, because an
//! update's installer ends whatever runs from there and can't replace an exe that is running.

use super::server::{Conn, Listener};
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::io::RawHandle;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
use windows_sys::Win32::System::IO::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, SetDefaultDllDirectories};
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::*;

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

fn last() -> io::Error {
    io::Error::last_os_error()
}

// ---------- the pipe ----------

/// One end of a pipe opened for overlapped I/O: a read and a write can wait on it at the same time (a handle opened for
/// plain I/O serializes them, and the host's reader would hold up its writer).
pub struct Pipe {
    handle: HANDLE,
    closed: AtomicBool,
}

unsafe impl Send for Pipe {}
unsafe impl Sync for Pipe {}

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

impl Pipe {
    fn io(&self, reading: bool, buf: *mut u8, len: u32) -> io::Result<usize> {
        if self.closed.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        unsafe {
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return Err(last());
            }
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = event;
            let started = if reading { ReadFile(self.handle, buf.cast(), len, null_mut(), &mut ov) } else { WriteFile(self.handle, buf.cast(), len, null_mut(), &mut ov) };
            let mut n = 0u32;
            let result = if started != 0 || GetLastError() == ERROR_IO_PENDING {
                // Cut between the look above and here: `cut` had nothing to cancel yet.
                if self.closed.load(Ordering::SeqCst) {
                    CancelIoEx(self.handle, &ov);
                }
                if GetOverlappedResult(self.handle, &ov, &mut n, 1) != 0 { Ok(n as usize) } else { Err(last()) }
            } else {
                Err(last())
            };
            CloseHandle(event);
            match result {
                // The other end went, or this one was cut: the end of the line, not a failure.
                Err(e) if reading && matches!(e.raw_os_error(), Some(109 | 233 | 995)) => Ok(0),
                other => other,
            }
        }
    }

    /// Cuts what waits on it, now and later.
    pub fn cut(&self) {
        self.closed.store(true, Ordering::SeqCst);
        unsafe { CancelIoEx(self.handle, null()) };
    }
}

struct Half(Arc<Pipe>);

impl Read for Half {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.io(true, buf.as_mut_ptr(), buf.len().min(1 << 20) as u32)
    }
}

impl Write for Half {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.io(false, buf.as_ptr().cast_mut(), buf.len().min(1 << 20) as u32)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn conn(pipe: Pipe) -> Conn {
    let pipe = Arc::new(pipe);
    let cutter = pipe.clone();
    Conn { reader: Box::new(Half(pipe.clone())), writer: Box::new(Half(pipe)), closer: Box::new(move || cutter.cut()) }
}

/// The pipe's path for a host's name.
fn path(name: &str) -> Vec<u16> {
    wide(format!("\\\\.\\pipe\\{name}"))
}

/// The user's own security descriptor for the pipe: nobody else gets in, not even another user of this PC, and it says whose
/// it is (`connect` looks). A host with administrator rights is only for apps that have them too: it would start whatever an
/// ordinary program of the same user asked for with those rights.
struct Private(PSECURITY_DESCRIPTOR);

unsafe impl Send for Private {}

impl Private {
    fn new() -> io::Result<Private> {
        let me = user_sid()?;
        let label = if elevated() { "S:(ML;;NRNW;;;HI)" } else { "" };
        let sddl = wide(format!("O:{me}D:P(A;;GA;;;{me}){label}"));
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) } == 0 {
            return Err(last());
        }
        Ok(Private(sd))
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0) };
    }
}

/// One fact about this process's sign-in, as the structure Windows gives it in.
fn token(class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<u64>> {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(last());
        }
        let mut len = 0u32;
        GetTokenInformation(token, class, null_mut(), 0, &mut len);
        // u64s: the structure inside wants the alignment.
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let got = GetTokenInformation(token, class, buf.as_mut_ptr().cast(), len, &mut len);
        let error = last();
        CloseHandle(token);
        if got == 0 { Err(error) } else { Ok(buf) }
    }
}

fn sid_text(sid: PSID) -> io::Result<String> {
    unsafe {
        let mut text: *mut u16 = null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(last());
        }
        let mut n = 0;
        while *text.add(n) != 0 {
            n += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text.cast());
        Ok(sid)
    }
}

/// This user, by the number no other user of the PC has.
pub fn user_sid() -> io::Result<String> {
    let buf = token(TokenUser)?;
    sid_text(unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid })
}

/// Whether this process has administrator rights.
pub fn elevated() -> bool {
    token(TokenElevation).is_ok_and(|b| unsafe { (*b.as_ptr().cast::<TOKEN_ELEVATION>()).TokenIsElevated != 0 })
}

/// Whether the pipe at the other end of `handle` is this user's.
fn mine(handle: HANDLE) -> io::Result<bool> {
    unsafe {
        let (mut owner, mut sd): (PSID, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
        let error = GetSecurityInfo(handle, SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, &mut owner, null_mut(), null_mut(), null_mut(), &mut sd);
        if error != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        let owner = sid_text(owner);
        LocalFree(sd);
        Ok(owner? == user_sid()?)
    }
}

pub struct PipeListener {
    path: Vec<u16>,
    private: Private,
    /// The end the next app comes in on, when it is there already.
    next: Option<Pipe>,
}

impl PipeListener {
    /// An error when something else holds the name: a program of another user that got there first would be the one apps
    /// talk to.
    pub fn new(name: &str) -> io::Result<PipeListener> {
        let mut listener = PipeListener { path: path(name), private: Private::new()?, next: None };
        listener.next = Some(listener.end(FILE_FLAG_FIRST_PIPE_INSTANCE)?);
        Ok(listener)
    }

    fn end(&self, first: u32) -> io::Result<Pipe> {
        let attributes = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: self.private.0, bInheritHandle: 0 };
        let handle = unsafe {
            CreateNamedPipeW(
                self.path.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | first,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                1 << 16,
                1 << 16,
                0,
                &attributes,
            )
        };
        if handle == INVALID_HANDLE_VALUE { Err(last()) } else { Ok(Pipe { handle, closed: AtomicBool::new(false) }) }
    }
}

impl Listener for PipeListener {
    fn accept(&mut self) -> io::Result<Conn> {
        let pipe = match self.next.take() {
            Some(pipe) => pipe,
            None => self.end(0)?,
        };
        unsafe {
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return Err(last());
            }
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = event;
            let mut n = 0u32;
            let connected = ConnectNamedPipe(pipe.handle, &mut ov) != 0
                || match GetLastError() {
                    ERROR_PIPE_CONNECTED => true,
                    ERROR_IO_PENDING => GetOverlappedResult(pipe.handle, &ov, &mut n, 1) != 0,
                    _ => false,
                };
            let error = last();
            CloseHandle(event);
            if connected { Ok(conn(pipe)) } else { Err(error) }
        }
    }
}

/// The host's pipe, when one is there to open.
pub fn connect(name: &str) -> io::Result<Conn> {
    let path = path(name);
    for _ in 0..10 {
        let handle = unsafe {
            // Identification only: a program that got the name first can't act as this user.
            CreateFileW(path.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_EXISTING, FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, null_mut())
        };
        if handle != INVALID_HANDLE_VALUE {
            let pipe = Pipe { handle, closed: AtomicBool::new(false) };
            // What goes over it is the user's own (the environment of their shells, what they type): never to another user's.
            return if mine(handle)? { Ok(conn(pipe)) } else { Err(io::Error::other("another user's program has the session host's name")) };
        }
        let error = last();
        if error.raw_os_error() != Some(ERROR_PIPE_BUSY as i32) {
            return Err(error);
        }
        // Every instance is serving an app for the moment: the next is made in a blink.
        unsafe { WaitNamedPipeW(path.as_ptr(), 2000) };
    }
    Err(io::ErrorKind::TimedOut.into())
}

// ---------- the job ----------

/// A session's programs: the shell and everything it starts, ended with the job.
pub struct Job(HANDLE);

unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    pub fn holding(process: Option<RawHandle>) -> Option<Job> {
        unsafe {
            let job = CreateJobObjectW(null(), null());
            if job.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast::<c_void>(), std::mem::size_of_val(&info) as u32);
            let process = process.filter(|p| !p.is_null());
            if set == 0 || process.is_none_or(|p| AssignProcessToJobObject(job, p) == 0) {
                CloseHandle(job);
                return None;
            }
            Some(Job(job))
        }
    }

    /// How many of its processes still run.
    pub fn active(&self) -> u32 {
        unsafe {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
            let ok = QueryInformationJobObject(self.0, JobObjectBasicAccountingInformation, (&raw mut info).cast(), std::mem::size_of_val(&info) as u32, null_mut());
            if ok == 0 { 0 } else { info.ActiveProcesses }
        }
    }

    pub fn terminate(&self) {
        unsafe { TerminateJobObject(self.0, 1) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

// ---------- the host's program ----------

/// The folder of the host's programs: its own, so the Electron app's host (another name, another folder) is never in it. Each app's
/// uninstaller removes its own (packaging/windows.ps1 $HostFolder).
fn folder() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| orbiterm_base::paths::home().join("AppData").join("Local"));
    base.join(super::OWN)
}

/// The host's program in its place, held open for reading only: nothing can put another there until it has started.
pub struct Placed {
    pub exe: PathBuf,
    _held: Vec<File>,
}

fn sum(mut file: &File) -> io::Result<[u8; 32]> {
    let mut sum = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        match file.read(&mut buf)? {
            0 => return Ok(sum.finalize().into()),
            n => sum.update(&buf[..n]),
        }
    }
}

/// Opens the file when `wanted` is the sum of what is in it, so that nobody can change or remove it meanwhile.
fn held(path: &Path, wanted: &[u8; 32]) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    let file = File::options().read(true).share_mode(FILE_SHARE_READ).open(path)?;
    if sum(&file)? == *wanted { Ok(file) } else { Err(io::Error::other("the session host's program is not the app's")) }
}

/// This app's exe, copied (with the DLLs beside it) to `folder()/host-<sum>/`, which an update of the app leaves alone: the
/// host runs from the copy, so the app's own exe can be replaced while the sessions go on. What is there already is only
/// used when it is this very program. The copy of another build goes once nothing runs from it any more.
pub fn placed_exe() -> io::Result<Placed> {
    let exe = std::env::current_exe()?;
    let from = exe.parent().unwrap_or(Path::new("."));
    let mut files: Vec<PathBuf> = std::fs::read_dir(from)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll"))).collect();
    files.sort();
    files.push(exe.clone());
    let mut whole = Sha256::new();
    let mut parts = Vec::new();
    for file in &files {
        let (name, sum) = (file.file_name().unwrap_or_default(), sum(&File::open(file)?)?);
        whole.update(name.as_encoded_bytes());
        whole.update(sum);
        parts.push((file, name, sum));
    }
    let own = format!("host-{}", whole.finalize()[..8].iter().map(|b| format!("{b:02x}")).collect::<String>());
    let dir = folder();
    let target = dir.join(&own);
    std::fs::create_dir_all(&target)?;
    let mut placed = Placed { exe: target.join(exe.file_name().unwrap_or_default()), _held: Vec::new() };
    for (file, name, sum) in parts {
        let to = target.join(name);
        let there = held(&to, &sum).or_else(|_| {
            let mut part = name.to_owned();
            part.push(format!(".{}.part", std::process::id()));
            let part = target.join(part);
            let copied = std::fs::copy(file, &part).and_then(|_| std::fs::rename(&part, &to));
            if copied.is_err() {
                let _ = std::fs::remove_file(&part);
            }
            // Another copy of the app may have placed it a moment ago: then it is the same one.
            held(&to, &sum).map_err(|e| copied.err().unwrap_or(e))
        })?;
        placed._held.push(there);
    }
    for old in std::fs::read_dir(&dir)?.flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if name.starts_with("host-") && name != own {
            // The exe goes first: one that runs can't be removed, and then the folder stays whole.
            let exe_in = old.path().join(exe.file_name().unwrap_or_default());
            if !exe_in.exists() || std::fs::remove_file(&exe_in).is_ok() {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
    }
    Ok(placed)
}

/// Starts the host: `exe --session-host <name>`, with none of this app's handles, out of its job when that is allowed (a
/// job that ends with whatever started the app would take the sessions with it), and with no window.
pub fn start_host(placed: &Placed, name: &str) -> io::Result<()> {
    let exe = wide(&placed.exe);
    let line = format!("\"{}\" --session-host {name}", placed.exe.display());
    let dir = wide(placed.exe.parent().unwrap_or(Path::new(".")));
    for flags in [CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW] {
        let mut command = wide(&line);
        unsafe {
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            if CreateProcessW(exe.as_ptr(), command.as_mut_ptr(), null(), null(), 0, flags, null(), dir.as_ptr(), &si, &mut pi) != 0 {
                CloseHandle(pi.hThread);
                CloseHandle(pi.hProcess);
                return Ok(());
            }
        }
    }
    Err(last())
}

/// Only one host takes a name.
pub fn host_start(name: &str) -> bool {
    unsafe {
        let mutex = CreateMutexW(null(), 1, wide(format!("Local\\{name}")).as_ptr());
        // Never closed: it lives as long as the host.
        !mutex.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// For the app as for its host, before anything else runs. Ctrl+C reaches the shells started from here (a process started in
/// a group of its own ignores it, and every shell would inherit that). And a DLL asked for by its bare name (portable-pty
/// looks for a conpty.dll) comes from this program's folder or Windows' own, never from a folder on PATH, which other users
/// of the PC may be able to write to.
pub fn settle() {
    unsafe {
        SetConsoleCtrlHandler(None, 0);
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
    }
}
