//! Where the process's threads spend the processor, by sampling
//! (`SHADEX_CPU_SAMPLE`, on unless set to an off word). Every [`WINDOW`] at
//! info, then a rest of [`REST`]: the process's processor time split by the
//! image the samples lay in (the title's, shadex's, the driver's, D3D12's,
//! the system's, other), then the busiest threads by processor time, and for
//! each the share of its samples whose instruction pointer lay in each of
//! those, with the heaviest functions (shadex's and the system's by name, the
//! title's by its function's start in the image, from the image's exception
//! table).
//!
//! The process's split is the line that answers a frame that misses its
//! tick: the share of the whole in shadex is what the layer costs the
//! title's own threads, against the title's code that no setting of ours
//! moves.
//!
//! A sample suspends a thread for its context alone: nothing between the
//! suspend and the resume takes a lock or allocates, since the suspended
//! thread may hold the heap's or the loader's. A sample of a thread that
//! waits lands in the wait's system call, so a thread's share of the
//! system is read against its processor time.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HMODULE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, GetThreadContext, SYMBOL_INFOW, SYMOPT_DEFERRED_LOADS, SYMOPT_UNDNAME,
    SymFromAddrW, SymInitializeW, SymRefreshModuleList, SymSetOptions,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows_sys::Win32::System::ProcessStatus::{
    K32EnumProcessModules, K32GetModuleBaseNameW, K32GetModuleInformation, MODULEINFO,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, GetProcessAffinityMask, GetThreadDescription,
    GetThreadTimes, OpenThread, ResumeThread, SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_LIMITED_INFORMATION,
    THREAD_SUSPEND_RESUME,
};

const WINDOW: Duration = Duration::from_secs(5);
const PERIOD: Duration = Duration::from_millis(3);
/// Threads sampled in a window: the busiest of the window before.
const SAMPLED: usize = 10;
/// Threads in a report, and functions shown for each.
const SHOWN: usize = 8;
const FUNCTIONS: usize = 6;
/// The sampler rests this long after each window: the windows cost the
/// threads they watch their suspend and resume, and the whole run does not
/// need them that often.
const REST: Duration = Duration::from_secs(10);

/// Starts the sampler's thread unless `SHADEX_CPU_SAMPLE` says no; after the
/// title's image is recorded.
///
/// On when the variable is unset: a frame that misses its tick is either the
/// title's own work or the layer's, and no other line of the log tells the
/// two apart. It costs a suspend and a resume a thread every [`PERIOD`], and
/// rests [`REST`] after each window, so a thread it watches is held for
/// about a sixth of the run's time.
pub fn start() {
    if std::env::var("SHADEX_CPU_SAMPLE").is_ok_and(|v| {
        matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no" | "")
    }) {
        return;
    }
    if let Err(e) = std::thread::Builder::new().name("shadex cpu sampler".into()).spawn(run) {
        tracing::warn!("cpu sampler: not started: {e}");
    }
}

struct Thread {
    handle: HANDLE,
    name: String,
    /// User and kernel time at the window's start, in 100 ns.
    cpu: u64,
    /// The window's processor time, in 100 ns.
    used: u64,
    samples: HashMap<u64, u32>,
    taken: u32,
}

fn run() {
    let me = unsafe { GetCurrentThreadId() };
    let mut threads: HashMap<u32, Thread> = HashMap::new();
    let mut places = Places::new();
    let mut sampled: Vec<HANDLE> = Vec::new();
    let mut sampled_ids: Vec<u32> = Vec::new();
    let mut rips: Vec<u64> = Vec::with_capacity(SAMPLED);
    loop {
        refresh(&mut threads, me);
        sampled.clear();
        sampled_ids.retain(|id| threads.contains_key(id));
        sampled.extend(sampled_ids.iter().map(|id| threads[id].handle));
        let begun = Instant::now();
        while begun.elapsed() < WINDOW {
            rips.clear();
            rips.extend(sampled.iter().map(|&h| sample(h).unwrap_or(0)));
            for (id, &rip) in sampled_ids.iter().zip(&rips) {
                if rip != 0
                    && let Some(t) = threads.get_mut(id)
                {
                    *t.samples.entry(rip).or_default() += 1;
                    t.taken += 1;
                }
            }
            std::thread::sleep(PERIOD);
        }
        let wall = begun.elapsed();
        for t in threads.values_mut() {
            let now = cpu_time(t.handle);
            t.used = now.saturating_sub(t.cpu);
            t.cpu = now;
        }
        places.refresh();
        report(&threads, wall, &mut places);
        let mut busiest: Vec<(u64, u32)> = threads.iter().map(|(&id, t)| (t.used, id)).collect();
        busiest.sort_unstable_by(|a, b| b.cmp(a));
        sampled_ids = busiest.iter().filter(|(used, _)| *used > 0).take(SAMPLED).map(|&(_, id)| id).collect();
        for t in threads.values_mut() {
            t.samples.clear();
            t.taken = 0;
        }
        std::thread::sleep(REST);
    }
}

