use super::{Info, Pid, Seen};
use libc::{c_int, c_void};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::sync::LazyLock;

#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_timebase_info(info: *mut Timebase) -> c_int;
    fn devname(dev: libc::dev_t, kind: libc::mode_t) -> *const libc::c_char;
}

const PROC_ALL_PIDS: u32 = 1;
const PROC_PPID_ONLY: u32 = 6;
const PROC_PIDLISTFDS: c_int = 1;
const PROC_PIDTASKALLINFO: c_int = 2;
const PROC_PIDTBSDINFO: c_int = 3;
const PROC_PIDVNODEPATHINFO: c_int = 9;
const PROC_PIDFDVNODEPATHINFO: c_int = 2;
const PROC_PIDFDSOCKETINFO: c_int = 3;
const PROX_FDTYPE_VNODE: u32 = 1;
const PROX_FDTYPE_SOCKET: u32 = 2;
/// `struct socket_fdinfo` (sys/proc_info.h): its size, and where the parts read here are.
const SOCKET_FDINFO: usize = 792;
const SOI_KIND: usize = 256;
const INSI_LPORT: usize = 268;
const TCPSI_STATE: usize = 344;
const SOCKINFO_TCP: i32 = 2;
const TSI_S_LISTEN: i32 = 1;

fn pidinfo<T>(pid: Pid, flavor: c_int) -> Option<T> {
    unsafe {
        let mut out: T = zeroed();
        let size = size_of::<T>() as c_int;
        (libc::proc_pidinfo(pid, flavor, 0, &mut out as *mut T as *mut c_void, size) == size).then_some(out)
    }
}

pub fn info(pid: Pid) -> Option<Info> {
    static TIMEBASE: LazyLock<(u64, u64)> = LazyLock::new(|| unsafe {
        let mut tb = Timebase { numer: 1, denom: 1 };
        mach_timebase_info(&mut tb);
        (u64::from(tb.numer.max(1)), u64::from(tb.denom.max(1)))
    });
    let all: libc::proc_taskallinfo = pidinfo(pid, PROC_PIDTASKALLINFO)?;
    let (b, t) = (&all.pbsd, &all.ptinfo);
    // Task times are in Mach absolute time units (not nanoseconds) on Apple silicon.
    let ticks = t.pti_total_user.wrapping_add(t.pti_total_system);
    Some(Info {
        ppid: b.pbi_ppid as Pid,
        tty: (b.e_tdev != u32::MAX).then(|| tty_name(b.e_tdev)).flatten(),
        cpu_time: ticks.wrapping_mul(TIMEBASE.0) / TIMEBASE.1,
        rss: t.pti_resident_size,
        mine: b.pbi_uid == unsafe { libc::getuid() },
        started: b.pbi_start_tvsec * 1_000_000 + b.pbi_start_tvusec,
    })
}

/// devname() stats /dev entries on every call; terminals keep their device number, so remember them.
fn tty_name(dev: u32) -> Option<String> {
    static NAMES: LazyLock<Mutex<HashMap<u32, String>>> = LazyLock::new(Default::default);
    let mut names = NAMES.lock();
    if let Some(known) = names.get(&dev) {
        return Some(known.clone());
    }
    let name = unsafe {
        let p = devname(dev as libc::dev_t, libc::S_IFCHR);
        (!p.is_null()).then(|| std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned())?
    };
    let path = format!("/dev/{name}");
    names.insert(dev, path.clone());
    Some(path)
}

pub fn parent(pid: Pid) -> Option<Pid> {
    pidinfo::<libc::proc_bsdinfo>(pid, PROC_PIDTBSDINFO).map(|b| b.pbi_ppid as Pid)
}

/// The process group in front on `pid`'s terminal: the shell's foreground job, or the shell itself.
pub fn foreground_group(pid: Pid) -> Option<Pid> {
    pidinfo::<libc::proc_bsdinfo>(pid, PROC_PIDTBSDINFO).map(|b| b.e_tpgid as Pid).filter(|g| *g > 0)
}

