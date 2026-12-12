//! Process-wide state the implementations need.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

static MAIN_IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);

/// Records where the title's main image is mapped. The title expects
/// `GetModuleHandle(NULL)` and friends to return this, not our own exe.
pub fn set_main_image(base: usize) {
    MAIN_IMAGE_BASE.store(base, Ordering::Release);
}

pub fn main_image() -> Option<usize> {
    match MAIN_IMAGE_BASE.load(Ordering::Acquire) {
        0 => None,
        base => Some(base),
    }
}

/// The `SizeOfImage` of the image mapped at `base`.
pub(crate) fn image_size(base: usize) -> usize {
    // SAFETY: a mapped image keeps its headers: `e_lfanew` at 0x3c, and the
    // 64-bit optional header's `SizeOfImage` at NT headers + 0x50.
    unsafe {
        let nt = base + ((base + 0x3c) as *const u32).read_unaligned() as usize;
        ((nt + 0x50) as *const u32).read_unaligned() as usize
    }
}

/// Original file of each title image we mapped, by base address.
static IMAGE_PATHS: Mutex<Vec<(usize, PathBuf)>> = Mutex::new(Vec::new());

/// Records the file a title image was mapped from: the title asks for its
/// own path (`GetModuleFileName`) to find its data, and must not get our
/// cache copy.
pub fn set_image_path(base: usize, path: &Path) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut paths = IMAGE_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths.retain(|(b, _)| *b != base);
    paths.push((base, path));
}

/// Forgets a title image that was unmapped again.
pub fn forget_image(base: usize) {
    let mut paths = IMAGE_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths.retain(|(b, _)| *b != base);
}

pub fn image_path(base: usize) -> Option<PathBuf> {
    let paths = IMAGE_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths
        .iter()
        .find(|(b, _)| *b == base)
        .map(|(_, p)| p.clone())
}

/// The title image whose original file is called `file` (any case).
pub fn image_named(file: &str) -> Option<usize> {
    let paths = IMAGE_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths
        .iter()
        .find(|(_, p)| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(file)))
        .map(|(b, _)| *b)
}

/// Maps a title DLL the title loads itself (`LoadLibrary`) and returns its
/// base; `Ok(None)` if `file` is not one of the title's DLLs.
pub type TitleDllLoader = Box<dyn Fn(&str) -> Result<Option<usize>, String> + Send + Sync>;

static TITLE_DLL_LOADER: std::sync::OnceLock<TitleDllLoader> = std::sync::OnceLock::new();

/// Set once, by whoever mapped the title (it knows the folders and the
/// resolver); later calls are ignored.
pub fn set_title_dll_loader(loader: TitleDllLoader) {
    let _ = TITLE_DLL_LOADER.set(loader);
}

pub fn load_title_dll(file: &str) -> Result<Option<usize>, String> {
    TITLE_DLL_LOADER.get().map_or(Ok(None), |load| load(file))
}

/// What the title's manifest (`MicrosoftGame.config` beside its executable)
/// says about it, and where its persistent local storage lives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Title {
    pub id: u32,
    /// The store's product id (empty if the manifest has none).
    pub store_id: String,
    /// Persistent local storage: our folder for it and the title's quota.
    /// Game saves live beside it ([`Title::saves`]).
    pub storage: PathBuf,
    pub storage_bytes: u64,
}

impl Title {
    /// Id, store id and storage quota from the manifest (zero or empty
    /// where it has none); the storage folder is left for the caller.
    pub fn from_manifest(text: &str) -> Title {
        let elements = elements(text);
        let get = |path: &str| {
            elements
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, text)| text.as_str())
        };
        // The manifest may spell the id with a `0x` prefix or with spaces
        // inside it (`0x0000 1234`); both used to fail the parse and the
        // title silently became id 0.
        let id = get("Game/TitleId").and_then(|v| {
            let digits: String = v.chars().filter(|c| !c.is_whitespace()).collect();
            let digits = digits
                .strip_prefix("0x")
                .or_else(|| digits.strip_prefix("0X"))
                .unwrap_or(&digits);
            u32::from_str_radix(digits, 16).ok()
        });
        let storage_mb = get("Game/PersistentLocalStorage/SizeMB").and_then(|v| v.parse().ok());
        Title {
            id: id.unwrap_or(0),
            store_id: get("Game/StoreId").unwrap_or_default().to_owned(),
            storage: PathBuf::new(),
            // Saturating: `SizeMB * 1 MiB` wraps in u64 once SizeMB >= 2^44
            // (for example 2^44 wraps to 0). Clamp overflowing manifests to
            // the largest MiB-aligned value below u64::MAX.
            storage_bytes: storage_mb
                .unwrap_or(0_u64)
                .checked_mul(1_u64 << 20)
                .unwrap_or(u64::MAX & !((1_u64 << 20) - 1)),
        }
    }

    /// Where game saves live: next to persistent local storage, under the
    /// data directory, never the cache.
    pub fn saves(&self) -> PathBuf {
        self.storage.with_file_name("saves")
    }

    /// The layer's settings file for the title (`crate::settings`): beside
    /// the saves.
    pub fn settings_file(&self) -> PathBuf {
        self.storage.with_file_name("settings.ini")
    }
}

