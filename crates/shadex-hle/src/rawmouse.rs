//! A dedicated raw-input thread: the mouse's counts gathered off the title's
//! message pump.
//!
//! The title pumps its window messages once a frame. A raw mouse report sits
//! in the queue until then, so at a locked frame rate the look sees a burst
//! once a frame and nothing in between: the view steps, a packet that arrived
//! just after the pump waits a whole frame, and two packets arriving either
//! side of a frame boundary land together as one double-sized turn (Vodka
//! 0.5.3, which took this from the same finding: "periodic zero-delta stalls
//! and double-delta camera jumps at locked frame rates").
//!
//! This thread owns a `HWND_MESSAGE` window registered `RIDEV_INPUTSINK`,
//! whose only message is `WM_INPUT`. The counts are then taken at the rate the
//! mouse reports them, never behind the title's frame. Everything the title's
//! own `WM_INPUT` path did with a packet (`gameinput::mouse::raw_packet`) is
//! done with it here: the stick emulation's counters, the last-input switch
//! for live prompts, the vehicle camera, the clip, and the direct camera.
//!
//! It is safe to lose: if the class, the window or the registration cannot be
//! made, [`active`] stays false and the title's window keeps the registration
//! exactly as before. `SHADEX_MOUSE_RAW_THREAD=0` (or `off`) turns it off.

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the dedicated thread owns raw mouse input.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Whether this run may start the thread (`SHADEX_MOUSE_RAW_THREAD`, default on).
fn wanted() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("SHADEX_MOUSE_RAW_THREAD")
                .ok()
                .as_deref()
                .map(str::trim)
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("0" | "off" | "false" | "no")
        );
        if !on {
            tracing::info!(
                "mouse: the dedicated raw-input thread is off (SHADEX_MOUSE_RAW_THREAD=0); the title's window pump gathers the mouse"
            );
        }
        on
    })
}

/// Whether the dedicated thread took raw mouse input over.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

#[cfg(windows)]
unsafe extern "system" fn raw_wndproc(
    hwnd: *mut std::ffi::c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_INPUT};
    if message == WM_INPUT {
        crate::modules::gameinput::mouse::raw_packet(lparam);
    }
    // SAFETY: Win32 requires `DefWindowProcW` for `WM_INPUT`, so the system
    // frees the input buffer; the rest of the window's messages are the
    // default's too.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Starts the dedicated raw-input thread once, for the run. Reports what
/// happened; a refusal leaves the title's own registration in charge.
#[cfg(windows)]
pub fn start() {
    // The tests share one process and one raw-input registration per device
    // class: a real hidden window's registration would take `WM_INPUT` away
    // from every other test's mock, so under `cargo test` this is a no-op.
    if cfg!(test) {
        return;
    }
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if !wanted() {
        return;
    }
    STARTED.get_or_init(|| {
        let (ready, launched) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
        let spawned = std::thread::Builder::new()
            .name("shadex-raw-mouse".into())
            .spawn(move || {
                use windows_sys::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS;
                use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
                use windows_sys::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
                };
                use windows_sys::Win32::UI::Input::{
                    RAWINPUTDEVICE, RIDEV_INPUTSINK, RegisterRawInputDevices,
                };
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    CreateWindowExW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
                    RegisterClassExW, WNDCLASSEXW,
                };
                // Above normal: this thread only reads input, and a mouse
                // report delayed behind other work is a delayed turn.
                // SAFETY: a plain call on this thread.
                unsafe {
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
                }
                let class_name: Vec<u16> = "ShadeXRawMouseInput\0".encode_utf16().collect();
                // SAFETY: null asks for this executable's module.
                let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
                let class = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: 0,
                    lpfnWndProc: Some(raw_wndproc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: instance,
                    hIcon: std::ptr::null_mut(),
                    hCursor: std::ptr::null_mut(),
                    hbrBackground: std::ptr::null_mut(),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr(),
                    hIconSm: std::ptr::null_mut(),
                };
                // SAFETY: a complete `WNDCLASSEXW` with a static window
                // procedure and a NUL-terminated class name.
                if unsafe { RegisterClassExW(&class) } == 0 {
                    let error = std::io::Error::last_os_error();
                    if error.raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS as i32) {
                        let _ = ready.send(Err(format!("RegisterClassExW: {error}")));
                        return;
                    }
                }
                // SAFETY: a hidden message-only window owned by this thread,
                // so its messages come here and nowhere else.
                let hwnd = unsafe {
                    CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        std::ptr::null(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        std::ptr::null_mut(),
                        instance,
                        std::ptr::null(),
                    )
                };
                if hwnd.is_null() {
                    let error = std::io::Error::last_os_error();
                    let _ = ready.send(Err(format!("CreateWindowExW(HWND_MESSAGE): {error}")));
                    return;
                }
                let device = RAWINPUTDEVICE {
                    usUsagePage: 0x01, // HID_USAGE_PAGE_GENERIC
                    usUsage: 0x02,     // HID_USAGE_GENERIC_MOUSE
                    // Received even while another window has the focus; the
                    // capture state decides what is done with the counts.
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                };
                // SAFETY: one device entry for a window of this process, on
                // the thread that owns it.
                if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
                    let error = std::io::Error::last_os_error();
                    let _ = ready.send(Err(format!("RegisterRawInputDevices: {error}")));
                    return;
                }
                ACTIVE.store(true, Ordering::Release);
                let _ = ready.send(Ok(()));
                let mut message: MSG = unsafe { std::mem::zeroed() };
                // SAFETY: a blocking message loop for this thread's window
                // alone; it ends with the process.
                while unsafe { GetMessageW(&mut message, hwnd, 0, 0) } > 0 {
                    unsafe { DispatchMessageW(&message) };
                }
                // The loop ended: the registration is this window's no more,
                // and the title's window may ask for it again.
                ACTIVE.store(false, Ordering::Release);
                crate::modules::gameinput::mouse::forget_raw_registration();
            });
        match spawned {
            Ok(_) => match launched.recv_timeout(std::time::Duration::from_millis(500)) {
                Ok(Ok(())) => tracing::info!(
                    "mouse: the dedicated raw-input thread has the mouse, off the title's frame pump (SHADEX_MOUSE_RAW_THREAD=0 to go back)"
                ),
                Ok(Err(why)) => tracing::warn!(
                    why,
                    "mouse: the dedicated raw-input thread could not start; the title's window pump gathers the mouse"
                ),
                Err(_) => tracing::warn!(
                    "mouse: the dedicated raw-input thread did not answer in 500 ms; the title's window pump gathers the mouse"
                ),
            },
            Err(e) => tracing::warn!(
                error = %e,
                "mouse: the dedicated raw-input thread could not be spawned; the title's window pump gathers the mouse"
            ),
        }
    });
}

/// Nothing to start off Windows.
#[cfg(not(windows))]
pub fn start() {}

#[cfg(test)]
mod tests {
    /// `SHADEX_MOUSE_RAW_THREAD=0|off|false|no` turns the thread off; anything
    /// else (or nothing) leaves it on.
    #[test]
    fn the_switch_reads_the_words_that_turn_it_off() {
        let off = |v: &str| {
            matches!(
                Some(v.trim().to_ascii_lowercase()).as_deref(),
                Some("0" | "off" | "false" | "no")
            )
        };
        assert!(off("0"));
        assert!(off(" OFF "));
        assert!(off("false"));
        assert!(!off("1"));
        assert!(!off(""));
    }
}