fn list(kind: u32, arg: u32) -> Vec<Pid> {
    unsafe {
        let bytes = libc::proc_listpids(kind, arg, std::ptr::null_mut(), 0);
        if bytes <= 0 {
            return Vec::new();
        }
        let mut pids = vec![0 as Pid; bytes as usize / size_of::<Pid>() + 32];
        let got = libc::proc_listpids(kind, arg, pids.as_mut_ptr().cast(), (pids.len() * size_of::<Pid>()) as c_int);
        pids.truncate(got.max(0) as usize / size_of::<Pid>());
        pids.retain(|p| *p > 0);
        pids
    }
}

pub fn all() -> Vec<Pid> {
    list(PROC_ALL_PIDS, 0)
}

pub fn children(pid: Pid) -> Vec<Pid> {
    list(PROC_PPID_ONLY, pid as u32)
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Fd {
    fd: i32,
    kind: u32,
}

/// What `pid` has open.
fn descriptors(pid: Pid) -> Vec<Fd> {
    // SAFETY: the buffer is as long as the call is told, and it says how much of it it filled.
    unsafe {
        let bytes = libc::proc_pidinfo(pid, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0);
        if bytes <= 0 {
            return Vec::new();
        }
        let mut fds = vec![Fd { fd: 0, kind: 0 }; bytes as usize / size_of::<Fd>() + 16];
        let got = libc::proc_pidinfo(pid, PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), (fds.len() * size_of::<Fd>()) as c_int);
        fds.truncate(got.max(0) as usize / size_of::<Fd>());
        fds
    }
}

/// The paths of the files `pid` has open.
pub fn open_files(pid: Pid) -> Vec<String> {
    /// `struct vnode_fdinfowithpath` (sys/proc_info.h).
    #[repr(C)]
    struct File {
        info: [u64; 3],
        path: libc::vnode_info_path,
    }
    let path = |fd: &Fd| {
        // SAFETY: plain data, filled by the call, which is told its size.
        let file: File = unsafe {
            let mut out: File = zeroed();
            let size = size_of::<File>() as c_int;
            (libc::proc_pidfdinfo(pid, fd.fd, PROC_PIDFDVNODEPATHINFO, (&raw mut out).cast(), size) == size).then_some(out)?
        };
        // SAFETY: the path's bytes, all of them inside the field.
        let raw = unsafe { std::slice::from_raw_parts((&raw const file.path.vip_path).cast::<u8>(), size_of_val(&file.path.vip_path)) };
        Some(String::from_utf8_lossy(raw.split(|b| *b == 0).next()?).into_owned()).filter(|p| !p.is_empty())
    };
    descriptors(pid).iter().filter(|f| f.kind == PROX_FDTYPE_VNODE).filter_map(path).collect()
}

/// The TCP ports `pid` listens on.
pub fn listening_ports(pid: Pid) -> Vec<u16> {
    let mut ports = Vec::new();
    unsafe {
        for fd in descriptors(pid).iter().filter(|f| f.kind == PROX_FDTYPE_SOCKET) {
            let mut buf = [0u64; SOCKET_FDINFO / 8];
            if libc::proc_pidfdinfo(pid, fd.fd, PROC_PIDFDSOCKETINFO, buf.as_mut_ptr().cast(), SOCKET_FDINFO as c_int) != SOCKET_FDINFO as c_int {
                continue;
            }
            let at = |offset: usize| std::ptr::read_unaligned(buf.as_ptr().cast::<u8>().add(offset).cast::<i32>());
            if at(SOI_KIND) != SOCKINFO_TCP || at(TCPSI_STATE) != TSI_S_LISTEN {
                continue;
            }
            let port = u16::from_be(at(INSI_LPORT) as u16);
            if port != 0 && !ports.contains(&port) {
                ports.push(port);
            }
        }
    }
    ports.sort_unstable();
    ports
}