#[cfg(test)]
mod title_id_tests {
    use super::*;

    /// A `TitleId` spelled with a `0x` prefix (or with spaces inside it) is
    /// still the id it names, not 0.
    #[test]
    fn a_prefixed_or_spaced_title_id_is_the_id_it_names() {
        let prefixed = Title::from_manifest("<Game><TitleId>0x00001234</TitleId></Game>");
        assert_eq!(prefixed.id, 0x1234);
        assert_eq!(format!("{:08X}", prefixed.id), "00001234");

        let spaced = Title::from_manifest("<Game><TitleId>0x0000 1234</TitleId></Game>");
        assert_eq!(spaced.id, 0x1234);

        let upper = Title::from_manifest("<Game><TitleId>0X00001234</TitleId></Game>");
        assert_eq!(upper.id, 0x1234);

        // A well-formed manifest is unchanged.
        let plain = Title::from_manifest("<Game><TitleId>00001234</TitleId></Game>");
        assert_eq!(plain.id, 0x1234);

        // A body that is not hex at all still leaves the id 0.
        let junk = Title::from_manifest("<Game><TitleId>not hex</TitleId></Game>");
        assert_eq!(junk.id, 0);
    }
}

/// Each element of an XML text as its path from the root (`Game/TitleId`)
/// and its trimmed text up to the first child, the predefined entities
/// decoded; comments, CDATA sections, declarations and attributes are
/// skipped.
fn elements(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut path: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        rest = &rest[open..];
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|e| e + 3)
        } else if rest.starts_with("<![CDATA[") {
            rest.find("]]>").map(|e| e + 3)
        } else {
            rest.find('>').map(|e| e + 1)
        };
        let Some(end) = end else { break };
        let tag = &rest[1..end - 1];
        rest = &rest[end..];
        if tag.starts_with(['!', '?']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            if let Some(at) = path.iter().rposition(|n| *n == name.trim()) {
                path.truncate(at);
            }
            continue;
        }
        let closed = tag.ends_with('/');
        let name = tag
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        path.push(name);
        let body = rest[..rest.find('<').unwrap_or(rest.len())].trim();
        let body = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")]
            .iter()
            .fold(body.to_owned(), |b, (entity, c)| b.replace(entity, c));
        out.push((path.join("/"), body));
        if closed {
            path.pop();
        }
    }
    out
}

static TITLE: Mutex<Option<Title>> = Mutex::new(None);

pub fn set_title(title: Title) {
    *TITLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(title);
}