/// The instruction pointer of the thread behind `handle`.
fn sample(handle: HANDLE) -> Option<u64> {
    #[repr(C, align(16))]
    struct Aligned(CONTEXT);
    // SAFETY: CONTEXT is plain data; zeroed is a valid value.
    let mut context: Aligned = unsafe { std::mem::zeroed() };
    context.0.ContextFlags = CONTEXT_CONTROL_AMD64;
    // SAFETY: a thread handle opened with suspend and get-context rights;
    // nothing between the suspend and the resume locks or allocates.
    unsafe {
        if SuspendThread(handle) == u32::MAX {
            return None;
        }
        let ok = GetThreadContext(handle, &mut context.0) != 0;
        ResumeThread(handle);
        ok.then_some(context.0.Rip)
    }
}

fn cpu_time(handle: HANDLE) -> u64 {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: a thread handle with query rights; four FILETIMEs to fill.
    if unsafe { GetThreadTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return 0;
    }
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    ticks(kernel) + ticks(user)
}

/// Adds the process's new threads, drops those gone and reads names again
/// (a thread may be named after it starts).
fn refresh(threads: &mut HashMap<u32, Thread>, me: u32) {
    // SAFETY: a snapshot of threads, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return;
    }
    let pid = unsafe { GetCurrentProcessId() };
    // SAFETY: THREADENTRY32 is plain data.
    let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
    let mut alive = Vec::new();
    // SAFETY: a valid snapshot and a sized entry.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid && entry.th32ThreadID != me {
            alive.push(entry.th32ThreadID);
        }
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }
    unsafe { CloseHandle(snapshot) };
    threads.retain(|id, t| {
        let keep = alive.contains(id);
        if !keep {
            unsafe { CloseHandle(t.handle) };
        }
        keep
    });
    for id in alive {
        if let Some(t) = threads.get_mut(&id) {
            t.name = name(t.handle, id);
            continue;
        }
        let rights = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_LIMITED_INFORMATION;
        // SAFETY: plain open of a thread of this process.
        let handle = unsafe { OpenThread(rights, 0, id) };
        if handle.is_null() {
            continue;
        }
        let cpu = cpu_time(handle);
        threads.insert(id, Thread { handle, name: name(handle, id), cpu, used: 0, samples: HashMap::new(), taken: 0 });
    }
}

