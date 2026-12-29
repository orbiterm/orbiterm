use super::{Info, Pid, Seen};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, STILL_ACTIVE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_BASIC_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_READ, QueryFullProcessImageNameW, TerminateProcess,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn open(pid: Pid, access: u32) -> Option<Handle> {
    let h = unsafe { OpenProcess(access, 0, pid as u32) };
    (!h.is_null()).then_some(Handle(h))
}

fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

/// Every process: its number, its parent's and the name of its file.
fn table() -> Vec<(Pid, Pid, String)> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let snap = Handle(snap);
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap.0, &mut e);
        while more != 0 {
            out.push((e.th32ProcessID as Pid, e.th32ParentProcessID as Pid, wide(&e.szExeFile)));
            more = Process32NextW(snap.0, &mut e);
        }
    }
    out
}

fn ticks(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

/// When it started (microseconds since 1970) and the CPU time it used (nanoseconds).
fn times(h: &Handle) -> Option<(u64, u64)> {
    unsafe {
        let (mut created, mut exited, mut kernel, mut user) = (zeroed(), zeroed(), zeroed(), zeroed());
        if GetProcessTimes(h.0, &mut created, &mut exited, &mut kernel, &mut user) == 0 {
            return None;
        }
        // File times are 100 ns steps since 1601.
        let started = ticks(created).saturating_sub(116_444_736_000_000_000) / 10;
        Some((started, (ticks(kernel) + ticks(user)) * 100))
    }
}

/// Whether it ended: one stays there, with its number, for as long as another program holds a handle to it.
fn exited(h: &Handle) -> bool {
    let mut code = 0;
    unsafe { GetExitCodeProcess(h.0, &mut code) != 0 && code != STILL_ACTIVE as u32 }
}

fn basic(h: &Handle) -> Option<PROCESS_BASIC_INFORMATION> {
    unsafe {
        let mut b: PROCESS_BASIC_INFORMATION = zeroed();
        let size = size_of::<PROCESS_BASIC_INFORMATION>() as u32;
        (NtQueryInformationProcess(h.0, ProcessBasicInformation, (&raw mut b).cast(), size, std::ptr::null_mut()) >= 0).then_some(b)
    }
}

fn session(pid: u32) -> Option<u32> {
    let mut s = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut s) } != 0).then_some(s)
}

pub fn info(pid: Pid) -> Option<Info> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).filter(|h| !exited(h))?;
    let (started, cpu_time) = times(&h)?;
    let mut mem: PROCESS_MEMORY_COUNTERS = unsafe { zeroed() };
    unsafe { GetProcessMemoryInfo(h.0, &mut mem, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) };
    let ppid = basic(&h)?.InheritedFromUniqueProcessId as Pid;
    // Ours: one this user may end, in the same sign-in.
    let mine = session(pid as u32) == session(unsafe { GetCurrentProcessId() }) && open(pid, PROCESS_TERMINATE).is_some();
    // A parent's number can belong to a later process by now: one that started after this one isn't its parent.
    let ppid = if open(ppid, PROCESS_QUERY_LIMITED_INFORMATION).and_then(|p| times(&p)).is_some_and(|(at, _)| at > started) { 0 } else { ppid };
    Some(Info { ppid, tty: None, cpu_time, rss: mem.WorkingSetSize as u64, mine, started })
}

pub fn parent(pid: Pid) -> Option<Pid> {
    info(pid).map(|i| i.ppid)
}

pub fn all() -> Vec<Pid> {
    table().into_iter().map(|p| p.0).filter(|p| *p > 4).collect()
}

pub fn children(pid: Pid) -> Vec<Pid> {
    descendants(pid, 1)
}