/// The running title; the default (id 0, no storage) until set.
pub fn title() -> Title {
    TITLE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// Keeps the pages this process keeps reading in its working set.
///
/// The system trims a process's working set whenever memory is short, and a
/// page it trimmed costs a fault to touch again: a soft one where the page
/// is still in memory, a read of the disk where it went to the page file.
/// Mirroring title memory reads a couple of hundred MB of it every frame,
/// and the frame after a crash in the world reads them all again — one run's
/// stall dump (`data/stalls.log`) has 300,000-570,000 faults and 50-250 MB
/// read in a single 0.3-1.3 s frame, charged to "preparing submissions".
/// A hard floor under the working set stops the trimming of what is used
/// (`QUOTA_LIMITS_HARDWS_MIN_ENABLE`), and with it most of that re-reading.
///
/// `SHADEX_WORKING_SET_MB` names an explicit floor, within 1-8 GiB. **Not
/// named, the floor is the run's own peak**, taken every couple of seconds
/// ([`hold_pages`]): a working set trimmed well below the peak is raised back
/// to it, and nothing more is asked for than the frame has already used.
/// That keeps the pages a frame reads every frame from being thrown away
/// and faulted back, without holding memory the run has not touched.
pub fn keep_pages_resident() {
    use windows_sys::Win32::System::Memory::{
        GetProcessWorkingSetSizeEx, QUOTA_LIMITS_HARDWS_MAX_ENABLE, QUOTA_LIMITS_HARDWS_MIN_ENABLE, SetProcessWorkingSetSizeEx,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    const LEAST: usize = 1 << 30;
    const MOST: usize = 8 << 30;
    let Some(floor_mb) = std::env::var("SHADEX_WORKING_SET_MB").ok().and_then(|v| v.trim().parse::<u64>().ok())
    else {
        return;
    };
    if floor_mb == 0 {
        return;
    }
    let floor = ((floor_mb as usize) << 20).clamp(LEAST, MOST);
    let process = unsafe { GetCurrentProcess() };
    let (mut lowest, mut highest, mut flags) = (0usize, 0usize, 0u32);
    // SAFETY: our own process; the three are written by the call.
    if unsafe { GetProcessWorkingSetSizeEx(process, &mut lowest, &mut highest, &mut flags) } == 0 {
        return;
    }
    let smallest = lowest.max(floor);
    let largest = highest.max(smallest);
    // SAFETY: as above; a floor under the working set, the maximum's own
    // rule (hard or not) as the process had it.
    let set = unsafe {
        SetProcessWorkingSetSizeEx(
            process,
            smallest,
            largest,
            (flags & QUOTA_LIMITS_HARDWS_MAX_ENABLE) | QUOTA_LIMITS_HARDWS_MIN_ENABLE,
        )
    };
    if set == 0 {
        // Usually the privilege: the run goes on, nothing trimmed of ours
        // kept any differently than the system would have it.
        tracing::info!(
            mb = floor >> 20,
            error = std::io::Error::last_os_error().raw_os_error().unwrap_or(0),
            "working set: the floor was refused; the system's own trimming stands",
        );
        return;
    }
    tracing::info!(mb = floor >> 20, "working set: at least this much of the process kept in memory (SHADEX_WORKING_SET_MB)");
}

/// Keeps the working set at the run's own peak, without an asking.
///
/// A frame that takes a second with the processor mostly idle and a few
/// hundred thousand faults in it is a working set the system trimmed: every
/// page the frame reads afterwards is a fault, and each fault is time the
/// frame spends in the kernel with nothing to show for it. One run's frames
/// read 462,317 faults in one 968 ms frame while the processor kept 0.8 of
/// its cores busy and no lock of ours was held (`logs/hitch.log`,
/// `data/stalls.log`).
///
/// The floor here is the peak this process has reached, not a figure worked
/// out in advance: it holds only memory a frame has already used, so it
/// cannot take from the machine more than the run itself took. Looked at
/// every [`HOLD_EVERY`], and only raised (a peak does not fall).
///
/// `SHADEX_WORKING_SET_MB=0` turns it off; a figure there keeps its pages
/// instead ([`keep_pages_resident`]).
pub fn hold_pages() {
    if std::env::var("SHADEX_WORKING_SET_MB").ok().is_some_and(|v| v.trim() == "0") {
        return;
    }
    let _ = std::thread::Builder::new().name("shadex-pages".to_owned()).spawn(|| {
        shadex_core::threads::guarded("the working set's floor", || {
            let mut asked = 0usize;
            let mut raised = 0usize;
            loop {
                std::thread::sleep(HOLD_EVERY);
                let Some((resident, peak)) = working_set() else { continue };
                // Trimmed well below the peak: what the last seconds of
                // frames read is being thrown away and faulted back.
                let lost = peak.saturating_sub(resident);
                if lost < (HOLD_SLACK).max(peak / 10) || peak <= asked {
                    continue;
                }
                asked = peak;
                if raise_quota(peak) {
                    raised += 1;
                    if raised.is_power_of_two() {
                        tracing::info!(
                            resident_mb = resident >> 20,
                            peak_mb = peak >> 20,
                            "working set: the process was trimmed below what it had used; kept at its peak"
                        );
                    }
                }
            }
        });
    });
}

/// How often [`hold_pages`] looks at the working set.
const HOLD_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// The least a working set is short of its peak before [`hold_pages`] raises
/// the floor: below this, the trimming is the system doing its job.
const HOLD_SLACK: usize = 512 << 20;

/// The process's working set now and the most it has ever held, in bytes.
fn working_set() -> Option<(usize, usize)> {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: our own process, and a struct of the size given.
    let got = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) } != 0;
    got.then(|| (counters.WorkingSetSize, counters.PeakWorkingSetSize))
}