fn name(handle: HANDLE, id: u32) -> String {
    let mut text = std::ptr::null_mut();
    // SAFETY: the description is a LocalAlloc'd string, freed here.
    let named = unsafe {
        if GetThreadDescription(handle, &mut text) < 0 || text.is_null() {
            None
        } else {
            let len = (0..).take_while(|&i| *text.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
            LocalFree(text.cast());
            Some(s)
        }
    };
    match named {
        Some(s) if !s.is_empty() => format!("{s} ({id})"),
        _ => format!("thread {id}"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Kind {
    Title,
    ShadeX,
    Driver,
    D3d12,
    System,
    Other,
}

impl Kind {
    const ALL: [Kind; 6] = [Kind::Title, Kind::ShadeX, Kind::Driver, Kind::D3d12, Kind::System, Kind::Other];
    fn word(self) -> &'static str {
        match self {
            Kind::Title => "title",
            Kind::ShadeX => "shadex",
            Kind::Driver => "driver",
            Kind::D3d12 => "d3d12",
            Kind::System => "system",
            Kind::Other => "other",
        }
    }
}

/// The process's images, and names of places in them.
struct Places {
    /// Base, end, name, kind; by base.
    modules: Vec<(u64, u64, String, Kind)>,
    /// The title's image and its functions' starts (RVAs, sorted).
    title: Option<(u64, u64, Vec<u32>)>,
    symbols: bool,
    names: HashMap<u64, String>,
}

impl Places {
    fn new() -> Self {
        // SAFETY: dbghelp is used by this thread alone; the process's own
        // modules, their symbols loaded at the first lookup.
        let path: Vec<u16> = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.as_os_str().to_owned()))
            .map(|d| std::os::windows::ffi::OsStrExt::encode_wide(d.as_os_str()).chain([0]).collect())
            .unwrap_or_else(|| vec![0]);
        let symbols = unsafe {
            SymSetOptions(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS);
            SymInitializeW(GetCurrentProcess(), path.as_ptr(), 1) != 0
        };
        Self { modules: Vec::new(), title: None, symbols, names: HashMap::new() }
    }

    fn refresh(&mut self) {
        let process = unsafe { GetCurrentProcess() };
        let mut handles: Vec<HMODULE> = vec![std::ptr::null_mut(); 1024];
        let mut needed = 0u32;
        // SAFETY: a buffer of `handles.len()` module handles.
        let ok = unsafe {
            K32EnumProcessModules(
                process,
                handles.as_mut_ptr(),
                (handles.len() * std::mem::size_of::<HMODULE>()) as u32,
                &mut needed,
            )
        } != 0;
        if ok {
            let own = std::env::current_exe()
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
                .unwrap_or_default();
            handles.truncate((needed as usize / std::mem::size_of::<HMODULE>()).min(handles.len()));
            self.modules.clear();
            for &module in &handles {
                // SAFETY: plain queries of a loaded module.
                let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
                if unsafe { K32GetModuleInformation(process, module, &mut info, std::mem::size_of::<MODULEINFO>() as u32) }
                    == 0
                {
                    continue;
                }
                let mut buf = [0u16; 260];
                let len = unsafe { K32GetModuleBaseNameW(process, module, buf.as_mut_ptr(), buf.len() as u32) };
                let name = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
                let kind = if name == own {
                    Kind::ShadeX
                } else if name.starts_with("nv") {
                    Kind::Driver
                } else if name.starts_with("d3d12") || name.starts_with("dxgi") || name.starts_with("dxcore") {
                    Kind::D3d12
                } else if ["ntdll.dll", "kernelbase.dll", "kernel32.dll", "win32u.dll", "user32.dll", "ucrtbase.dll", "vcruntime140.dll", "gdi32.dll"]
                    .contains(&name.as_str())
                {
                    Kind::System
                } else {
                    Kind::Other
                };
                let base = info.lpBaseOfDll as u64;
                self.modules.push((base, base + u64::from(info.SizeOfImage), name, kind));
            }
            self.modules.sort_unstable_by_key(|m| m.0);
            if self.symbols {
                // SAFETY: dbghelp, on this thread alone.
                unsafe { SymRefreshModuleList(process) };
            }
        }
        if self.title.is_none()
            && let Some(base) = crate::runtime::main_image()
        {
            let size = crate::runtime::image_size(base);
            self.title = Some((base as u64, (base + size) as u64, function_starts(base)));
        }
    }

    fn kind(&self, rip: u64) -> Kind {
        if let Some((base, end, _)) = &self.title
            && (*base..*end).contains(&rip)
        {
            return Kind::Title;
        }
        self.module(rip).map_or(Kind::Other, |m| m.3)
    }

    fn module(&self, rip: u64) -> Option<&(u64, u64, String, Kind)> {
        let i = self.modules.partition_point(|m| m.0 <= rip).checked_sub(1)?;
        let m = &self.modules[i];
        (rip < m.1).then_some(m)
    }

    /// The function `rip` lies in, as a name to show.
    fn function(&mut self, rip: u64) -> String {
        if let Some((base, end, starts)) = &self.title
            && (*base..*end).contains(&rip)
        {
            let rva = (rip - base) as u32;
            let i = starts.partition_point(|&s| s <= rva);
            return match i.checked_sub(1) {
                Some(i) => format!("title+{:#x}", starts[i]),
                None => format!("title+{rva:#x}"),
            };
        }
        if let Some(name) = self.names.get(&rip) {
            return name.clone();
        }
        let module = self.module(rip).map(|m| m.2.clone());
        let symbol = if self.symbols { symbol(rip) } else { None };
        let name = match (module, symbol) {
            (Some(m), Some(s)) => format!("{m}!{s}"),
            (Some(m), None) => {
                let base = self.module(rip).map_or(0, |m| m.0);
                format!("{m}+{:#x}", rip - base)
            }
            (None, _) => {
                // SAFETY: a query of any address.
                let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
                let got = unsafe {
                    VirtualQuery(rip as *const _, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>())
                };
                if got == 0 {
                    format!("{rip:#x}")
                } else {
                    format!("mapped at {:#x}", info.AllocationBase as u64)
                }
            }
        };
        self.names.insert(rip, name.clone());
        name
    }
}

fn symbol(rip: u64) -> Option<String> {
    #[repr(C)]
    struct Named {
        info: SYMBOL_INFOW,
        rest: [u16; 512],
    }
    // SAFETY: plain data; dbghelp fills it.
    let mut named: Named = unsafe { std::mem::zeroed() };
    named.info.SizeOfStruct = std::mem::size_of::<SYMBOL_INFOW>() as u32;
    named.info.MaxNameLen = 512;
    let mut displacement = 0u64;
    // SAFETY: a sized symbol record with room for its name.
    if unsafe { SymFromAddrW(GetCurrentProcess(), rip, &mut displacement, &mut named.info) } == 0 {
        return None;
    }
    let len = (named.info.NameLen as usize).min(512);
    // SAFETY: the name runs from `Name` on into `rest`, `len` units.
    let name = unsafe { std::slice::from_raw_parts(named.info.Name.as_ptr(), len) };
    let mut s = without_generics(&String::from_utf16_lossy(name));
    if s.chars().count() > 110 {
        s = s.chars().take(110).collect::<String>() + "...";
    }
    Some(s)
}

/// `name` without its generic arguments (`a::b<c<d>>::e` reads `a::b<>::e`).
fn without_generics(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut depth = 0usize;
    for c in name.chars() {
        match c {
            '<' => {
                if depth == 0 {
                    out.push('<');
                }
                depth += 1;
            }
            '>' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.push('>');
                }
            }
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// The starts of the functions in the exception table of the image at
/// `base` (RVAs, sorted).
fn function_starts(base: usize) -> Vec<u32> {
    // SAFETY: a mapped image keeps its headers: `e_lfanew` at 0x3c; in the
    // 64-bit optional header the exception directory is the fourth data
    // directory, at NT headers + 0xa0; its entries are three RVAs each.
    unsafe {
        let nt = base + ((base + 0x3c) as *const u32).read_unaligned() as usize;
        let rva = ((nt + 0xa0) as *const u32).read_unaligned() as usize;
        let size = ((nt + 0xa4) as *const u32).read_unaligned() as usize;
        if rva == 0 || size < 12 {
            return Vec::new();
        }
        let mut starts: Vec<u32> =
            (0..size / 12).map(|i| ((base + rva + i * 12) as *const u32).read_unaligned()).collect();
        starts.sort_unstable();
        starts.dedup();
        starts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    #[test]
    fn a_spinning_thread_is_sampled_in_this_image_and_named() {
        static STOP: AtomicBool = AtomicBool::new(false);
        static ID: AtomicU32 = AtomicU32::new(0);
        let spinner = std::thread::Builder::new()
            .name("spinner".into())
            .spawn(|| {
                ID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
                let mut x = 0u64;
                while !STOP.load(Ordering::Relaxed) {
                    x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7));
                }
            })
            .unwrap();
        while ID.load(Ordering::Acquire) == 0 {
            std::thread::yield_now();
        }
        let id = ID.load(Ordering::Acquire);
        let mut threads = HashMap::new();
        refresh(&mut threads, unsafe { GetCurrentThreadId() });
        let t = &threads[&id];
        assert!(t.name.starts_with("spinner"), "{}", t.name);
        let mut places = Places::new();
        places.refresh();
        let own = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_ascii_lowercase();
        let rips: Vec<u64> = (0..200).filter_map(|_| sample(t.handle)).collect();
        STOP.store(true, Ordering::Relaxed);
        spinner.join().unwrap();
        let in_own = rips.iter().filter(|&&rip| places.module(rip).is_some_and(|m| m.2 == own)).count();
        assert!(in_own > 100, "{in_own} of 200 samples in {own}");
        let named = rips.iter().filter(|&&rip| !places.function(rip).contains("+0x")).count();
        assert!(named > 100, "{named} of 200 named, e.g. {}", places.function(rips[0]));
        assert!(cpu_time(t.handle) > 0);
    }

    #[test]
    fn generic_arguments_are_dropped_from_names() {
        assert_eq!(without_generics("a::b<c<d>,e>::f"), "a::b<>::f");
        assert_eq!(without_generics("plain::name"), "plain::name");
    }
}

fn report(threads: &HashMap<u32, Thread>, wall: Duration, places: &mut Places) {
    let wall_100ns = (wall.as_nanos() / 100).max(1) as f64;
    let total: u64 = threads.values().map(|t| t.used).sum();
    // The processors the threads may run on: the process's mask. Against the
    // process's own time it says whether the set they may use was full (a
    // frame that misses its tick with only half the machine allowed to run
    // its threads is a frame short of processors, not of work).
    let (allowed, processors) = {
        let mut mask = 0usize;
        let mut system = 0usize;
        // SAFETY: plain queries of this process.
        if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut mask, &mut system) } == 0 {
            (0, 0)
        } else {
            (mask.count_ones(), system.count_ones())
        }
    };
    let busy = 100.0 * total as f64 / wall_100ns;
    let mut busiest: Vec<&Thread> = threads.values().collect();
    busiest.sort_unstable_by(|a, b| b.used.cmp(&a.used));
    let mut lines = Vec::new();
    // Where the process's processor time went, by the image the samples of
    // each thread lay in: the question a frame that misses its tick asks.
    // A thread's processor time is spread over the kinds its samples fell
    // in, so a thread busy in the title's code counts as the title's and one
    // busy in ours as ours, however the threads are named.
    let mut kinds_cpu: HashMap<Kind, f64> = HashMap::new();
    for t in threads.values() {
        if t.taken == 0 {
            continue;
        }
        let mut kinds: HashMap<Kind, u32> = HashMap::new();
        for (&rip, &n) in &t.samples {
            *kinds.entry(places.kind(rip)).or_default() += n;
        }
        for (kind, n) in kinds {
            *kinds_cpu.entry(kind).or_default() += t.used as f64 * f64::from(n) / f64::from(t.taken);
        }
    }
    let by_image: Vec<String> = Kind::ALL
        .iter()
        .filter_map(|k| {
            let spent = kinds_cpu.get(k)?;
            (total > 0).then(|| format!("{} {:.0}%", k.word(), 100.0 * spent / total as f64))
        })
        .collect();
    // The places that took the most of the whole process's processor time,
    // weighted as the images above: one line to read when a frame misses its
    // tick and the image split alone does not say which code.
    let mut hottest: HashMap<String, f64> = HashMap::new();
    for t in threads.values() {
        if t.taken == 0 {
            continue;
        }
        for (&rip, &n) in &t.samples {
            let spent = t.used as f64 * f64::from(n) / f64::from(t.taken);
            *hottest.entry(places.function(rip)).or_default() += spent;
        }
    }
    let mut hottest: Vec<(String, f64)> = hottest.into_iter().filter(|(place, _)| !place.contains("NtWait")).collect();
    hottest.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let hottest: Vec<String> = hottest
        .iter()
        .take(FUNCTIONS + 2)
        .map(|(place, spent)| {
            format!("{place} {:.0}%", if total > 0 { 100.0 * spent / total as f64 } else { 0.0 })
        })
        .collect();
    for t in busiest.iter().take(SHOWN) {
        let cpu = 100.0 * t.used as f64 / wall_100ns;
        if t.taken == 0 {
            lines.push(format!("{} {cpu:.0}%", t.name));
            continue;
        }
        let mut kinds: HashMap<Kind, u32> = HashMap::new();
        let mut functions: HashMap<String, u32> = HashMap::new();
        for (&rip, &n) in &t.samples {
            *kinds.entry(places.kind(rip)).or_default() += n;
            *functions.entry(places.function(rip)).or_default() += n;
        }
        let share = |n: u32| 100.0 * f64::from(n) / f64::from(t.taken);
        let by_kind: Vec<String> = Kind::ALL
            .iter()
            .filter_map(|k| kinds.get(k).map(|&n| format!("{} {:.0}%", k.word(), share(n))))
            .collect();
        let mut heaviest: Vec<(String, u32)> = functions.into_iter().collect();
        heaviest.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let heaviest: Vec<String> =
            heaviest.iter().take(FUNCTIONS).map(|(f, n)| format!("{f} {:.0}%", share(*n))).collect();
        lines.push(format!(
            "{} {cpu:.0}% ({} samples: {}; heaviest: {})",
            t.name,
            t.taken,
            by_kind.join(", "),
            heaviest.join(", ")
        ));
    }
    tracing::info!(
        "cpu (SHADEX_CPU_SAMPLE) over {:.1} s: the process {:.0}% of a core in {} threads, {:.1} of the {allowed} \
         processors it may run on (the host has {processors}){}; its processor time by the image the samples lay in: \
         {}; the places that took the most of it: {}; the busiest, as their share of a core: {}",
        wall.as_secs_f64(),
        busy,
        threads.len(),
        busy / 100.0,
        if allowed > 0 && busy >= 90.0 * f64::from(allowed) {
            ", a processor short: every one of them was busy, so work waits in the scheduler for a processor and a \
             thread with more could not be given one"
        } else {
            ""
        },
        by_image.join(", "),
        hottest.join(", "),
        lines.join("; ")
    );
}
