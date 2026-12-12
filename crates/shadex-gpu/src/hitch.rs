//! A frame that took far longer than the ones around it, and what filled it.
//!
//! The two questions the frame line cannot answer are *which* frame was the
//! long one and *what* it was doing: it sums whole seconds, so a 5 s frame
//! and a hundred 33 ms frames are one average and no name. This module keeps
//! the counters a frame's own time is made of, read at each present
//! ([`present`]), and says one line when a present comes later than
//! [`threshold_ms`] after the one before it: how long the frame took, and
//! the work that filled it, in the same counters the frame line divides —
//! waiting for the card, waiting for a pipeline another thread is making,
//! preparing submissions, the copies and refreshes of the title's memory,
//! the compare after submissions, the title's own frame waits, and the
//! reclaim of the card's memory. Beside them, the card's use and target at
//! that moment, and how many draws there were and how many pipelines were
//! being made.
//!
//! The frame line keeps its own copy of the counters it divides by rather
//! than taking (setting to 0) them, so a frame either side of a line is
//! still told what it was charged: a subtraction of two loads, never a
//! figure lost to a line logged in between. With the `diagnostics` feature
//! the finer counters of [`crate::copystat`] are added, at no cost to a
//! release build, which reads only what [`crate::host::charges`],
//! [`crate::cardmem`] and [`crate::pipeline`] keep anyway.
//!
//! A frame over [`SAY_MS`] also dumps what every thread of ours waits for
//! ([`crate::stall::say`]), at most once per [`SAY_EVERY`], so the *waiter*
//! behind a long frame is named and not only the frame: two 5 s frames in
//! one run were a title thread waiting on the guards' lock while a
//! DirectStorage thread held it.
//!
//! `SHADEX_HITCH_MS` sets the threshold (120 by default, `0` turns it off);
//! `SHADEX_HITCH_SAY=0` keeps the frame lines and leaves the thread dump
//! out.

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(feature = "diagnostics")]
use crate::copystat::{C, count};

/// A frame at least this long after the last present is said (`[SAY_MS]`
/// unless a longer frame follows it).
const SAY_MS: f64 = 500.0;

thread_local! {
    /// When this thread entered the present it is in (`entering`).
    static ENTERED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// This thread is entering our present: what it takes from here to the
/// present's end is *ours*, and the rest of the frame is the title's.
///
/// The thread that presents is the title's render thread, and the one frame
/// whose lateness is felt. Raised once, one step above the threads of ours
/// that compile pipelines and above the title's own job threads ([`raise`]):
/// a hitch measured at 1501 ms had the presenting thread run for 0.0 ms of
/// it while 22.7 of the machine's 24 cores were kept busy by other threads
/// of the process, and another of 437 ms had it run for 46.9 ms — the frame
/// did not take that long, it was never given the processor.
pub(crate) fn entering() {
    ENTERED.with(|e| e.set(Some(Instant::now())));
    RAISED.with(|r| {
        if !r.replace(true) {
            raise();
        }
    });
}

thread_local! {
    /// Whether this thread raised its own priority ([`raise`]).
    static RAISED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Raises the calling thread, the one that presents, above normal — and so
/// above the below-normal and normal threads of ours that make pipelines and
/// the title's own threads: a present that finds every core busy must still
/// be run. `SHADEX_PRESENTER_PRIORITY=normal` leaves it as the title set it,
/// and `highest` raises it one more step.
fn raise() {
    static WANT: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
    let (raised, highest) = *WANT
        .get_or_init(|| parse_presenter_priority(std::env::var("SHADEX_PRESENTER_PRIORITY").ok().as_deref()));
    if !raised {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST,
        };
        let want = if highest { THREAD_PRIORITY_HIGHEST } else { THREAD_PRIORITY_ABOVE_NORMAL };
        // SAFETY: a plain call on our own thread's pseudo handle; a refusal
        // leaves the thread as the title set it, which is not an error.
        unsafe { SetThreadPriority(GetCurrentThread(), want) };
    }
}

/// Reads `SHADEX_PRESENTER_PRIORITY` ([`raise`]): `normal`, `above` (the
/// default) or `highest`.
fn parse_presenter_priority(value: Option<&str>) -> (bool, bool) {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("normal" | "0" | "off") => (false, false),
        Some("highest" | "2") => (true, true),
        _ => (true, false),
    }
}

/// How long this thread's present call has taken so far, if it is in one.
fn inside() -> Option<Duration> {
    ENTERED.with(|e| e.get()).map(|at| at.elapsed())
}

/// The least time between two thread dumps ([`SAY_MS`] frames).
const SAY_EVERY: Duration = Duration::from_millis(2000);

/// Which stretch of a present a [`phase`] is: making and submitting the copy
/// of the title's picture, frame generation as a whole, and the swap chain's
/// own `Present` call (inside frame generation too, when it generates).
pub(crate) const LAYER: usize = 0;
pub(crate) const GENERATED: usize = 1;
pub(crate) const PRESENT: usize = 2;

/// Microseconds of our presents spent in each [`phase`], since the start.
/// A present is the title's call into our swap chain, so its time can also
/// be the driver's: the phases are what tells a `Present` that took five
/// seconds from the copying and submitting before it.
static PHASES: [std::sync::atomic::AtomicU64; 3] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 3];

