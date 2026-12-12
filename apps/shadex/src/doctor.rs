//! `shadex doctor`: the PC checks, taken from Vodka's launcher **PC Setup** tab
//! (a Tauri app; `launcher/src-tauri/src/pcsetup.rs`, v0.5.4) and adapted to
//! what this layer runs on.
//!
//! Every check is read-only, sub-second and needs no administrator: it says
//! what Windows is set to, what is running beside the game, and the command
//! that changes it. Nothing is changed here (`nv-profile` and the F10 menu
//! are where things are changed).
//!
//! The checks that were worth taking:
//! - the pagefile (and, per Vodka #236, the free space on the drive it is
//!   actually on, not on `C:` by assumption);
//! - hardware-accelerated GPU scheduling, which DLSS Frame Generation cannot
//!   run without;
//! - which GPU Windows would give this executable, on a PC with more than one;
//! - overlays and controller remappers running beside the game, which are a
//!   known cause of Frame Generation crashes, lost frames and swapped buttons;
//! - system memory and the free space the shader cache needs.

use std::path::{Path, PathBuf};

use anyhow::Result;
use shadex_gpu::hwinfo::{self, Vendor};
use shadex_hle::settings::recommend::hardware;

/// How a check came out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Ok,
    Warn,
    Bad,
}

impl Status {
    fn tag(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Bad => "bad",
        }
    }
}

struct Check {
    status: Status,
    title: &'static str,
    detail: String,
    /// The command that changes it, when there is one.
    fix: Option<String>,
}

impl Check {
    fn new(status: Status, title: &'static str, detail: impl Into<String>) -> Self {
        Self { status, title, detail: detail.into(), fix: None }
    }

    fn fix(mut self, how: impl Into<String>) -> Self {
        self.fix = Some(how.into());
        self
    }
}

// ---------------------------------------------------------------- the runs

pub fn run() -> Result<()> {
    let cfg = shadex_core::Config::load()?;
    let hw = hardware();
    let images = running_images();

    let mut checks = Vec::new();
    checks.push(card_check(hw));
    checks.extend(hags_check(hw));
    checks.push(pagefile_check());
    checks.extend(gpu_preference_check(hw));
    checks.extend(overlay_check(&images));
    checks.extend(remapper_check(&images));
    checks.push(memory_check(hw, &cfg.cache_dir));
    checks.push(game_check(cfg.game_dir.as_deref()));

    let mut flagged = 0usize;
    println!("{:<5} {:<34} {}", "", shadex_core::i18n::text("doctor.check"), shadex_core::i18n::text("doctor.detail"));
    for check in &checks {
        if check.status != Status::Ok {
            flagged += 1;
        }
        println!("{:<5} {:<34} {}", check.status.tag(), check.title, check.detail);
        if let Some(fix) = &check.fix {
            println!("      {:<34} {}", "", shadex_core::i18n::format("doctor.fix", &[fix]));
        }
    }
    println!();
    if flagged == 0 {
        println!("{}", shadex_core::i18n::text("doctor.nothing_to_do"));
    } else {
        println!("{}", shadex_core::i18n::format("doctor.flagged", &[&flagged]));
        println!("{}", shadex_core::i18n::text("doctor.read_only"));
    }
    Ok(())
}

// ---------------------------------------------------------------- the checks

fn card_check(hw: &hwinfo::Hardware) -> Check {
    const TITLE: &str = "Graphics card";
    if hw.gpu.is_empty() {
        return Check::new(Status::Warn, TITLE, "could not be read");
    }
    let vram = if hw.vram_mb > 0 {
        format!("{:?} · {} GB VRAM", hw.vendor, fmt_gb(((hw.vram_mb + 512) >> 10) as f64))
    } else {
        format!("{:?}", hw.vendor)
    };
    match hw.vendor {
        Vendor::Nvidia => Check::new(Status::Ok, TITLE, format!("{} · {vram}", hw.gpu)),
        Vendor::Amd | Vendor::Intel => Check::new(
            Status::Warn,
            TITLE,
            format!("{} · {vram}: the layer is built and tested on NVIDIA; the other vendors run a narrower set of paths", hw.gpu),
        ),
        Vendor::Other => Check::new(Status::Warn, TITLE, format!("{} · {vram}", hw.gpu)),
    }
}

