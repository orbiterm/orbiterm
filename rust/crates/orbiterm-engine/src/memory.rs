//! The one round that looks at the computer's memory and at what Orbiterm's sessions run (MemoryWatch.swift): the
//! memory as Activity Monitor shows it, every session's process tree (the card's `mem`), and whether the map offers a
//! Clean Up. Nothing here closes anything: the strip is only a suggestion. The round itself (the timer, the snapshot
//! shared with Runaways and Clean Up) is the app's; this holds what it reads and decides.

use std::collections::HashMap;
use std::sync::LazyLock;

use orbiterm_base::prefs;
use parking_lot::Mutex;
use serde_json::json;

use crate::support::now_ms;

pub const GIB: u64 = 1 << 30;
pub const MIB: u64 = 1 << 20;

/// The computer's memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemState {
    pub ram: u64,
    pub swap: u64,
    /// kern.memorystatus_vm_pressure_level: 1 normal, 2 warn, 4 critical (Windows: 2 on its low-memory signal, 4 when
    /// the load or the commit charge reaches 95%).
    pub level: i32,
    pub app: u64,
    pub wired: u64,
    pub compressed: u64,
}

impl MemState {
    pub fn used(&self) -> u64 {
        self.ram.min(self.app + self.wired + self.compressed)
    }

    pub fn free(&self) -> u64 {
        self.ram - self.used()
    }

    /// The words the strip, the page's hero and its badge use: fine, low, out. `swap_gb`: Clean Up's setting.
    pub fn pressure(&self, swap_gb: u64) -> &'static str {
        if self.level >= 4 {
            return "out";
        }
        if self.level >= 2 || self.swap >= swap_gb * GIB { "low" } else { "fine" }
    }
}

/// What the AI process and everything it started hold (its session's whole tree), and its heaviest parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemTree {
    pub bytes: u64,
    pub top: Vec<(String, u64)>,
}

struct Store {
    trees: HashMap<i32, MemTree>,
    ai: Vec<i32>,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(|| Mutex::new(Store { trees: HashMap::new(), ai: Vec::new() }));

/// What the card reads (any thread).
pub fn tree_of(pid: i32) -> Option<MemTree> {
    STORE.lock().trees.get(&pid).cloned()
}

/// Clean Up's round gives the trees it measured.
pub fn publish(next: HashMap<i32, MemTree>) {
    STORE.lock().trees = next;
}

/// The live AI processes (from the engine's sessions), for finding which of a session's processes is the AI.
pub fn set_ai_pids(pids: Vec<i32>) {
    STORE.lock().ai = pids;
}

pub fn ai_pids() -> Vec<i32> {
    STORE.lock().ai.clone()
}

/// The computer's memory (no admin rights: sysctl and host statistics).
#[cfg(target_os = "macos")]
pub fn read() -> MemState {
    use std::ffi::CString;
    use std::mem::{size_of, zeroed};
    fn sysctl<T>(name: &str) -> Option<T> {
        let name = CString::new(name).ok()?;
        unsafe {
            let mut v: T = zeroed();
            let mut size = size_of::<T>();
            (libc::sysctlbyname(name.as_ptr(), (&raw mut v).cast(), &mut size, std::ptr::null_mut(), 0) == 0).then_some(v)
        }
    }
    let mut s = MemState { level: 1, ..Default::default() };
    if let Some(ram) = sysctl::<u64>("hw.memsize") {
        s.ram = ram;
    }
    if let Some(level) = sysctl::<i32>("kern.memorystatus_vm_pressure_level") {
        s.level = level;
    }
    if let Some(swap) = sysctl::<libc::xsw_usage>("vm.swapusage") {
        s.swap = swap.xsu_used;
    }
    // Asked once: each `mach_host_self` adds a reference to the port that nobody gives back.
    static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
    #[allow(deprecated)]
    let host = *HOST.get_or_init(|| unsafe { libc::mach_host_self() });
    unsafe {
        let mut info: libc::vm_statistics64 = zeroed();
        let mut count = (size_of::<libc::vm_statistics64>() / size_of::<libc::integer_t>()) as libc::mach_msg_type_number_t;
        let ok = libc::host_statistics64(host, libc::HOST_VM_INFO64, (&raw mut info).cast(), &mut count);
        if ok == 0 {
            let page = libc::sysconf(libc::_SC_PAGESIZE) as u64;
            // Activity Monitor's "App Memory", Wired and Compressed (htop's formula).
            s.app = u64::from(info.internal_page_count.wrapping_sub(info.purgeable_count)) * page;
            s.wired = u64::from(info.wire_count) * page;
            s.compressed = u64::from(info.compressor_page_count) * page;
        }
    }
    s
}

#[cfg(windows)]
pub fn read() -> MemState {
    #[repr(C)]
    struct Msex {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page: u64,
        avail_page: u64,
        total_virt: u64,
        avail_virt: u64,
        avail_ext: u64,
    }
    /// PERFORMANCE_INFORMATION: counts in pages.
    #[repr(C)]
    #[derive(Default)]
    struct Perf {
        size: u32,
        commit: usize,
        limit: usize,
        peak: usize,
        phys: usize,
        avail: usize,
        cache: usize,
        kernel: usize,
        paged: usize,
        nonpaged: usize,
        page: usize,
        handles: u32,
        processes: u32,
        threads: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(m: *mut Msex) -> i32;
        fn K32GetPerformanceInfo(p: *mut Perf, size: u32) -> i32;
        fn CreateMemoryResourceNotification(kind: i32) -> *mut std::ffi::c_void;
        fn QueryMemoryResourceNotification(h: *mut std::ffi::c_void, state: *mut i32) -> i32;
    }
    // Windows' own low-memory signal, opened once.
    static LOW: LazyLock<usize> = LazyLock::new(|| unsafe { CreateMemoryResourceNotification(0) } as usize);
    let mut m = Msex { length: size_of::<Msex>() as u32, load: 0, total_phys: 0, avail_phys: 0, total_page: 0, avail_page: 0, total_virt: 0, avail_virt: 0, avail_ext: 0 };
    let mut s = MemState { level: 1, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
        let used = m.total_phys.saturating_sub(m.avail_phys);
        let mut p = Perf { size: size_of::<Perf>() as u32, ..Default::default() };
        let known = unsafe { K32GetPerformanceInfo(&mut p, size_of::<Perf>() as u32) } != 0;
        let bytes = |pages: usize| if known { pages as u64 * p.page as u64 } else { 0 };
        s.ram = m.total_phys;
        // The kernel's share is the "wired" part; the rest is the most the apps can hold.
        s.wired = bytes(p.kernel).min(used);
        s.app = used - s.wired;
        // The commit charge past the physical memory: what the page file has to hold.
        s.swap = bytes(p.commit).saturating_sub(bytes(p.phys));
        let mut low = 0;
        if *LOW != 0 {
            unsafe { QueryMemoryResourceNotification(*LOW as *mut _, &mut low) };
        }
        s.level = if m.load >= 95 || (p.limit > 0 && p.commit as f64 >= 0.95 * p.limit as f64) { 4 } else if low != 0 { 2 } else { 1 };
    }
    s
}

/// What the strip's rule reads of Clean Up.
#[derive(Clone, Copy, Debug)]
pub struct StripInput {
    /// Settings: Clean Up's suggestion is on, and the swap size (GB) that counts as tight.
    pub suggest: bool,
    pub swap_gb: u64,
    /// What Clean Up would tick by itself holds this much (bytes).
    pub reclaimable: u64,
}

/// The strip (spec 4.2): when the computer has been tight a while and Orbiterm has something to give back.
#[derive(Default)]
pub struct Strip {
    tight_since: Option<f64>,
    out_since: Option<f64>,
    fine_since: Option<f64>,
    pub shown: bool,
    last_json: String,
}

impl Strip {
    /// The strip's rule, from counts only: tight for two minutes (or critical for ten seconds) and what Clean Up would
    /// tick by itself holds enough memory; it goes after five calm minutes, or when little is left to give. `t`: seconds.
    pub fn decide(&mut self, t: f64, state: &MemState, input: StripInput) {
        // Suggestions off: the line goes at once.
        if !input.suggest {
            self.shown = false;
            return;
        }
        let thr = input.swap_gb * GIB;
        let tight = state.level >= 2 || state.swap >= thr;
        self.tight_since = if tight { self.tight_since.or(Some(t)) } else { None };
        self.out_since = if state.level >= 4 { self.out_since.or(Some(t)) } else { None };
        self.fine_since = if state.level == 1 && state.swap < thr { self.fine_since.or(Some(t)) } else { None };
        let reclaim = input.reclaimable;
        if self.shown {
            if self.fine_since.is_some_and(|f| t - f >= 300.0) || reclaim < 512 * MIB {
                self.shown = false;
            }
            return;
        }
        if blocked(state) {
            return;
        }
        if self.out_since.is_some_and(|o| t - o >= 10.0) && reclaim >= 512 * MIB || self.tight_since.is_some_and(|s| t - s >= 120.0) && reclaim >= GIB {
            self.shown = true;
        }
    }