/// One present spent `taken` in `phase` ([`LAYER`], [`GENERATED`],
/// [`PRESENT`]).
pub(crate) fn phase(index: usize, taken: Duration) {
    if let Some(c) = PHASES.get(index) {
        c.fetch_add(taken.as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    }
}

fn phases() -> [u64; 3] {
    std::array::from_fn(|i| PHASES[i].load(std::sync::atomic::Ordering::Relaxed))
}

/// What a frame is charged for, from the counters a release build keeps:
/// the six [`crate::host::charges`] (microseconds preparing submissions,
/// microseconds waiting for the card, nanoseconds and bytes of the title's
/// memory copies, microseconds and bytes copying back), the microseconds
/// title threads spent waiting for pipelines ([`crate::pipeline::waited_us`])
/// and the reclaims of the card's memory ([`crate::cardmem`]).
#[derive(Clone, Copy, Default)]
struct Costs {
    prep_us: u64,
    wait_us: u64,
    copy_ns: u64,
    copy_bytes: u64,
    back_us: u64,
    back_bytes: u64,
    pipeline_wait_us: u64,
    reclaims: u64,
    reclaim_us: u64,
    /// Calls of `crate::host::prefetch` the system took, and the bytes they
    /// named (cold title memory brought in ahead of the copies).
    prefetched_calls: u64,
    prefetched_bytes: u64,
    /// Microseconds of ours in each [`phase`] of a present.
    layer_us: u64,
    generated_us: u64,
    present_us: u64,
    /// Microseconds waited to take the submission lock, by place
    /// ([`crate::queue::RELEASERS`]).
    submission_lock: [u64; 5],
    /// Microseconds of [`Self::prep_us`] that stood waiting for the lock a
    /// submission holds from its preparing to its copy-back: another
    /// thread's submission, not work of this frame's own
    /// ([`crate::host::submitted_wait_us`]).
    submitted_wait_us: u64,
}

impl Costs {
    fn now() -> Self {
        let c = crate::host::charges();
        let p = phases();
        Self {
            prep_us: c[0],
            wait_us: c[1],
            copy_ns: c[2],
            copy_bytes: c[3],
            back_us: c[4],
            back_bytes: c[5],
            pipeline_wait_us: crate::pipeline::waited_us(),
            reclaims: crate::cardmem::reclaims(),
            reclaim_us: crate::cardmem::reclaim_us(),
            prefetched_calls: crate::host::prefetched()[0],
            prefetched_bytes: crate::host::prefetched()[1],
            layer_us: p[LAYER],
            generated_us: p[GENERATED],
            present_us: p[PRESENT],
            submitted_wait_us: crate::host::submitted_wait_us(),
            submission_lock: crate::queue::release_waited_read(),
        }
    }

    fn since(self, before: Self) -> Self {
        Self {
            prep_us: self.prep_us.saturating_sub(before.prep_us),
            wait_us: self.wait_us.saturating_sub(before.wait_us),
            copy_ns: self.copy_ns.saturating_sub(before.copy_ns),
            copy_bytes: self.copy_bytes.saturating_sub(before.copy_bytes),
            back_us: self.back_us.saturating_sub(before.back_us),
            back_bytes: self.back_bytes.saturating_sub(before.back_bytes),
            pipeline_wait_us: self.pipeline_wait_us.saturating_sub(before.pipeline_wait_us),
            reclaims: self.reclaims.saturating_sub(before.reclaims),
            reclaim_us: self.reclaim_us.saturating_sub(before.reclaim_us),
            prefetched_calls: self.prefetched_calls.saturating_sub(before.prefetched_calls),
            prefetched_bytes: self.prefetched_bytes.saturating_sub(before.prefetched_bytes),
            layer_us: self.layer_us.saturating_sub(before.layer_us),
            generated_us: self.generated_us.saturating_sub(before.generated_us),
            present_us: self.present_us.saturating_sub(before.present_us),
            submitted_wait_us: self.submitted_wait_us.saturating_sub(before.submitted_wait_us),
            submission_lock: std::array::from_fn(|i| {
                self.submission_lock[i].saturating_sub(before.submission_lock[i])
            }),
        }
    }
}

/// What the machine did during a frame, beside what our own counters charge:
/// the processor time of the thread that presents (the title's own frame is
/// that thread's), of every thread of the process together, and what the
/// process read, wrote and faulted in. A 600 ms frame in which the presenting
/// thread used 4 ms of the processor was not the title computing: the system
/// was not running it, or it waited inside the kernel — paging, the driver,
/// the disk — and the kernel's share of that processor time and the bytes
/// read tell the two apart.
///
/// Read at every present, three calls that do not leave the kernel; `None`
/// where the system does not answer, and then the line says nothing of it.
#[derive(Clone, Copy, Default)]
struct Machine {
    /// The presenting thread's processor time, user and kernel.
    self_user_us: u64,
    self_kernel_us: u64,
    /// Every thread of the process, user and kernel.
    all_user_us: u64,
    all_kernel_us: u64,
    /// Bytes the process read and wrote, the faults it took, and of those
    /// the ones the layer's own read-only guards answered
    /// ([`crate::watch::faults`]).
    read: u64,
    write: u64,
    faults: u64,
    guard_faults: u64,
}

impl Machine {
    /// What the machine has done so far; `None` if it will not say.
    fn now() -> Option<Self> {
        #[cfg(windows)]
        {
            machine_now()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// What it did between two reads: a counter that went backwards is
    /// nothing this frame did, as with [`Costs::since`].
    fn since(self, before: Self) -> Self {
        Self {
            self_user_us: self.self_user_us.saturating_sub(before.self_user_us),
            self_kernel_us: self.self_kernel_us.saturating_sub(before.self_kernel_us),
            all_user_us: self.all_user_us.saturating_sub(before.all_user_us),
            all_kernel_us: self.all_kernel_us.saturating_sub(before.all_kernel_us),
            read: self.read.saturating_sub(before.read),
            write: self.write.saturating_sub(before.write),
            faults: self.faults.saturating_sub(before.faults),
            guard_faults: self.guard_faults.saturating_sub(before.guard_faults),
        }
    }

    /// The presenting thread's processor time, both kinds.
    fn mine_us(self) -> u64 {
        self.self_user_us.saturating_add(self.self_kernel_us)
    }

    /// Every thread of the process together.
    fn all_us(self) -> u64 {
        self.all_user_us.saturating_add(self.all_kernel_us)
    }
}

/// The thread of the present now running, and when it presented, as
/// milliseconds from [`EPOCH`]: read without a lock by the stall observer and
/// by the pipeline workers, which park while a frame is long in flight
/// ([`frame_in_flight`]). Both are stored in turn, the time first.
static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
static PRESENT_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PRESENT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Marks `now` as the present of this thread.
fn presented_at(thread: u32, now: Instant) {
    use std::sync::atomic::Ordering::SeqCst;
    let epoch = *EPOCH.get_or_init(|| now);
    let ms = u64::try_from(now.saturating_duration_since(epoch).as_millis()).unwrap_or(u64::MAX);
    PRESENT_MS.store(ms, SeqCst);
    PRESENT_THREAD.store(thread, SeqCst);
}

/// The thread of the last present and when, if one has been presented.
pub(crate) fn presenting() -> Option<(u32, Instant)> {
    use std::sync::atomic::Ordering::SeqCst;
    let thread = PRESENT_THREAD.load(SeqCst);
    if thread == 0 {
        return None;
    }
    let epoch = *EPOCH.get()?;
    let at = epoch + std::time::Duration::from_millis(PRESENT_MS.load(SeqCst));
    Some((thread, at))
}

/// How long the frame now running has been running, as last marked: the
/// title loading a world keeps one frame in flight for a second or more
/// while it reads, and a pipeline nobody waits for is worth no core of it.
pub(crate) fn frame_in_flight() -> Option<std::time::Duration> {
    let (_, at) = presenting()?;
    Some(at.elapsed())
}

/// What `thread` waits on, from the system's own wait chain: the lock or
/// object, and the thread that holds it, in the order that thread waits. A
/// frame of 1.5 s in which the presenting thread used 15 ms of the processor
/// was that thread blocked on something, and this names it.
pub(crate) fn waits_on(thread: u32) -> String {
    #[cfg(windows)]
    {
        waits_on_windows(thread)
    }
    #[cfg(not(windows))]
    {
        let _ = thread;
        "no wait chain on this system".to_owned()
    }
}

#[cfg(windows)]
#[expect(
    non_upper_case_globals,
    reason = "the names are the system's own constants, matched as such"
)]
fn waits_on_windows(thread: u32) -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        CloseThreadWaitChainSession, GetThreadWaitChain, OpenThreadWaitChainSession, WCT_MAX_NODE_COUNT,
        WCT_OUT_OF_PROC_FLAG, WAITCHAIN_NODE_INFO, WctCriticalSectionType, WctMutexType, WctStatusAbandoned,
        WctStatusBlocked, WctStatusError, WctStatusNoAccess, WctStatusNotOwned, WctStatusOwned, WctStatusPidOnly,
        WctStatusPidOnlyRpcss, WctStatusRunning, WctStatusUnknown, WctThreadType,
    };
    /// A node's wait, as far as this module reads it.
    #[expect(
        non_upper_case_globals,
        reason = "the names are the system's own constants, matched as such"
    )]
    fn status(what: i32) -> &'static str {
        match what {
            WctStatusBlocked => "blocked",
            WctStatusRunning => "running",
            WctStatusNoAccess => "no access to it",
            WctStatusPidOnly => "on another process",
            WctStatusPidOnlyRpcss => "on another process (rpcss)",
            WctStatusOwned => "held",
            WctStatusNotOwned => "not held",
            WctStatusAbandoned => "abandoned",
            WctStatusUnknown => "unknown",
            WctStatusError => "an error",
            _ => "not executing",
        }
    }
    // SAFETY: a synchronous session, closed below; the node array is ours and
    // `count` starts at its length, as the call documents.
    unsafe {
        let session = OpenThreadWaitChainSession(0, None);
        if session.is_null() {
            return format!("the system would not open a wait chain to say what thread {thread} waits on");
        }
        let mut nodes: [WAITCHAIN_NODE_INFO; WCT_MAX_NODE_COUNT as usize] =
            std::array::from_fn(|_| WAITCHAIN_NODE_INFO::default());
        let mut count = WCT_MAX_NODE_COUNT;
        let mut cycle = 0;
        let read = GetThreadWaitChain(
            session,
            0,
            WCT_OUT_OF_PROC_FLAG,
            thread,
            &mut count,
            nodes.as_mut_ptr(),
            &mut cycle,
        );
        CloseThreadWaitChainSession(session);
        if read == 0 || count == 0 {
            return format!("the wait chain of thread {thread} could not be read");
        }
        let mut parts = vec![format!("thread {thread} waits on")];
        for node in nodes.iter().take(count as usize) {
            if node.ObjectType == WctThreadType {
                let info = node.Anonymous.ThreadObject;
                parts.push(format!(
                    "thread {} of process {} ({} for {} ms, {} context switches)",
                    info.ThreadId,
                    info.ProcessId,
                    status(node.ObjectStatus),
                    info.WaitTime,
                    info.ContextSwitches,
                ));
            } else {
                let info = node.Anonymous.LockObject;
                let name: String = info
                    .ObjectName
                    .iter()
                    .take_while(|&&unit| unit != 0)
                    .map(|&unit| char::from_u32(u32::from(unit)).unwrap_or('?'))
                    .collect();
                let kind = match node.ObjectType {
                    WctCriticalSectionType => "a critical section",
                    WctMutexType => "a mutex",
                    _ => "a lock",
                };
                parts.push(format!("{kind} {:?} ({})", name, status(node.ObjectStatus)));
            }
        }
        if cycle != 0 {
            parts.push("(the chain is a cycle)".to_owned());
        }
        parts.join(" → ")
    }
}

