//! The Windows named pipe between the bridge and the app (mcpbridge.cs): only this user can open it, nobody over the network, and
//! no other program can hold its name before the app without the bridge noticing.

use std::ffi::c_void;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::Duration;
use windows_sys::core::PWSTR;
use windows_sys::Win32::Foundation::{
    LocalFree, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, PeekNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, OpenProcess, OpenProcessToken, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn owned(h: HANDLE) -> Result<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(Error::last_os_error());
    }
    // SAFETY: a handle just made, and nobody else's.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}

fn is(e: &Error, code: u32) -> bool {
    e.raw_os_error() == Some(code as i32)
}

fn event() -> Result<OwnedHandle> {
    // SAFETY: no pointer is passed.
    owned(unsafe { CreateEventW(null(), 1, 0, null()) })
}

/// The user a process runs as, as a SID in text.
fn sid_of(process: HANDLE) -> Result<String> {
    // SAFETY: every out-pointer is a local that outlives its call; the buffer is as big as it was asked to be, and aligned for TOKEN_USER.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(Error::last_os_error());
        }
        let token = owned(token)?;
        let mut need = 0u32;
        GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut need);
        let mut buf = vec![0u64; (need as usize).div_ceil(8).max(1)];
        if GetTokenInformation(token.as_raw_handle(), TokenUser, buf.as_mut_ptr().cast(), need, &mut need) == 0 {
            return Err(Error::last_os_error());
        }
        let sid = (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut text: PWSTR = null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(Error::last_os_error());
        }
        let len = (0..).take_while(|i| *text.add(*i) != 0).count();
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        Ok(out)
    }
}

pub fn my_sid() -> Result<String> {
    // SAFETY: the pseudo handle needs no closing.
    sid_of(unsafe { GetCurrentProcess() })
}

/// "Only this user", as the pipe takes it.
struct OnlyMe(PSECURITY_DESCRIPTOR);

// SAFETY: a block of memory that nothing changes after it was made.
unsafe impl Send for OnlyMe {}

impl OnlyMe {
    fn new() -> Result<Self> {
        let text = wide(&format!("D:P(A;;GA;;;{})", my_sid()?));
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: `text` ends in a zero; `sd` is filled by the call and freed on drop.
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()) } == 0 {
            return Err(Error::last_os_error());
        }
        Ok(Self(sd))
    }
}

impl Drop for OnlyMe {
    fn drop(&mut self) {
        // SAFETY: made by ConvertStringSecurityDescriptorToSecurityDescriptorW, which says to free it so.
        unsafe { LocalFree(self.0.cast()) };
    }
}

/// One end of the pipe; a read or write that takes longer than `limit` fails.
pub struct Pipe {
    handle: OwnedHandle,
    pub limit: Duration,
}

impl Pipe {
    /// Runs one overlapped call and waits for it. `start` answers what the call answered.
    fn io(&self, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> Result<usize> {
        let done = event()?;
        // SAFETY: plain data, all zero is its empty form.
        let mut o: OVERLAPPED = unsafe { std::mem::zeroed() };
        o.hEvent = done.as_raw_handle();
        let h = self.handle.as_raw_handle();
        if start(h, &mut o) == 0 {
            let e = Error::last_os_error();
            if !is(&e, ERROR_IO_PENDING) {
                return Err(e);
            }
        }
        let mut n = 0u32;
        // SAFETY: `o` and the caller's buffer stay where they are until the call is over: a late one is cancelled and waited for.
        unsafe {
            let late = WaitForSingleObject(done.as_raw_handle(), u32::try_from(self.limit.as_millis()).unwrap_or(INFINITE - 1)) != WAIT_OBJECT_0;
            if late {
                CancelIoEx(h, &o);
            }
            if GetOverlappedResult(h, &o, &mut n, 1) == 0 {
                return Err(if late { ErrorKind::TimedOut.into() } else { Error::last_os_error() });
            }
        }
        Ok(n as usize)
    }

    /// The process at the other end (the server's side), 0 when Windows doesn't say.
    pub fn client_pid(&self) -> i32 {
        let mut pid = 0u32;
        // SAFETY: `pid` is valid for the call.
        if unsafe { GetNamedPipeClientProcessId(self.handle.as_raw_handle(), &mut pid) } == 0 { 0 } else { pid as i32 }
    }

    /// Whether the other end is still there, for while an answer is worked on.
    pub fn watch(&self) -> impl Fn() -> bool + use<> {
        let handle = self.handle.try_clone();
        move || {
            // SAFETY: only asks for the state: no buffer and no counter is passed.
            handle.as_ref().is_ok_and(|h| unsafe { PeekNamedPipe(h.as_raw_handle(), null_mut(), 0, null_mut(), null_mut(), null_mut()) } != 0)
        }
    }

    /// What ends the read or write that is under way.
    pub fn hang_up(&self) -> Result<impl Fn() + Send + use<>> {
        let handle = self.handle.try_clone()?;
        Ok(move || {
            // SAFETY: no OVERLAPPED is passed: every call under way on this pipe is meant, and `io` waits each out.
            unsafe { CancelIoEx(handle.as_raw_handle(), null()) };
        })
    }

    /// Waits until the other end has read the answer and gone (closing first would throw away what it hasn't read).
    pub fn finish(mut self) {
        self.limit = Duration::from_secs(10);
        let mut b = [0u8; 16];
        while matches!(self.read(&mut b), Ok(n) if n > 0) {}
    }
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `buf` outlives the call, which `io` waits out.
        match self.io(|h, o| unsafe { ReadFile(h, buf.as_mut_ptr(), len, null_mut(), o) }) {
            Err(e) if is(&e, ERROR_BROKEN_PIPE) || is(&e, ERROR_PIPE_NOT_CONNECTED) => Ok(0),
            r => r,
        }
    }
}

impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: as in `read`.
        self.io(|h, o| unsafe { WriteFile(h, buf.as_ptr(), len, null_mut(), o) })
    }

    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

/// The app's end: takes one caller after the other.
pub struct Listener {
    name: Vec<u16>,
    only_me: OnlyMe,
    next: OwnedHandle,
    stop: Arc<OwnedHandle>,
}

impl Listener {
    /// Fails when another program (another copy of this build) has the pipe.
    pub fn bind(name: &str) -> Result<Self> {
        let (name, only_me) = (wide(name), OnlyMe::new()?);
        let next = Self::instance(&name, &only_me, true)?;
        Ok(Self { name, only_me, next, stop: Arc::new(event()?) })
    }

    fn instance(name: &[u16], only_me: &OnlyMe, first: bool) -> Result<OwnedHandle> {
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: only_me.0.cast::<c_void>(), bInheritHandle: 0 };
        let open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: `name` ends in a zero, `sa` and the descriptor in it outlive the call.
        owned(unsafe { CreateNamedPipeW(name.as_ptr(), open, mode, PIPE_UNLIMITED_INSTANCES, 1 << 16, 1 << 16, 0, &sa) })
    }

    /// What ends `accept` for good.
    pub fn stopper(&self) -> impl Fn() + Send + Sync + use<> {
        let stop = Arc::clone(&self.stop);
        move || {
            // SAFETY: the event is held by `stop`.
            unsafe { SetEvent(stop.as_raw_handle()) };
        }
    }

    /// The next caller; None once stopped.
    pub fn accept(&mut self) -> Result<Option<Pipe>> {
        let done = event()?;
        // SAFETY: plain data, all zero is its empty form.
        let mut o: OVERLAPPED = unsafe { std::mem::zeroed() };
        o.hEvent = done.as_raw_handle();
        let h = self.next.as_raw_handle();
        // SAFETY: `o` stays where it is until the call is over: it is waited for, or cancelled and waited for.
        let came = unsafe {
            if ConnectNamedPipe(h, &mut o) != 0 {
                Ok(())
            } else {
                match Error::last_os_error() {
                    e if is(&e, ERROR_PIPE_CONNECTED) => Ok(()),
                    e if is(&e, ERROR_IO_PENDING) => {
                        let both = [done.as_raw_handle(), self.stop.as_raw_handle()];
                        let stopped = WaitForMultipleObjects(2, both.as_ptr(), 0, INFINITE) != WAIT_OBJECT_0;
                        if stopped {
                            CancelIoEx(h, &o);
                        }
                        let mut n = 0u32;
                        let ok = GetOverlappedResult(h, &o, &mut n, 1) != 0;
                        if stopped {
                            return Ok(None);
                        }
                        if ok { Ok(()) } else { Err(Error::last_os_error()) }
                    }
                    e => Err(e),
                }
            }
        };
        // SAFETY: the event is held by `self`.
        if unsafe { WaitForSingleObject(self.stop.as_raw_handle(), 0) } == WAIT_OBJECT_0 {
            return Ok(None);
        }
        // The next instance before this caller is served: the name is never free meanwhile.
        let next = Self::instance(&self.name, &self.only_me, false)?;
        let handle = std::mem::replace(&mut self.next, next);
        came.map(|()| Some(Pipe { handle, limit: Duration::from_secs(5) }))
    }
}

pub enum Opened {
    Pipe(Pipe),
    /// Nobody has the pipe.
    Closed,
    /// Somebody has it, and it isn't this app.
    NotOurs,
}

/// The bridge's end. The program that holds the pipe must be this one (the same file), run by the same user: another one is told
/// nothing, the token above all.
pub fn open(name: &str) -> Result<Opened> {
    let name = wide(name);
    let mut tries = 0;
    let handle = loop {
        // SAFETY: `name` ends in a zero. (At this level the other end may see who calls, and can't act as them.)
        let h = unsafe {
            CreateFileW(name.as_ptr(), GENERIC_READ | GENERIC_WRITE, 0, null(), OPEN_EXISTING, FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, null_mut())
        };
        match owned(h) {
            Ok(h) => break h,
            Err(e) if is(&e, ERROR_PIPE_BUSY) && tries < 5 => {
                tries += 1;
                // SAFETY: as above.
                unsafe { WaitNamedPipeW(name.as_ptr(), 2000) };
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Opened::Closed),
            Err(e) => return Err(e),
        }
    };
    Ok(if ours(&handle)? { Opened::Pipe(Pipe { handle, limit: Duration::from_secs(40) }) } else { Opened::NotOurs })
}

fn ours(pipe: &OwnedHandle) -> Result<bool> {
    let mut pid = 0u32;
    // SAFETY: `pid` is valid for the call; the process handle is closed by its owner.
    let process = unsafe {
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return Err(Error::last_os_error());
        }
        match owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)) {
            Ok(p) => p,
            Err(_) => return Ok(false),
        }
    };
    let same_user = sid_of(process.as_raw_handle()).is_ok_and(|s| my_sid().is_ok_and(|me| me == s));
    let file = |p: Option<String>| p.and_then(|p| std::fs::canonicalize(p).ok());
    let (theirs, mine) = (file(orbiterm_base::proc::path(pid as i32)), std::env::current_exe().ok().and_then(|p| std::fs::canonicalize(p).ok()));
    Ok(same_user && theirs.is_some() && theirs == mine)
}
