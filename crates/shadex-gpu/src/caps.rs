//! What the host's device says it can do, format by format.
//!
//! The console's code names a buffer format and its accesses are typed: the
//! same opcode loads or stores channels of a view the title binds, and the
//! console's card has one answer for every format it knows. A D3D12 device
//! does not: `D3D12_FEATURE_FORMAT_SUPPORT` answers two structures, and both
//! matter. `Support1` says whether a typed view of the format can be made at
//! all (`BUFFER` and `TYPED_UNORDERED_ACCESS_VIEW`, and making one where it
//! is clear removes the device: NVIDIA with `B5G5R5A1_UNORM`). `Support2`
//! says, of a view that can be made, whether a typed load
//! (`UAV_TYPED_LOAD`) and a typed store (`UAV_TYPED_STORE`) through it are
//! supported. NVIDIA, AMD, Intel and WARP do not answer alike, and a
//! translation that assumed they did would write through a view that cannot
//! take the store, or read one that cannot serve the load, without saying so.
//!
//! Every format is asked once (the device does not change under a process)
//! and what a card cannot do is said once, by name, beside what the
//! translation does instead: a whole-dword place is served by a raw view of
//! the same bytes (`super::rawviews`, `shadex_shader::emit::place::RAW_VIEW`),
//! which no format support gates, and a place only a typed view can serve
//! keeps that view and its reads, with its stores named as not guaranteed.
//! Nothing is guessed from one card about another.

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_DATA_FORMAT_SUPPORT, D3D12_FEATURE_FORMAT_SUPPORT, D3D12_FORMAT_SUPPORT1_BUFFER,
    D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW, D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD,
    D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE, ID3D12Device,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter3;

/// A typed unordered access view's capabilities at a format, as the device
/// answers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Uav {
    /// A typed buffer view of the format can be made
    /// (`Support1::BUFFER` and `TYPED_UNORDERED_ACCESS_VIEW`).
    pub(crate) view: bool,
    /// The view can be read (`Support2::UAV_TYPED_LOAD`).
    pub(crate) load: bool,
    /// The view can be written (`Support2::UAV_TYPED_STORE`).
    pub(crate) store: bool,
}

/// The device's two answers for `format`, or `None` when the query fails:
/// a plain `CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT)`.
pub(crate) fn support(format: u32, device: &ID3D12Device) -> Option<(i32, i32)> {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: DXGI_FORMAT(format as i32),
        ..Default::default()
    };
    // SAFETY: a plain query into our own structure.
    unsafe {
        device
            .CheckFeatureSupport(
                D3D12_FEATURE_FORMAT_SUPPORT,
                (&raw mut support).cast(),
                size_of_val(&support) as u32,
            )
            .ok()?
    };
    Some((support.Support1.0, support.Support2.0))
}

/// [`support`] read as [`Uav`]: a typed buffer view needs both of the bits
/// `Support1` must set before one can be made.
pub(crate) fn uav_of(format: u32, device: &ID3D12Device) -> Uav {
    let Some((one, two)) = support(format, device) else {
        return Uav::default();
    };
    let view = one & (D3D12_FORMAT_SUPPORT1_BUFFER.0 | D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0)
        == (D3D12_FORMAT_SUPPORT1_BUFFER.0 | D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0);
    Uav {
        view,
        load: two & D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD.0 != 0,
        store: two & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0,
    }
}

/// [`uav_of`] of the host's device, asked once per format: the answer a
/// process keeps, and the place the card's own refusals are said (once per
/// format: a typed buffer view it can make but cannot store at).
pub(crate) fn uav(format: u32) -> Uav {
    static UAVS: [OnceLock<Uav>; 256] = [const { OnceLock::new() }; 256];
    let Some(slot) = UAVS.get(format as usize) else {
        return Uav::default();
    };
    if let Some(uav) = slot.get() {
        return *uav;
    }
    // No device: nothing is asked, and nothing is kept (a later call, once
    // the host exists, asks the card).
    let Some(host) = crate::host::host() else {
        return Uav::default();
    };
    let device = &host.device;
    *slot.get_or_init(|| {
        let uav = uav_of(format, device);
        if uav.view && !uav.store {
            // Not a refusal: D3D12 lets the view be made and reads through
            // it work, but the write the console's store makes is not one
            // the card promises. The view keeps its reads (a null view would
            // lose them too) and this is the record of the limitation.
            tracing::warn!(
                format,
                name = format_name(format).unwrap_or("?"),
                vendor = vendor_name(),
                "typed store: the host reports no UAV_TYPED_STORE for this format; a store through its typed view is \
                 not guaranteed (a whole-dword place is served by a raw view of the same bytes instead, where the \
                 title's view can be twinned)"
            );
        }
        if uav.view && !uav.load {
            tracing::warn!(
                format,
                name = format_name(format).unwrap_or("?"),
                vendor = vendor_name(),
                "typed load: the host reports no UAV_TYPED_LOAD for this format; a load through its typed view is not \
                 guaranteed (a whole-dword place is served by a raw view of the same bytes instead, where the title's \
                 view can be twinned)"
            );
        }
        uav
    })
}