/// Hardware-accelerated GPU scheduling: `HwSchMode` 2 is on. DLSS Frame
/// Generation cannot run without it, and the layer asks for it.
#[cfg(windows)]
fn hags_check(hw: &hwinfo::Hardware) -> Option<Check> {
    const TITLE: &str = "Hardware GPU scheduling (HAGS)";
    if hw.vendor != Vendor::Nvidia {
        return None;
    }
    let mode = reg_dword(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode");
    Some(match mode {
        Some(2) => Check::new(Status::Ok, TITLE, "on (needed by DLSS Frame Generation)"),
        _ => Check::new(Status::Warn, TITLE, "off: DLSS Frame Generation cannot run without it")
            .fix(r#"turn on: Windows Settings > System > Display > Graphics > Change default graphics settings, or HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers HwSchMode = 2"#),
    })
}

#[cfg(not(windows))]
fn hags_check(_hw: &hwinfo::Hardware) -> Option<Check> {
    None
}

/// The pagefile, and per Vodka #236 free space on the drive(s) it is really
/// on: `ExistingPageFiles` may be on a drive other than `C:`.
#[cfg(windows)]
fn pagefile_check() -> Check {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ};
    const TITLE: &str = "Windows pagefile";
    const KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
    let entries = match reg_multi_sz(HKEY_LOCAL_MACHINE, KEY, "PagingFiles", RRF_RT_REG_MULTI_SZ | RRF_RT_REG_SZ) {
        Some(entries) => entries,
        None => return Check::new(Status::Warn, TITLE, "could not be read"),
    };
    if entries.is_empty() {
        return Check::new(Status::Bad, TITLE, "turned off: the game and the shader compiler can fail with os error 1455")
            .fix("set it to System managed in System Properties > Advanced > Performance > Virtual memory");
    }
    let drives = pagefile_drives(&entries);
    // Fixed sizes: `path min max`; system managed is `path 0 0`.
    let managed = entries.iter().all(|entry| {
        let mut parts = entry.split_whitespace().skip(1);
        matches!((parts.next(), parts.next()), (Some("0"), Some("0")) | (None, None))
    });
    let low: Vec<(String, f64)> = drives.iter().filter_map(|d| free_gb(d).map(|free| (d.clone(), free))).filter(|(_, free)| *free < 20.0).collect();
    if !low.is_empty() {
        let list = low.iter().map(|(d, free)| format!("{d} ({free:.0} GB)")).collect::<Vec<_>>().join(", ");
        return Check::new(
            Status::Warn,
            TITLE,
            format!("only {list} free: Windows needs ~20 GB on the pagefile's drive to grow it, or the game can fail with os error 1455"),
        );
    }
    if managed {
        Check::new(Status::Ok, TITLE, format!("System managed ({}), room to grow", drives.join(", ")))
    } else {
        Check::new(Status::Ok, TITLE, format!("fixed sizes on {}, room to grow", drives.join(", ")))
    }
}

#[cfg(not(windows))]
fn pagefile_check() -> Check {
    Check::new(Status::Warn, "Windows pagefile", "only checked on Windows")
}

/// On a PC with more than one card, the GPU Windows hands this executable:
/// the processor's own on a laptop would be very slow, or fail outright.
#[cfg(windows)]
fn gpu_preference_check(_hw: &hwinfo::Hardware) -> Option<Check> {
    const TITLE: &str = "GPU this executable is given";
    let count = hwinfo::adapter_count();
    if count < 2 {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let value = reg_string_hkcu(
        r"Software\Microsoft\DirectX\UserGpuPreferences",
        &exe.display().to_string(),
    );
    Some(match value {
        Some(v) if v.contains("GpuPreference=2") => {
            Check::new(Status::Ok, TITLE, format!("high performance ({count} cards on this PC)"))
        }
        _ => Check::new(
            Status::Warn,
            TITLE,
            format!("not set, and this PC has {count} cards: Windows may run the game on the integrated one"),
        )
        .fix(format!(
            "Windows Settings > System > Display > Graphics > add {} > High performance",
            exe.display()
        )),
    })
}

#[cfg(not(windows))]
fn gpu_preference_check(_hw: &hwinfo::Hardware) -> Option<Check> {
    None
}

/// Overlays inject into the game and are a known cause of Frame Generation
/// crashes and lost frames.
fn overlay_check(images: &[String]) -> Option<Check> {
    const TITLE: &str = "Overlays";
    const NAMES: &[&str] = &[
        "rtss.exe",
        "rtsshooks64.exe",
        "msiafterburner.exe",
        "discord.exe",
        "overwolf.exe",
        "obs64.exe",
        "obs32.exe",
        "bandicam.exe",
        "fraps.exe",
        "capframex.exe",
        "gamebar.exe",
        "gamebarftserver.exe",
    ];
    let found: Vec<&str> = NAMES.iter().copied().filter(|name| images.iter().any(|i| i == name)).collect();
    (!found.is_empty()).then(|| {
        Check::new(
            Status::Warn,
            TITLE,
            format!(
                "{} running: their overlays can crash Frame Generation or cost frames if the picture stutters",
                found.join(", ")
            ),
        )
    })
}

/// Remappers send each button twice or swap triggers and bumpers; the layer
/// reads Xbox, PlayStation and most pads directly.
fn remapper_check(images: &[String]) -> Option<Check> {
    const TITLE: &str = "Controller remappers";
    const NAMES: &[&str] = &["ds4windows.exe", "dualsensex.exe", "rewasd.exe", "x360ce.exe", "betterjoyforcemu.exe", "joyxoff.exe"];
    let found: Vec<&str> = NAMES.iter().copied().filter(|name| images.iter().any(|i| i == name)).collect();
    (!found.is_empty()).then(|| {
        Check::new(
            Status::Warn,
            TITLE,
            format!("{} running: it can swap buttons or send each one twice; close it while playing", found.join(", ")),
        )
    })
}

fn memory_check(hw: &hwinfo::Hardware, cache_dir: &Path) -> Check {
    const TITLE: &str = "Memory and disk";
    let mut status = Status::Ok;
    let mut notes = Vec::new();
    if hw.ram_gb > 0 {
        if hw.ram_gb < 15 {
            status = Status::Warn;
            notes.push(format!(
                "{} GB RAM: 16 GB or more is wanted; keep the pagefile System managed and close other apps",
                hw.ram_gb
            ));
        } else {
            notes.push(format!("{} GB RAM", hw.ram_gb));
        }
    }
    let drive = cache_dir.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned());
    if let Some(free) = drive.as_deref().and_then(free_gb) {
        if free < 20.0 {
            status = Status::Warn;
            notes.push(format!(
                "only {free:.0} GB free on the shader cache's drive {}: keep at least 20 GB",
                cache_dir.display()
            ));
        } else {
            notes.push(format!("{free:.0} GB free on {} for the shader cache", cache_dir.display()));
        }
    }
    Check::new(status, TITLE, notes.join(", "))
}

fn game_check(game_dir: Option<&Path>) -> Check {
    const TITLE: &str = "Game folder";
    let Some(dir) = game_dir else {
        return Check::new(Status::Warn, TITLE, "none chosen: set SHADEX_GAME_DIR or pick the folder with `shadex run`")
            .fix("SHADEX_GAME_DIR=D:\\path\\to\\the\\dump, or `shadex run --help`");
    };
    if dir.is_dir() {
        Check::new(Status::Ok, TITLE, dir.display().to_string())
    } else {
        Check::new(Status::Bad, TITLE, format!("{} does not exist", dir.display()))
    }
}

/// The drives the pagefile is on. `PagingFiles` normally names them
/// (`\??\C:\pagefile.sys 0 0`), but Windows also writes it as
/// `?:\pagefile.sys`, which names none: then the drives are the ones
/// `ExistingPageFiles` lists, where the file really is (Vodka #236 read both
/// instead of assuming `C:`). The system drive is the last resort.
#[cfg(windows)]
fn pagefile_drives(entries: &[String]) -> Vec<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ};
    const KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
    let unique = |drives: Vec<String>| {
        drives.into_iter().fold(Vec::new(), |mut unique: Vec<String>, drive| {
            if !unique.contains(&drive) {
                unique.push(drive);
            }
            unique
        })
    };
    let configured = unique(entries.iter().filter_map(|entry| drive_of(entry)).collect());
    if !configured.is_empty() {
        return configured;
    }
    let existing = unique(
        reg_multi_sz(HKEY_LOCAL_MACHINE, KEY, "ExistingPageFiles", RRF_RT_REG_MULTI_SZ | RRF_RT_REG_SZ)
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| drive_of(entry))
            .collect(),
    );
    if !existing.is_empty() {
        return existing;
    }
    std::env::var("SystemDrive").ok().into_iter().collect()
}