/// Activity Monitor's "Memory" column: the process's physical footprint, in bytes. Only the user's own processes can be read.
pub fn footprint(pid: Pid) -> Option<u64> {
    unsafe {
        let mut ri: libc::rusage_info_v4 = zeroed();
        (libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, &mut ri as *mut _ as *mut libc::rusage_info_t) == 0).then_some(ri.ri_phys_footprint)
    }
}

pub fn cwd(pid: Pid) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let v: libc::proc_vnodepathinfo = pidinfo(pid, PROC_PIDVNODEPATHINFO)?;
    let raw = unsafe { std::slice::from_raw_parts(v.pvi_cdir.vip_path.as_ptr().cast::<u8>(), 1024) };
    let path = &raw[..raw.iter().position(|b| *b == 0).unwrap_or(raw.len())];
    (!path.is_empty()).then(|| PathBuf::from(std::ffi::OsStr::from_bytes(path)))
}

/// Short executable name; native Claude runs as its version ("2.1.316").
pub fn name(pid: Pid) -> Option<String> {
    let mut buf = [0u8; 64];
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// Full path of the file the process runs.
pub fn path(pid: Pid) -> Option<String> {
    let mut buf = [0u8; 4096];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// The process's arguments and, after them, its environment, as the kernel keeps them.
fn procargs(pid: Pid) -> Option<(usize, Vec<Vec<u8>>)> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size = 0usize;
    unsafe {
        if libc::sysctl(mib.as_mut_ptr(), 3, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) != 0 || size <= 4 {
            return None;
        }
        let mut buf = vec![0u8; size];
        if libc::sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) != 0 || size <= 4 {
            return None;
        }
        buf.truncate(size);
        let argc = i32::from_ne_bytes(buf[..4].try_into().ok()?).max(0) as usize;
        let rest = &buf[4..];
        // The executable's path, then padding.
        let path_end = rest.iter().position(|b| *b == 0)?;
        let start = path_end + rest[path_end..].iter().position(|b| *b != 0)?;
        let mut parts: Vec<Vec<u8>> = rest[start..].split(|b| *b == 0).map(<[u8]>::to_vec).collect();
        // The first argc strings are the arguments (an empty one counts); the environment ends at an empty one.
        if let Some(end) = parts.iter().skip(argc).position(Vec::is_empty) {
            parts.truncate(argc + end);
        }
        Some((argc, parts))
    }
}

/// The process's current argument vector (what `ps -o command` shows).
pub fn arguments(pid: Pid) -> Option<Vec<String>> {
    let (argc, parts) = procargs(pid)?;
    Some(parts.iter().take(argc).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
}

/// One variable of the process's environment (the user's own processes only; None when it can't be read or isn't set).
pub fn environment_variable(pid: Pid, name: &str) -> Option<String> {
    let (argc, parts) = procargs(pid)?;
    let key = format!("{name}=");
    parts.iter().skip(argc).find_map(|p| p.strip_prefix(key.as_bytes()).map(|v| String::from_utf8_lossy(v).into_owned()))
}

pub(super) fn ask_to_end(pid: Pid) {
    unsafe { libc::kill(pid, libc::SIGTERM) };
}

/// True: they were asked, so they get time to do it.
pub(super) fn ask_all(list: &[Seen]) -> bool {
    for t in list {
        ask_to_end(t.pid);
    }
    true
}

pub(super) fn kill(t: Seen) {
    if t.alive() {
        unsafe { libc::kill(t.pid, libc::SIGKILL) };
    }
}

pub(super) fn hang_up_one(pid: Pid) {
    unsafe { libc::kill(pid, libc::SIGHUP) };
}

/// SIGHUP to a process and its descendants, deepest first.
pub fn hang_up(pid: Pid) {
    for child in children(pid) {
        hang_up(child);
    }
    hang_up_one(pid);
}