/// [`uav`] of `format`, for a caller that already knows the view can be made
/// (the query is cached with the rest).
pub(crate) fn note_typed(format: u32) -> Uav {
    uav(format)
}

/// Whether the device takes a raw buffer view (`R32_TYPELESS`, `BUFFER`):
/// what `super::rawviews` shows and what a `RAW_VIEW` place reads and writes
/// through. Every D3D12 device of feature level 11_0 or later takes one; the
/// query is asked so that a device that does not is named rather than
/// silently given a view its shaders cannot use.
pub(crate) fn raw_buffer_of(device: &ID3D12Device) -> bool {
    support(32, device).is_some_and(|(one, _)| one & D3D12_FORMAT_SUPPORT1_BUFFER.0 != 0)
}

/// [`raw_buffer_of`] of the host's device, asked once.
pub(crate) fn raw_buffer() -> bool {
    static RAW: OnceLock<bool> = OnceLock::new();
    if let Some(ok) = RAW.get() {
        return *ok;
    }
    // No device: nothing is kept (the query is the card's own, asked once
    // it exists).
    let Some(host) = crate::host::host() else {
        return false;
    };
    *RAW.get_or_init(|| {
        let ok = raw_buffer_of(&host.device);
        if !ok {
            tracing::warn!(
                vendor = vendor_name(),
                "raw buffer views: the host does not report R32_TYPELESS as a buffer format; a place served by a raw \
                 view of the same bytes (a whole-dword store, an access at a byte offset) has no exact lowering"
            );
        }
        ok
    })
}

/// The name of the card the host device runs on, for a limitation's record
/// (the vendor alone is what tells NVIDIA, AMD and Intel apart in a log).
pub(crate) fn vendor_name() -> &'static str {
    static NAME: OnceLock<&'static str> = OnceLock::new();
    NAME.get_or_init(|| {
        crate::host::host().map_or("unknown", |host| {
            // SAFETY: a plain query on a live device.
            vendor_of(unsafe { host.device.GetAdapterLuid() })
        })
    })
}

/// [`vendor_name`] for the adapter of `luid`: the card's own description
/// through DXGI, or "unknown" where it is not named.
fn vendor_of(luid: windows::Win32::Foundation::LUID) -> &'static str {
    let Ok(factory) = (unsafe {
        windows::Win32::Graphics::Dxgi::CreateDXGIFactory2::<windows::Win32::Graphics::Dxgi::IDXGIFactory4>(
            windows::Win32::Graphics::Dxgi::DXGI_CREATE_FACTORY_FLAGS(0),
        )
    }) else {
        return "unknown";
    };
    // SAFETY: a plain query of a live factory.
    let Ok(adapter) = (unsafe { factory.EnumAdapterByLuid::<IDXGIAdapter3>(luid) }) else {
        return "unknown";
    };
    let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
        return "unknown";
    };
    match desc.VendorId {
        0x10de => "NVIDIA",
        0x1002 | 0x1022 => "AMD",
        0x8086 => "Intel",
        0x1414 => "Microsoft",
        _ => "other",
    }
}