/// The calling thread's id, the same number the stall dump names threads by.
fn current_thread() -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: a plain call; the id of the calling thread.
        unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// [`Machine::now`] from the kernel's own counters: this thread's times
/// (`GetThreadTimes`), the process's (`GetProcessTimes`), its transfers
/// (`GetProcessIoCounters`) and its page faults (`K32GetProcessMemoryInfo`).
#[cfg(windows)]
fn machine_now() -> Option<Machine> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, GetProcessIoCounters, GetProcessTimes, GetThreadTimes, IO_COUNTERS,
    };
    /// `FILETIME` as microseconds, as `copystat` reads them: 100 ns units.
    fn micros(t: FILETIME) -> u64 {
        ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) / 10
    }
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own thread and four valid out pointers.
    let mine = unsafe { GetThreadTimes(GetCurrentThread(), &mut created, &mut exited, &mut kernel, &mut user) };
    if mine == 0 {
        return None;
    }
    let (self_user_us, self_kernel_us) = (micros(user), micros(kernel));
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own process and four valid out pointers.
    let all = unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    // The presenting thread's own time is a floor of the process's, should
    // the process's not be answered: a process's time is never less.
    let (all_user_us, all_kernel_us) = if all != 0 {
        (micros(user).max(self_user_us), micros(kernel).max(self_kernel_us))
    } else {
        (self_user_us, self_kernel_us)
    };
    let mut io = IO_COUNTERS::default();
    let mut read = 0;
    let mut write = 0;
    // SAFETY: a well-formed out structure of ours.
    if unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut io) } != 0 {
        read = io.ReadTransferCount;
        write = io.WriteTransferCount;
    }
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let mut faults = 0;
    // SAFETY: a sized structure of ours; a system filling only part of it
    // leaves the rest as zeroed here.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) } != 0 {
        faults = u64::from(counters.PageFaultCount);
    }
    Some(Machine {
        self_user_us,
        self_kernel_us,
        all_user_us,
        all_kernel_us,
        read,
        write,
        faults,
        guard_faults: crate::watch::faults(),
    })
}