/// The drive of a pagefile entry, as `C:`. The registry writes them with the
/// object-manager prefix (`\??\C:\pagefile.sys 0 0`), so the letter is found
/// before the first colon rather than assumed at the start.
#[cfg(windows)]
fn drive_of(entry: &str) -> Option<String> {
    let path = entry.split_whitespace().next()?;
    let colon = path.find(':')?;
    let letter = path[..colon].chars().next_back()?;
    letter.is_ascii_alphabetic().then(|| format!("{}:", letter.to_ascii_uppercase()))
}

fn fmt_gb(gb: f64) -> String {    if (gb - gb.round()).abs() < 0.05 {
        format!("{:.0}", gb)
    } else {
        format!("{gb:.1}")
    }
}

// ---------------------------------------------------------------- the OS

/// Free space on the drive of `path`, in GB (the drive letter as `C:`).
#[cfg(windows)]
fn free_gb(drive: &str) -> Option<f64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let root = format!("{}\\", drive.trim_end_matches('\\'));
    let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
    let mut free = 0u64;
    // SAFETY: a NUL-terminated drive root and local out values.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then(|| free as f64 / (1u64 << 30) as f64)
}

#[cfg(not(windows))]
fn free_gb(_drive: &str) -> Option<f64> {
    None
}

/// The lower-case image names of the running processes.
#[cfg(windows)]
fn running_images() -> Vec<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut images = Vec::new();
    // SAFETY: a snapshot handle checked against the invalid value and closed
    // below; `entry` is a sized, zeroed structure the calls fill.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return images;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                images.push(String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase());
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
    }
    images
}