/// A format of the console's, as its name (the ones a translation meets:
/// whole-dword buffers, narrow channels, packed elements).
fn format_name(format: u32) -> Option<&'static str> {
    Some(match format {
        2 => "R32G32B32A32",
        4 => "R32G32B32A32_UINT",
        6 => "R32G32B32",
        10 => "R16G16B16A16_FLOAT",
        16 => "R32G32",
        24 => "R10G10B10A2",
        28 => "R8G8B8A8_UNORM",
        29 => "R8G8B8A8_UNORM_SRGB",
        41 => "R32_FLOAT",
        42 => "R32_UINT",
        43 => "R32_SINT",
        44 => "R32G32_FLOAT",
        45 => "R32G32_UINT",
        46 => "R32G32_SINT",
        49 => "R16G16_FLOAT",
        54 => "R16_FLOAT",
        57 => "R16_UINT",
        58 => "R16_SINT",
        61 => "R8_UNORM",
        62 => "R8_UINT",
        63 => "R8_SINT",
        _ => return None,
    })
}

/// Says, once at device creation, what the card answers about the formats a
/// translation makes typed views of: how many it can view, read and write,
/// and by name those a typed view can be made of but not written (or not
/// read), and the whole-dword buffer formats it cannot view typed at all.
/// NVIDIA, AMD and Intel are named here so that a report of a limit carries
/// the architecture it was found on.
pub(crate) fn say(device: &ID3D12Device, adapter: Option<&IDXGIAdapter3>) {
    let (name, vendor, id) = match adapter {
        Some(adapter) => (unsafe { adapter.GetDesc1() })
            .map(|d| {
                let end = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
                (String::from_utf16_lossy(&d.Description[..end]), d.VendorId, d.DeviceId)
            })
            .unwrap_or_else(|_| ("unnamed".to_owned(), 0, 0)),
        None => ("unnamed".to_owned(), 0, 0),
    };
    let mut viewable = 0u32;
    let mut loads = 0u32;
    let mut stores = 0u32;
    let mut no_store = Vec::new();
    let mut no_view = Vec::new();
    let mut whole_dwords = Vec::new();
    for format in 1..=191u32 {
        let Some(_) = crate::resource::element(format) else {
            continue;
        };
        let u = uav_of(format, device);
        if u.view {
            viewable += 1;
            if u.load {
                loads += 1;
            }
            if u.store {
                stores += 1;
            } else {
                no_store.push(format);
            }
        } else {
            no_view.push(format);
        }
        // The formats a whole-dword buffer view is lowered through
        // (`shadex_shader::emit::place::Place::whole_dwords`): one to four
        // four-byte channels of a float, unsigned or signed class.
        if matches!(format, 2 | 4 | 16 | 41..=46) {
            whole_dwords.push(format);
        }
    }
    let names = |formats: &[u32]| -> Vec<String> {
        formats
            .iter()
            .filter(|f| whole_dwords.contains(f))
            .map(|f| format_name(*f).map_or_else(|| format!("format {f}"), |n| n.to_owned()))
            .collect()
    };
    let no_store_whole = names(&no_store);
    tracing::info!(
        name = name.trim(),
        vendor = vendor_name_of(vendor),
        vendor_id = vendor,
        device_id = id,
        viewable,
        loads,
        stores,
        "host device: typed formats (typed view / typed load / typed store of the formats the console's code names)"
    );
    if !no_store_whole.is_empty() || !no_store.is_empty() {
        tracing::info!(
            count = no_store.len(),
            whole_dwords = ?no_store_whole,
            "host device: formats a typed view can be made of but not written (a whole-dword place there is served \
             by a raw view of the same bytes, where the title's view can be twinned)"
        );
    }
    let no_view_whole = names(&no_view);
    if !no_view_whole.is_empty() {
        tracing::info!(
            not_viewable = ?no_view_whole,
            "host device: whole-dword buffer formats with no typed UAV view here (those places keep their raw view \
             or a null one)"
        );
    }
    if !raw_buffer_of(device) {
        tracing::warn!(
            vendor = vendor_name_of(vendor),
            "host device: no raw buffer view (R32_TYPELESS as a buffer format): a place whose exact lowering is the \
             raw view of the same bytes has none"
        );
    }
}