/// The finer counters of [`crate::copystat`], kept only in a build with
/// `diagnostics`: how long a frame spent waiting for the card by the length
/// of each wait, and every stretch of a frame's wall time (after a present
/// until the first list call, until the first submission, and the title's
/// own frame waits).
#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy, Default)]
struct Deep {
    until_record: u64,
    until_submit: u64,
    tail: u64,
    card_2_to_8: u64,
    card_2_to_8_us: u64,
    card_8_to_32: u64,
    card_8_to_32_us: u64,
    card_over_32: u64,
    card_over_32_us: u64,
    copies: u64,
    refreshes: u64,
    whole_us: u64,
    watch_us: u64,
    sparse_us: u64,
    run_us: u64,
    snapshot_us: u64,
    back_sync_us: u64,
    pace_us: u64,
    guard_us: u64,
}

#[cfg(feature = "diagnostics")]
impl Deep {
    fn now() -> Self {
        Self {
            until_record: count(C::UntilRecordUs),
            until_submit: count(C::UntilSubmitUs),
            tail: count(C::TailUs),
            card_2_to_8: count(C::Card2To8),
            card_2_to_8_us: count(C::Card2To8Us),
            card_8_to_32: count(C::Card8To32),
            card_8_to_32_us: count(C::Card8To32Us),
            card_over_32: count(C::CardOver32),
            card_over_32_us: count(C::CardOver32Us),
            copies: count(C::Copies),
            refreshes: count(C::Refreshes),
            whole_us: count(C::WholeUs),
            watch_us: count(C::WatchUs),
            sparse_us: count(C::SparseUs),
            run_us: count(C::RunUs),
            snapshot_us: count(C::SnapshotUs),
            back_sync_us: count(C::BackSyncUs),
            pace_us: count(C::PaceUs),
            guard_us: count(C::GuardUs),
        }
    }

    fn since(self, before: Self) -> Self {
        Self {
            until_record: self.until_record.saturating_sub(before.until_record),
            until_submit: self.until_submit.saturating_sub(before.until_submit),
            tail: self.tail.saturating_sub(before.tail),
            card_2_to_8: self.card_2_to_8.saturating_sub(before.card_2_to_8),
            card_2_to_8_us: self.card_2_to_8_us.saturating_sub(before.card_2_to_8_us),
            card_8_to_32: self.card_8_to_32.saturating_sub(before.card_8_to_32),
            card_8_to_32_us: self.card_8_to_32_us.saturating_sub(before.card_8_to_32_us),
            card_over_32: self.card_over_32.saturating_sub(before.card_over_32),
            card_over_32_us: self.card_over_32_us.saturating_sub(before.card_over_32_us),
            copies: self.copies.saturating_sub(before.copies),
            refreshes: self.refreshes.saturating_sub(before.refreshes),
            whole_us: self.whole_us.saturating_sub(before.whole_us),
            watch_us: self.watch_us.saturating_sub(before.watch_us),
            sparse_us: self.sparse_us.saturating_sub(before.sparse_us),
            run_us: self.run_us.saturating_sub(before.run_us),
            snapshot_us: self.snapshot_us.saturating_sub(before.snapshot_us),
            back_sync_us: self.back_sync_us.saturating_sub(before.back_sync_us),
            pace_us: self.pace_us.saturating_sub(before.pace_us),
            guard_us: self.guard_us.saturating_sub(before.guard_us),
        }
    }
}

/// The counters of one present: what a frame's time is made of.
#[derive(Clone, Copy)]
struct Counts {
    costs: Costs,
    #[cfg(feature = "diagnostics")]
    deep: Deep,
}

impl Counts {
    fn now() -> Self {
        #[cfg(feature = "diagnostics")]
        {
            Self { costs: Costs::now(), deep: Deep::now() }
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            Self { costs: Costs::now() }
        }
    }

    fn since(self, before: Self) -> Self {
        #[cfg(feature = "diagnostics")]
        {
            Self { costs: self.costs.since(before.costs), deep: self.deep.since(before.deep) }
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            Self { costs: self.costs.since(before.costs) }
        }
    }
}

/// The counters of one frame's work, each already a difference.
type Delta = Counts;