/// Everything under `pid`, down to `depth` levels, never itself. The list of all processes is read once for all levels.
pub fn descendants(pid: Pid, depth: usize) -> Vec<Pid> {
    let started = |pid: Pid| open(pid, PROCESS_QUERY_LIMITED_INFORMATION).and_then(|h| times(&h)).map(|t| t.0);
    let Some(first) = started(pid) else { return Vec::new() };
    let all = table();
    let mut found: Vec<Pid> = Vec::new();
    let mut level = vec![(pid, first)];
    for _ in 0..depth {
        let mut next = Vec::new();
        for (parent, since) in &level {
            for p in all.iter().filter(|p| p.1 == *parent && p.0 != pid) {
                // A parent's number can belong to a later process by now.
                if let Some(at) = started(p.0).filter(|at| at >= since && !found.contains(&p.0)) {
                    found.push(p.0);
                    next.push((p.0, at));
                }
            }
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    found
}

/// What runs in front in a shell, or the shell itself. Windows doesn't say: from the shell down it is the newest program at each
/// level, through the shells and launchers a program is started by (claude.cmd runs cmd.exe, which runs Node).
pub fn foreground_group(shell: Pid) -> Option<Pid> {
    let base = |pid: Pid| name(pid).map(|n| n.to_lowercase().trim_end_matches(".exe").to_owned()).unwrap_or_default();
    let newest = |pid: Pid| {
        let mut all: Vec<(u64, Pid)> = children(pid).into_iter().filter(|p| !["conhost", "openconsole"].contains(&base(*p).as_str())).filter_map(|p| Some((info(p)?.started, p))).collect();
        all.sort_unstable();
        all.last().map(|p| p.1)
    };
    info(shell)?;
    let mut front = shell;
    for _ in 0..6 {
        let Some(next) = newest(front) else { break };
        front = next;
        let own = base(next);
        // A program that starts itself again by its own name is passed through as a shell is.
        let launcher = ["cmd", "pwsh", "powershell", "bash", "sh", "zsh", "wsl"].contains(&own.as_str()) || newest(next).is_some_and(|p| base(p) == own);
        if !launcher {
            break;
        }
    }
    Some(front)
}

/// The TCP ports `pid` listens on.
pub fn listening_ports(pid: Pid) -> Vec<u16> {
    fn rows<T: Copy>(family: u32) -> Vec<T> {
        unsafe {
            let mut size = 0u32;
            GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, family, TCP_TABLE_OWNER_PID_LISTENER, 0);
            let mut buf = vec![0u64; size as usize / 8 + 64];
            size = (buf.len() * 8) as u32;
            if GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut size, 0, family, TCP_TABLE_OWNER_PID_LISTENER, 0) != 0 {
                return Vec::new();
            }
            let base = buf.as_ptr().cast::<u8>();
            let count = *base.cast::<u32>() as usize;
            let first = base.add(size_of::<u32>().next_multiple_of(align_of::<T>())).cast::<T>();
            (0..count).map(|i| first.add(i).read_unaligned()).collect()
        }
    }
    let port = |p: u32| u16::from_be(p as u16);
    let mut ports: Vec<u16> = rows::<MIB_TCPROW_OWNER_PID>(u32::from(AF_INET)).iter().filter(|r| r.dwOwningPid == pid as u32).map(|r| port(r.dwLocalPort)).collect();
    ports.extend(rows::<MIB_TCP6ROW_OWNER_PID>(u32::from(AF_INET6)).iter().filter(|r| r.dwOwningPid == pid as u32).map(|r| port(r.dwLocalPort)));
    ports.sort_unstable();
    ports.dedup();
    ports
}

/// The memory only this process holds, in bytes.
pub fn footprint(pid: Pid) -> Option<u64> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    unsafe {
        let mut mem: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        (GetProcessMemoryInfo(h.0, (&raw mut mem).cast(), size) != 0).then_some(mem.PrivateUsage as u64)
    }
}

/// The file's name without ".exe".
pub fn name(pid: Pid) -> Option<String> {
    let path = path(pid)?;
    let file = path.rsplit('\\').next()?;
    Some(file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file).to_owned())
}

pub fn path(pid: Pid) -> Option<String> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    (unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) } != 0).then(|| wide(&buf[..len as usize]))
}

fn read<T: Copy>(h: &Handle, at: usize) -> Option<T> {
    unsafe {
        let mut out: T = zeroed();
        let mut got = 0usize;
        (ReadProcessMemory(h.0, at as *const c_void, (&raw mut out).cast(), size_of::<T>(), &mut got) != 0 && got == size_of::<T>()).then_some(out)
    }
}

fn read_wide(h: &Handle, at: usize, bytes: usize) -> Option<Vec<u16>> {
    let mut buf = vec![0u16; bytes.min(1 << 20) / 2];
    let mut got = 0usize;
    let ok = unsafe { ReadProcessMemory(h.0, at as *const c_void, buf.as_mut_ptr().cast(), buf.len() * 2, &mut got) } != 0;
    buf.truncate(got / 2);
    ok.then_some(buf)
}