#[cfg(not(windows))]
fn running_images() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A string value under `HKEY_CURRENT_USER`, `None` when it is not there.
#[cfg(windows)]
fn reg_string_hkcu(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    reg_string_in(HKEY_CURRENT_USER, key, value, RRF_RT_REG_SZ)
}

#[cfg(windows)]
fn reg_string_in(root: windows_sys::Win32::System::Registry::HKEY, key: &str, value: &str, flags: u32) -> Option<String> {
    use windows_sys::Win32::System::Registry::RegGetValueW;
    let key = wide(key);
    let name = wide(value);
    let mut size = 0u32;
    // SAFETY: a first call with a null buffer asks for the size only.
    if unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) } != 0
        || size == 0
        || size > 4096
    {
        return None;
    }
    let mut buffer = vec![0u8; size as usize];
    // SAFETY: `buffer` is `size` bytes and `size` lives through the call.
    if unsafe {
        RegGetValueW(root, key.as_ptr(), name.as_ptr(), flags, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
    } != 0
    {
        return None;
    }
    let units: Vec<u16> = buffer
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// A DWORD value under `HKEY_LOCAL_MACHINE`, `None` when it is not there.
#[cfg(windows)]
fn reg_dword(key: &str, value: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    let key = wide(key);
    let name = wide(value);
    let mut data = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `data` is a DWORD and `size` its size, both local.
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut data).cast(),
            &mut size,
        )
    };
    (ok == 0).then_some(data)
}