/// The last present, and the longest frame said far.
struct Watch {
    at: Instant,
    counts: Counts,
    /// What the machine had done at that present ([`Machine`]).
    machine: Option<Machine>,
    /// The length of the frame before this one, for the comparison a rate
    /// hides: a 926 ms frame says little without the 44 ms ones around it.
    before_ms: f64,
    /// The thread of the present before, so a frame presented by another
    /// thread than that one is said as such: its own processor time then says
    /// nothing of the frame, since that thread did not present it.
    thread: u32,
    /// The longest frame since the line before it, and how many were said
    /// since then.
    longest: f64,
    said: u64,
    /// The last thread dump.
    dumped: Option<Instant>,
    /// The title's pages given back to the system as of this present
    /// (`crate::mips::given_up_bytes`), so a frame's faults can be laid
    /// against the pages that were taken out of the working set before it.
    given_up: u64,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

/// [`crate::shadow::copy_us`] and [`crate::host::step_us`] at the previous
/// line: what the preparation of a submission took between two lines, by the
/// kind of step and by the way title memory was copied, in the line's own
/// words.
static PREPARING_SEEN: Mutex<([u64; 5], [u64; 6])> = Mutex::new(([0; 5], [0; 6]));

/// A frame was presented at `now`: says the line if it came too long after
/// the present before it.
pub(crate) fn present(now: Instant) {
    // Marked whether or not the hitches are said: the stall observer's
    // wait chain and the pipeline workers' gate both read it.
    let thread = current_thread();
    presented_at(thread, now);
    let threshold = threshold_ms();
    if threshold <= 0.0 {
        return;
    }
    let now_counts = Counts::now();
    // Cheap, and three calls that stay in the kernel: what the machine spent
    // on the frame is what tells a title busy from one not running at all.
    let machine = Machine::now();
    // Held across the line: a second presenter (one is the rule) waits, and
    // the frame that waits is measured from the same present as before.
    let Ok(mut guard) = WATCH.lock() else { return };
    let Some(before) = guard.as_mut() else {
        *guard = Some(Watch {
            at: now,
            counts: now_counts,
            machine,
            before_ms: 0.0,
            thread,
            longest: 0.0,
            said: 0,
            dumped: None,
            given_up: crate::mips::given_up_bytes(),
        });
        return;
    };
    let took = now.saturating_duration_since(before.at).as_secs_f64() * 1e3;
    // What this present call itself took, and so what the frame spent
    // outside it: the title's own work, or the system not running it.
    let ours = inside().map(|d| d.as_secs_f64() * 1e3).unwrap_or(0.0);
    let d = now_counts.since(before.counts);
    // What the machine did between that present and this one, when both
    // reads were answered.
    let spent = match (machine, before.machine) {
        (Some(after), Some(before)) => Some(after.since(before)),
        _ => None,
    };
    let previous_ms = before.before_ms;
    let previous_thread = before.thread;
    // The title's pages taken out of the working set since the last present:
    // each of them is a fault the next touch of it pays.
    let given_total = crate::mips::given_up_bytes();
    let given = given_total.saturating_sub(before.given_up);
    before.given_up = given_total;
    before.counts = now_counts;
    before.machine = machine;
    before.at = now;
    before.before_ms = took;
    before.thread = thread;
    if took < threshold {
        return;
    }
    before.longest = before.longest.max(took);
    let said = before.said + 1;
    before.said = said;
    let longest = before.longest;
    let say_threads = std::env::var("SHADEX_HITCH_SAY").map_or(true, |v| v.trim() != "0")
        && took >= SAY_MS
        && before.dumped.is_none_or(|d| now.duration_since(d) >= SAY_EVERY);
    if say_threads {
        before.dumped = Some(now);
    }
    drop(guard);
    let text = line(took, previous_ms, said, longest, ours, &d, spent, (previous_thread, thread), given);
    tracing::warn!("{text}");
    append(&text);
    if say_threads {
        crate::stall::say(&format!("a frame of {took:.0} ms (frame {})", crate::frame::current()));
    }
}

/// Appends a hitch line to the file of its own, written and flushed at
/// once (see the module comment). Silent on any failure: a missing folder
/// must never cost a frame.
fn append(text: &str) {
    static PATH: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    let Some(path) = PATH.get_or_init(|| {
        use std::path::PathBuf;
        if let Some(given) = std::env::var_os("SHADEX_HITCH_LOG") {
            return Some(PathBuf::from(given));
        }
        // Beside the data folder the launcher gives us: `<Larp>\data` ->
        // `<Larp>\logs\hitch.log`.
        let data = std::env::var_os("SHADEX_DATA_DIR")?;
        let root = PathBuf::from(data).parent()?.to_path_buf();
        let logs = root.join("logs");
        let _ = std::fs::create_dir_all(&logs);
        Some(logs.join("hitch.log"))
    }) else {
        return;
    };
    let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(path) else {
        return;
    };
    use std::io::Write;
    let at = chrono_free_stamp();
    let _ = writeln!(file, "{at} {text}");
    let _ = file.flush();
}

/// The wall clock as `+<secs since the epoch>.<millis>`, without a date
/// library: the line needs an order, and the run's log has the dates.
fn chrono_free_stamp() -> String {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => format!("+{}.{:03}", d.as_secs(), d.subsec_millis()),
        Err(_) => "+0.000".to_owned(),
    }
}