/// The architecture a vendor id names (the same ids [`vendor_of`] reads, for
/// a caller that already has the description).
fn vendor_name_of(vendor: u32) -> &'static str {
    match vendor {
        0x10de => "NVIDIA",
        0x1002 | 0x1022 => "AMD",
        0x8086 => "Intel",
        0x1414 => "Microsoft",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::D3D12CreateDevice;
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory2, IDXGIFactory4, DXGI_CREATE_FACTORY_FLAGS,
    };

    use super::*;

    /// The hardware adapter and WARP, made here (the host may not have been
    /// asked for a device yet): `(label, device)` of each that exists.
    fn devices() -> Vec<(&'static str, ID3D12Device)> {
        let mut made = Vec::new();
        let mut hardware: Option<ID3D12Device> = None;
        // SAFETY: plain D3D12 calls with valid out pointers.
        unsafe {
            if D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut hardware).is_ok()
                && let Some(device) = hardware
            {
                // A software adapter answers nothing a card would: only a
                // hardware device is taken as "hardware".
                if vendor_of(device.GetAdapterLuid()) != "Microsoft" {
                    made.push(("hardware", device));
                }
            }
            if let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
                && let Ok(adapter) = factory.EnumWarpAdapter::<windows::Win32::Graphics::Dxgi::IDXGIAdapter1>()
            {
                let mut warp: Option<ID3D12Device> = None;
                if D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut warp).is_ok()
                    && let Some(device) = warp
                {
                    made.push(("WARP", device));
                }
            }
        }
        made
    }

    /// The capabilities are the device's own two answers, bit for bit: a
    /// view where `Support1` clears either bit is not one that can be made,
    /// and the load and store bits are `Support2`'s.
    #[test]
    fn the_capabilities_are_the_devices_own_answers() {
        let formats = [2u32, 6, 10, 16, 24, 28, 41, 42, 43, 44, 45, 46, 49, 54, 61, 62];
        let mut ran = 0;
        for (label, device) in devices() {
            for format in formats {
                let Some((one, two)) = support(format, &device) else {
                    eprintln!("{label}: no answer for format {format}");
                    continue;
                };
                let uav = uav_of(format, &device);
                let view = one
                    & (D3D12_FORMAT_SUPPORT1_BUFFER.0 | D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0)
                    == (D3D12_FORMAT_SUPPORT1_BUFFER.0 | D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0);
                assert_eq!(uav.view, view, "{label}: format {format} view");
                assert_eq!(
                    uav.load,
                    two & D3D12_FORMAT_SUPPORT2_UAV_TYPED_LOAD.0 != 0,
                    "{label}: format {format} load"
                );
                assert_eq!(
                    uav.store,
                    two & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0,
                    "{label}: format {format} store"
                );
            }
            ran += 1;
        }
        assert!(ran > 0, "no D3D12 device: the record of this host's formats was not taken");
    }

    /// Every whole-dword format the lowering stands on has an exact route on
    /// this device: a typed buffer view it reads and writes, or the raw
    /// buffer view of the same bytes (`R32_TYPELESS`), which every D3D12
    /// card takes. D3D12 does not require typed UAV support for every
    /// format — this card reports none for `R32G32` — so the record below is
    /// what a translation may rely on, asked of the card rather than
    /// assumed of it.
    #[test]
    fn the_formats_the_raw_and_dword_lowerings_stand_on_are_supported() {
        let mut ran = Vec::new();
        for (label, device) in devices() {
            let raw = raw_buffer_of(&device);
            assert!(raw, "{label}: no raw buffer view");
            // The formats D3D12 requires typed UAV load and store for (a
            // feature level 11_0 device answers these, hardware and WARP).
            for format in [41u32, 42, 43] {
                let uav = uav_of(format, &device);
                assert!(
                    uav.view && uav.load && uav.store,
                    "{label}: format {format} is not a typed buffer view to read and write: {uav:?}"
                );
            }
            // Every whole-dword format has one exact route or the other.
            for format in [2u32, 4, 16, 41, 42, 43, 44, 45, 46] {
                let uav = uav_of(format, &device);
                eprintln!(
                    "{label}: format {format} ({}) typed view {} load {} store {}",
                    format_name(format).unwrap_or("?"),
                    uav.view,
                    uav.load,
                    uav.store
                );
                assert!(
                    (uav.view && uav.load && uav.store) || raw,
                    "{label}: format {format} has neither typed access nor the raw view of its bytes: {uav:?}"
                );
            }
            ran.push(label);
        }
        assert!(!ran.is_empty(), "no D3D12 device: the record of this host's raw views was not taken");
        eprintln!("ran: {ran:?}");
    }
}