/// A 64-bit process's parameters block (PEB.ProcessParameters), opened for reading.
fn parameters(pid: Pid) -> Option<(Handle, usize)> {
    let h = open(pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)?;
    let peb = basic(&h)?.PebBaseAddress as usize;
    let at: usize = read(&h, peb + 0x20)?;
    Some((h, at))
}

/// A UNICODE_STRING of that block.
fn string_at(h: &Handle, at: usize) -> Option<String> {
    let len: u16 = read(h, at)?;
    let ptr: usize = read(h, at + 8)?;
    read_wide(h, ptr, usize::from(len)).map(|w| String::from_utf16_lossy(&w))
}

pub fn cwd(pid: Pid) -> Option<PathBuf> {
    let (h, p) = parameters(pid)?;
    let dir = string_at(&h, p + 0x38)?;
    // "C:\work\" is "C:\work", but "C:\" stays.
    let dir = if dir.len() > 3 { dir.trim_end_matches('\\') } else { &dir };
    (!dir.is_empty()).then(|| PathBuf::from(dir))
}

pub fn arguments(pid: Pid) -> Option<Vec<String>> {
    let (h, p) = parameters(pid)?;
    Some(split_command_line(&string_at(&h, p + 0x70)?))
}

pub fn environment_variable(pid: Pid, name: &str) -> Option<String> {
    let (h, p) = parameters(pid)?;
    let env: usize = read(&h, p + 0x80)?;
    let size: usize = read(&h, p + 0x3F0)?;
    let block = read_wide(&h, env, size)?;
    block.split(|c| *c == 0).take_while(|e| !e.is_empty()).find_map(|e| {
        let e = String::from_utf16_lossy(e);
        let (k, v) = e.split_once('=')?;
        k.eq_ignore_ascii_case(name).then(|| v.to_owned())
    })
}

/// A command line in its arguments, as CommandLineToArgvW does it.
fn split_command_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
        if chars.peek().is_none() {
            return out;
        }
        let (mut arg, mut quoted) = (String::new(), false);
        while let Some(&c) = chars.peek() {
            if !quoted && (c == ' ' || c == '\t') {
                break;
            }
            chars.next();
            match c {
                '\\' => {
                    let mut n = 1;
                    while chars.next_if_eq(&'\\').is_some() {
                        n += 1;
                    }
                    let quote = chars.peek() == Some(&'"');
                    arg.extend(std::iter::repeat_n('\\', if quote { n / 2 } else { n }));
                    if quote && n % 2 == 1 {
                        chars.next();
                        arg.push('"');
                    }
                }
                '"' => quoted = !quoted,
                c => arg.push(c),
            }
        }
        out.push(arg);
    }
}

/// Windows has no gentle way to end a console process from outside: its console's closing is that (the session's).
pub(super) fn ask_to_end(_pid: Pid) {}

pub(super) fn hang_up_one(_pid: Pid) {}

/// This very process, opened to be ended: its number stays its own for as long as the handle is held.
fn held(t: Seen) -> Option<Handle> {
    open(t.pid, PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION).filter(|h| !exited(h) && times(h).is_some_and(|(at, _)| at == t.started))
}

/// Asks their windows to close. False: none had one.
pub(super) fn ask_all(list: &[Seen]) -> bool {
    struct Ask {
        pids: Vec<u32>,
        asked: bool,
    }
    unsafe extern "system" fn each(window: HWND, ask: LPARAM) -> i32 {
        unsafe {
            let ask = &mut *(ask as *mut Ask);
            let mut owner = 0;
            GetWindowThreadProcessId(window, &mut owner);
            if ask.pids.contains(&owner) && IsWindowVisible(window) != 0 {
                PostMessageW(window, WM_CLOSE, 0, 0);
                ask.asked = true;
            }
        }
        1
    }
    let (_held, pids): (Vec<Handle>, Vec<u32>) = list.iter().filter_map(|t| held(*t).map(|h| (h, t.pid as u32))).unzip();
    let mut ask = Ask { pids, asked: false };
    unsafe { EnumWindows(Some(each), &raw mut ask as LPARAM) };
    ask.asked
}

pub(super) fn kill(t: Seen) {
    if let Some(h) = held(t) {
        unsafe { TerminateProcess(h.0, 1) };
    }
}