/// Raises the process's working-set quota so the pages it already read stay
/// in memory, without the hard-minimum flag (which needs a privilege this
/// process does not hold, and made an earlier attempt fail with error 87).
fn raise_quota(peak: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        GetProcessWorkingSetSizeEx, QUOTA_LIMITS_HARDWS_MAX_ENABLE, SetProcessWorkingSetSizeEx,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let process = unsafe { GetCurrentProcess() };
    let (mut lowest, mut highest, mut flags) = (0usize, 0usize, 0u32);
    // SAFETY: our own process; the three are written by the call.
    if unsafe { GetProcessWorkingSetSizeEx(process, &mut lowest, &mut highest, &mut flags) } == 0 {
        return false;
    }
    // The quota keeps a little over the peak: a frame that reaches it again
    // finds its pages there rather than faulting them back.
    let smallest = peak.saturating_add(peak / 8).max(lowest);
    let largest = highest.max(smallest);
    // SAFETY: as above; the maximum's own rule (hard or not) as it was, and
    // no hard minimum.
    unsafe { SetProcessWorkingSetSizeEx(process, smallest, largest, flags & QUOTA_LIMITS_HARDWS_MAX_ENABLE) != 0 }
}

/// Gives the process the console's millisecond timers. Titles pace
/// themselves with short waits (the title's audio mixer sleeps
/// about 4 ms per 5.3 ms block) and cannot tune the timer on the console;
/// a desktop process waits in 15.6 ms ticks unless it asks for finer ones,
/// and Windows 11 drops that request while the window is hidden unless the
/// process opts out. Process-wide, for the whole run.
pub fn use_console_timers() {
    use windows_sys::Win32::Media::timeBeginPeriod;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
        ProcessPowerThrottling, SetProcessInformation,
    };
    let keep = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    // SAFETY: plain process settings; `keep` outlives the call.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const keep).cast(),
            size_of_val(&keep) as u32,
        );
        timeBeginPeriod(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_manifest_storage_mb_sane_values_unchanged() {
        let manifest = "<Game><PersistentLocalStorage><SizeMB>2048</SizeMB></PersistentLocalStorage></Game>";
        let title = Title::from_manifest(manifest);
        assert_eq!(title.storage_bytes, 2048 * (1_u64 << 20));

        let empty = "<Game></Game>";
        assert_eq!(Title::from_manifest(empty).storage_bytes, 0);
    }

    #[test]
    fn from_manifest_storage_mb_overflow_saturates() {
        const MAX_ALIGNED: u64 = 18_446_744_073_708_503_040; // 0xfffffffffff00000

        // Highest non-overflowing value: (1 << 44) - 1.
        let at_limit =
            "<Game><PersistentLocalStorage><SizeMB>17592186044415</SizeMB></PersistentLocalStorage></Game>";
        assert_eq!(Title::from_manifest(at_limit).storage_bytes, MAX_ALIGNED);

        // First overflowing value: 1 << 44 (wrapping `<< 20` produced 0).
        let first_overflow =
            "<Game><PersistentLocalStorage><SizeMB>17592186044416</SizeMB></PersistentLocalStorage></Game>";
        assert_eq!(
            Title::from_manifest(first_overflow).storage_bytes,
            MAX_ALIGNED
        );

        // Value above the boundary: (1 << 44) + 1 (wrapping `<< 20` produced 1 MiB).
        let above_overflow =
            "<Game><PersistentLocalStorage><SizeMB>17592186044417</SizeMB></PersistentLocalStorage></Game>";
        assert_eq!(
            Title::from_manifest(above_overflow).storage_bytes,
            MAX_ALIGNED
        );

        // u64::MAX also saturates to the largest MiB-aligned value.
        let max_u64 =
            "<Game><PersistentLocalStorage><SizeMB>18446744073709551615</SizeMB></PersistentLocalStorage></Game>";
        assert_eq!(Title::from_manifest(max_u64).storage_bytes, MAX_ALIGNED);
    }
}