    /// The × on the strip: it goes at once, and stays away until it gets worse (spec 4.2).
    pub fn dismiss(&mut self, state: &MemState) {
        prefs::set("cleanupDismissed", json!({ "swap": state.swap, "level": state.level, "at": now_ms() }));
        self.shown = false;
    }

    /// The strip's short status for the page: `Some(json)` only when it changes (nothing at all while the strip is away).
    pub fn push(&mut self, state: &MemState, input: StripInput, force: bool) -> Option<String> {
        let mut m = serde_json::Map::new();
        m.insert("pressure".into(), json!(state.pressure(input.swap_gb)));
        m.insert("show".into(), json!(self.shown));
        if self.shown {
            let round1 = |b: u64| (b as f64 / GIB as f64 * 10.0).round() / 10.0 * GIB as f64;
            m.insert("swap".into(), json!(round1(state.swap)));
            m.insert("reclaim".into(), json!(round1(input.reclaimable)));
        }
        // Sorted keys, as Swift writes them.
        let mut keys: Vec<_> = m.into_iter().collect();
        keys.sort_by(|a, b| a.0.cmp(&b.0));
        let json = serde_json::Value::Object(keys.into_iter().collect()).to_string();
        if !force && json == self.last_json {
            return None;
        }
        self.last_json = json.clone();
        Some(json)
    }
}

/// Hidden with × earlier: it comes back when the level reaches critical, the disk holds 2 GB more, or six hours passed.
fn blocked(state: &MemState) -> bool {
    let Some(d) = prefs::get("cleanupDismissed") else { return false };
    let (Some(swap), Some(level), Some(at)) = (d.get("swap").and_then(|v| v.as_u64()), d.get("level").and_then(|v| v.as_i64()), d.get("at").and_then(|v| v.as_f64())) else {
        return false;
    };
    if state.level >= 4 && level < 4 {
        return false;
    }
    if state.swap >= swap + 2 * GIB {
        return false;
    }
    now_ms() - at < 6.0 * 3_600_000.0
}