/// The line of a frame of `took` ms, after one of `before_ms`, the `said`-th
/// since the last line (its longest `longest`), `ours` of it inside our own
/// present call, with `d` the work the counters saw.
fn line(
    took: f64,
    before_ms: f64,
    said: u64,
    longest: f64,
    ours: f64,
    d: &Delta,
    spent: Option<Machine>,
    threads: (u32, u32),
    given: u64,
) -> String {
    let ms = |us: u64| us as f64 / 1e3;
    // The counters of a submission's own preparation are nanoseconds (most
    // copies' refreshes find nothing written and take well under a
    // microsecond), and were printed as if microseconds: a line read 1000x
    // too large, "preparing submissions 812.2 ms" for 0.81 ms of work.
    let nanos = |ns: u64| ns as f64 / 1e6;
    let card = crate::cardmem::figures();
    let (drawn, dropped) = (crate::draw::drawn(), crate::draw::dropped_now());
    let making = crate::pipeline::making();
    let c = d.costs;
    let outside = (took - ours).max(0.0);
    let mut parts = vec![format!(
        "hitch #{said} since the last line (its longest {longest:.1} ms): the frame took {took:.1} ms, the one before \
         it {before_ms:.1} ms; {ours:.1} ms of it in our present call and {outside:.1} ms outside it (the title's own \
         frame, or the system not running it — the stall dump's thread states tell the two apart)"
    )];
    parts.push(format!(
        "waiting for the card {:.1} ms, a pipeline being made {:.1} ms, preparing submissions {:.1} ms (all threads)",
        ms(c.wait_us),
        ms(c.pipeline_wait_us),
        nanos(c.prep_us),
    ));
    {
        // Of the preparing, which kind of step took it, and in the copying of
        // title memory, how it was copied (since the previous line, which is
        // the frame that stalled when the line says one frame).
        let mut seen = PREPARING_SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let steps_now = crate::host::step_us();
        let copy_now = crate::shadow::copy_us();
        let (steps_was, copy_was) = std::mem::replace(&mut *seen, (steps_now, copy_now));
        let d = |now: &[u64; 5], was: [u64; 5]| -> [f64; 5] {
            std::array::from_fn(|i| now[i].saturating_sub(was[i]) as f64)
        };
        let s = d(&steps_now, steps_was);
        let cd: Vec<f64> = copy_now.iter().zip(copy_was).map(|(&a, b)| a.saturating_sub(b) as f64).collect();
        // Before the first line there is no previous read: the totals are
        // since the process started, and the line says so.
        let first = steps_was == [0; 5];
        if s.iter().any(|&v| v >= 1e6) {
            parts.push(format!(
                "{}of the preparing: {:.1} ms copying the title's memory into our buffers, {:.1} ms filling them, \
                 {:.1} ms in the title's own calls, {:.1} ms refreshing the title's copies (with the write watch's \
                 asking), {:.1} ms in other steps",
                if first { "since the process started, and " } else { "" },
                nanos(s[0] as u64),
                nanos(s[1] as u64),
                nanos(s[2] as u64),
                nanos(s[4] as u64),
                nanos(s[3] as u64),
            ));
        }
        if cd.iter().any(|&v| v >= 1e6) {
            parts.push(format!(
                "of that refreshing, the reading of the title's memory: {:.1} ms for {} MB of pages the write \
                 watch named written, {:.1} ms for {} MB copied whole in {} spans (memory that cannot be write-watched, \
                 so every refresh of it reads all of it), {:.1} ms asking the write watch for those pages",
                nanos(cd[0] as u64),
                cd[1] / 1e6,
                nanos(cd[2] as u64),
                cd[3] / 1e6,
                cd[5],
                nanos(cd[4] as u64),
            ));
        }
    }
    if c.submitted_wait_us >= 1_000 {
        // Of the preparing above, this much was not this frame's own work:
        // another thread's submission held the lock across its preparing
        // and copy-back (`Host::submitted`).
        parts.push(format!(
            "of the preparing, {:.1} ms stood waiting for another thread's submission to give the lock up",
            ms(c.submitted_wait_us),
        ));
    }
    {
        // The lock every sending thread shares (`queue::RELEASING`): a
        // present that waits here waits for another thread's whole pass.
        let w = &c.submission_lock;
        let who = crate::queue::RELEASERS;
        parts.push(format!(
            "waiting to take the submission lock: {} {:.1} ms, {} {:.1} ms, {} {:.1} ms",
            who[1],
            ms(w[1]),
            who[0],
            ms(w[0]),
            who[2],
            ms(w[2]),
        ));
    }
    if let Some(m) = spent {
        // Who filled the frame is the question the outside time leaves open:
        // the processor time of the thread that presents (the title's frame
        // is that thread's) answers it, and with it the kernel's share and
        // what the process read.
        let (before_thread, thread) = threads;
        let moved = before_thread != 0 && before_thread != thread;
        let mine = m.mine_us() as f64 / 1e3;
        let user = m.self_user_us as f64 / 1e3;
        let kernel = m.self_kernel_us as f64 / 1e3;
        let all = m.all_us() as f64 / 1e3;
        let outside = (took - ours).max(0.0);
        let verdict = if moved {
            "another thread presented this frame than the one before it, so the processor time above is of the new \
             one only: the frame itself was worked on the thread that presented before (the title entering its \
             first world, or a load screen of its own)"
                .to_owned()
        } else if m.guard_faults > 10_000 && m.guard_faults * 2 > m.faults {
            "most of those faults were the layer's own read-only guards on title memory, each answered by the \
             guards' handler before the title's write went in: that is our cost in this frame, not the title's \
             (guards: hot blocks rest unguarded, SHADEX_GUARD_HOT)"
                .to_owned()
        } else if all >= 0.5 * took && mine < 0.25 * all {
            "other threads of the process filled it, not the one that presents: the title's frame itself was not what \
             took them"
                .to_owned()
        } else if outside >= 100.0 && mine < 0.10 * took {
            "the thread that presents used almost none of the processor in that frame, and it kept presenting: it \
             was blocked on something of the process, not run out of the processor (a higher priority would not move \
             it)"
                .to_owned()
        } else if kernel > user.max(1.0) && kernel > 0.25 * took {
            "most of the presenting thread's processor time was the kernel's: paging, the driver, or the disk"
                .to_owned()
        } else if user > 0.6 * took {
            "the title's own frame ran on that thread: that was its own work, not ours".to_owned()
        } else {
            "nothing of ours and no single cost above explains it: see the thread dump".to_owned()
        };
        parts.push(format!(
            "the thread that presents (id {thread}) used {mine:.1} ms of the processor in that frame ({user:.1} ms \
             of it in the title's code, {kernel:.1} ms with the kernel's: paging, the driver, the disk), every thread \
             of the process together {all:.1} ms ({:.1} cores kept busy: the title's own and ours), the process read \
             {:.1} MB and wrote {:.1} MB and took {} faults ({} of them the layer's own guards) — {verdict}",
            all / took.max(0.001),
            m.read as f64 / 1e6,
            m.write as f64 / 1e6,
            m.faults,
            m.guard_faults,
        ));
    }
    if given > 0 {
        parts.push(format!(
            "of the title's pages, {:.1} MB were taken out of the process's working set before this frame, so a \
             fault the next time each is touched (that is what DiscardVirtualMemory does, and it was done to every \
             streamed resource placed; SHADEX_GIVE_UP_PAGES=1 asks for it)",
            given as f64 / 1e6,
        ));
    }
    #[cfg(feature = "diagnostics")]
    {
        let s = &d.deep;
        parts.push(format!(
            "after the present {:.1} ms until the first list call, {:.1} ms until the first submission and {:.1} ms \
             from the last submission to it; waiting for the card {:.1} ms in {} waits over 32 ms, {:.1} ms in {} of \
             8-32 ms and {:.1} ms in {} of 2-8 ms",
            ms(s.until_record),
            ms(s.until_submit),
            ms(s.tail),
            ms(s.card_over_32_us),
            s.card_over_32,
            ms(s.card_8_to_32_us),
            s.card_8_to_32,
            ms(s.card_2_to_8_us),
            s.card_2_to_8,
        ));
    }
    parts.push(format!(
        "of a present of ours: {:.1} ms making and submitting the copy of the picture, {:.1} ms generating frames, \
         {:.1} ms in the swap chain's own Present call (the driver's, and one of the two places a frame of seconds \
         is spent)",
        ms(c.layer_us),
        ms(c.generated_us),
        ms(c.present_us),
    ));
    parts.push(format!(
        "the title's own memory copied {:.1} ms in {:.1} MB, refreshed {} times; copying back {:.1} ms in {:.1} MB; \
         cold ranges named ahead {} times, {:.1} MB",
        c.copy_ns as f64 / 1e6,
        c.copy_bytes as f64 / 1e6,
        {
            #[cfg(feature = "diagnostics")]
            let n = d.deep.refreshes;
            #[cfg(not(feature = "diagnostics"))]
            let n = 0;
            n
        },
        ms(c.back_us),
        c.back_bytes as f64 / 1e6,
        c.prefetched_calls,
        c.prefetched_bytes as f64 / 1e6,
    ));
    #[cfg(feature = "diagnostics")]
    {
        let s = &d.deep;
        parts.push(format!(
            "of the title's memory, copies {}; memory copied whole {:.1} ms, the write watch {:.1} ms, around \
             unmapped pages {:.1} ms, lists run {:.1} ms, snapshots {:.1} ms, the merge after the card {:.1} ms, \
             guarding views {:.1} ms, the title's own frame waits slept {:.1} ms",
            s.copies,
            ms(s.whole_us),
            ms(s.watch_us),
            ms(s.sparse_us),
            ms(s.run_us),
            ms(s.snapshot_us),
            ms(s.back_sync_us),
            ms(s.guard_us),
            ms(s.pace_us),
        ));
    }
    match card {
        Some(f) => parts.push(format!(
            "reclaims of the card's memory {:.1} ms in {}; the card's own memory in use {} MB of a budget of {} MB, \
             its target {} MB ({} by {} MB); {} draws, {} dropped, {} pipelines being made",
            ms(c.reclaim_us),
            c.reclaims,
            f.used >> 20,
            f.budget >> 20,
            f.target() >> 20,
            if f.used > f.target() { "over" } else { "under" },
            f.used.abs_diff(f.target()) >> 20,
            drawn,
            dropped,
            making,
        )),
        None => parts.push(format!(
            "reclaims of the card's memory {:.1} ms in {}; the system reports no card figures; {} draws, {} dropped, \
             {} pipelines being made",
            ms(c.reclaim_us),
            c.reclaims,
            drawn,
            dropped,
            making,
        )),
    }
    parts.join("; ")
}