/// The strings of a `REG_MULTI_SZ` under `HKEY_LOCAL_MACHINE`.
#[cfg(windows)]
fn reg_multi_sz(
    root: windows_sys::Win32::System::Registry::HKEY,
    key: &str,
    value: &str,
    flags: u32,
) -> Option<Vec<String>> {
    use windows_sys::Win32::System::Registry::RegGetValueW;
    let key = wide(key);
    let name = wide(value);
    let mut size = 0u32;
    // SAFETY: a first call with a null buffer asks for the size only.
    if unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) } != 0
        || size == 0
        || size > 8192
    {
        return None;
    }
    let mut buffer = vec![0u8; size as usize];
    // SAFETY: `buffer` is `size` bytes and `size` lives through the call.
    if unsafe {
        RegGetValueW(root, key.as_ptr(), name.as_ptr(), flags, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
    } != 0
    {
        return None;
    }
    let units: Vec<u16> = buffer
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let mut entries: Vec<String> = units
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf16_lossy(s).trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    entries.dedup();
    Some(entries)
}

/// Where the game's folder is, for the doctor's own line, when it is known.
#[allow(dead_code)]
pub fn game_dir_hint() -> Option<PathBuf> {
    shadex_core::Config::load().ok().and_then(|c| c.game_dir)
}

#[cfg(test)]
mod tests {
    use super::{Check, Status, fmt_gb};

    #[test]
    fn gigabytes_round_without_a_misleading_a_point_zero() {
        assert_eq!(fmt_gb(12.0), "12");
        assert_eq!(fmt_gb(8.0), "8");
        assert_eq!(fmt_gb(11.9), "11.9");
        assert_eq!(fmt_gb(0.5), "0.5");
    }

    #[test]
    fn a_fix_is_only_shown_when_there_is_one() {
        let plain = Check::new(Status::Ok, "t", "d");
        assert_eq!(plain.fix, None);
        assert_eq!(Check::new(Status::Warn, "t", "d").fix("do it").fix.as_deref(), Some("do it"));
    }

    #[test]
    fn a_pagefile_entry_is_managed_only_when_both_sizes_are_zero() {
        let managed = |entry: &str| {
            let mut parts = entry.split_whitespace().skip(1);
            matches!((parts.next(), parts.next()), (Some("0"), Some("0")) | (None, None))
        };
        assert!(managed(r"C:\pagefile.sys 0 0"));
        assert!(!managed(r"D:\pagefile.sys 4096 8192"));
        assert!(!managed(r"E:\pagefile.sys 0 8192"));
    }

    /// The registry's `PagingFiles` entries carry the object-manager prefix
    /// (`\??\C:\pagefile.sys 0 0`), so the drive is the letter before the
    /// colon and not the entry's first character (Vodka #236: free space was
    /// checked on `C:` in place of the drive the pagefile is really on).
    #[cfg(windows)]
    #[test]
    fn the_pagefiles_drive_is_read_past_the_object_manager_prefix() {
        assert_eq!(super::drive_of(r"\??\C:\pagefile.sys 0 0").as_deref(), Some("C:"));
        assert_eq!(super::drive_of(r"D:\pagefile.sys 4096 8192").as_deref(), Some("D:"));
        assert_eq!(super::drive_of(r"e:\pagefile.sys 0 0").as_deref(), Some("E:"));
        assert_eq!(super::drive_of("nothing"), None);
    }
}