/// The milliseconds after a present below which the line is not said
/// (`SHADEX_HITCH_MS`, 120 by default; 0: never).
fn threshold_ms() -> f64 {
    static MS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *MS.get_or_init(|| parse_threshold(std::env::var("SHADEX_HITCH_MS").ok().as_deref()))
}

/// `SHADEX_HITCH_MS`'s value trimmed like the other environment numbers:
/// `set SHADEX_HITCH_MS=0 && ...` in cmd keeps the space, and a padded `0`
/// must still turn the line off.
fn parse_threshold(value: Option<&str>) -> f64 {
    match value.map(str::trim) {
        None | Some("") => 120.0,
        Some(text) => text.parse::<f64>().map_or(120.0, |ms| if ms.is_finite() && ms > 0.0 { ms } else { 0.0 }),
    }
}

/// The frames said since the last call and the longest of them, taken so a
/// line reports its own seconds and not the run's.
pub(crate) fn take_summary() -> (u64, f64) {
    match WATCH.lock() {
        Ok(mut w) => match w.as_mut() {
            Some(w) => {
                let longest = std::mem::take(&mut w.longest);
                (std::mem::take(&mut w.said), longest)
            }
            None => (0, 0.0),
        },
        Err(_) => (0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::{Costs, Counts, parse_threshold};

    /// Two presents reading the same counters, one with `copies` of work
    /// behind it, as the fields they charge differ by.
    fn delta(after: Costs, before: Costs) -> Costs {
        let at = |c: Costs| Counts { costs: c };
        let d = at(after).since(at(before));
        d.costs
    }

    #[test]
    fn the_threshold_defaults_to_120_ms_and_a_padded_zero_turns_it_off() {
        assert_eq!(parse_threshold(None), 120.0);
        assert_eq!(parse_threshold(Some("")), 120.0);
        assert_eq!(parse_threshold(Some("250")), 250.0);
        assert_eq!(parse_threshold(Some(" 250 ")), 250.0);
        assert_eq!(parse_threshold(Some("120.5")), 120.5);
        // A padded 0 still turns it off, as SHADEX_STALL_S does.
        assert_eq!(parse_threshold(Some("0 ")), 0.0);
        // Anything that is not a number keeps the default.
        assert_eq!(parse_threshold(Some("soon")), 120.0);
        assert_eq!(parse_threshold(Some("-4")), 0.0);
        assert_eq!(parse_threshold(Some("inf")), 0.0);
    }

    #[test]
    fn the_presenting_thread_is_raised_unless_asked_not_to() {
        // Raised by default: a present that finds every core busy must still
        // be run, or a compile storm shows as a frame of seconds.
        assert_eq!(super::parse_presenter_priority(None), (true, false));
        assert_eq!(super::parse_presenter_priority(Some("")), (true, false));
        assert_eq!(super::parse_presenter_priority(Some("above")), (true, false));
        assert_eq!(super::parse_presenter_priority(Some(" HIGHEST ")), (true, true));
        assert_eq!(super::parse_presenter_priority(Some("normal")), (false, false));
        assert_eq!(super::parse_presenter_priority(Some("0")), (false, false));
    }

    #[test]
    fn the_machine_counters_behind_a_frame_never_go_backwards() {
        // As with the costs: a counter read that went backwards (a wrapped
        // total, a process that changed under us) is nothing this frame did.
        let before = super::Machine {
            self_user_us: 900_000,
            self_kernel_us: 40_000,
            all_user_us: 3_000_000,
            all_kernel_us: 90_000,
            read: 40_000_000,
            write: 2_000_000,
            faults: 900,
            guard_faults: 400,
        };
        let after = super::Machine {
            self_user_us: 1_000,
            self_kernel_us: 500,
            all_user_us: 2_000_000,
            all_kernel_us: 100_000,
            read: 30_000_000,
            write: 2_100_000,
            faults: 950,
            guard_faults: 420,
        };
        let d = after.since(before);
        assert_eq!(d.self_user_us, 0);
        assert_eq!(d.self_kernel_us, 0);
        assert_eq!(d.all_user_us, 0);
        assert_eq!(d.all_kernel_us, 10_000);
        assert_eq!(d.read, 0);
        assert_eq!(d.write, 100_000);
        assert_eq!(d.faults, 50);
        assert_eq!(d.guard_faults, 20);
        // The two sums a line divides, and what the title's own frame used.
        assert_eq!(d.mine_us(), 0);
        assert_eq!(d.all_us(), 10_000);
    }

    #[test]
    fn a_counter_that_went_backwards_between_two_presents_counts_as_nothing() {
        // A counter that wrapped, or a run that reloaded it, is not work
        // this frame did: the difference saturates at nothing.
        let before = Costs { wait_us: 900_000, copy_ns: 40, ..Costs::default() };
        let after = Costs { wait_us: 1_000, copy_ns: 2, ..Costs::default() };
        let d = delta(after, before);
        assert_eq!(d.wait_us, 0);
        assert_eq!(d.copy_ns, 0);
        // Forwards, it is the difference.
        let d = delta(
            Costs { copy_ns: 42, pipeline_wait_us: 7, ..Costs::default() },
            Costs { copy_ns: 40, pipeline_wait_us: 2, ..Costs::default() },
        );
        assert_eq!(d.copy_ns, 2);
        assert_eq!(d.pipeline_wait_us, 5);
    }

    #[test]
    fn a_frame_is_charged_only_its_own_work_across_a_frame_rate_line() {
        // The frame line no longer sets the counters to 0 — it keeps its own
        // copy — so a present either side of a line still sees a real
        // difference and not a figure lost to the line.
        let at_line = Costs {
            prep_us: 12_000,
            wait_us: 8_000_000,
            copy_ns: 900_000_000,
            copy_bytes: 40_000_000,
            back_us: 4_000,
            back_bytes: 2_000_000,
            pipeline_wait_us: 300_000,
            reclaims: 40,
            reclaim_us: 90_000,
            ..Costs::default()
        };
        let after = Costs {
            prep_us: 12_500,
            wait_us: 8_000_050,
            copy_ns: 900_000_100,
            copy_bytes: 40_000_064,
            back_us: 4_002,
            back_bytes: 2_000_512,
            pipeline_wait_us: 300_050,
            reclaims: 41,
            reclaim_us: 90_100,
            ..Costs::default()
        };
        let d = delta(after, at_line);
        assert_eq!(d.prep_us, 500);
        assert_eq!(d.wait_us, 50);
        assert_eq!(d.copy_ns, 100);
        assert_eq!(d.copy_bytes, 64);
        assert_eq!(d.back_us, 2);
        assert_eq!(d.pipeline_wait_us, 50);
        assert_eq!(d.reclaims, 1);
        assert_eq!(d.reclaim_us, 100);
    }

    #[test]
    fn a_phase_of_a_present_is_charged_to_the_frame_it_was_in() {
        // The phases are absolute like the counters: a present that sat in
        // the driver's own call is told apart from one that only copied.
        let before = Counts::now();
        super::phase(super::PRESENT, std::time::Duration::from_millis(3));
        let after = Counts::now();
        let d = after.since(before);
        assert!(d.costs.present_us >= 3_000, "{} us", d.costs.present_us);
        // Seconds in the copy of the picture are not in the driver's call.
        assert_eq!(d.costs.layer_us, 0);
        // Ignored, not panicking: a phase index off the end is a bug, not a
        // crash in a present.
        super::phase(9, std::time::Duration::from_secs(1));
    }
}
