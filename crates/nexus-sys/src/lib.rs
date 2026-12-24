//! Small platform helpers (memory readout, clipboard text, the beat of the screen, a window with
//! a title bar of its own, the dialog for a file).

mod beat;
pub mod caption;
mod pick;
pub use beat::Beat;
mod painter;
pub use painter::WindowPainter;
mod wheel;
pub use wheel::take_wheel;
pub use pick::pick_file;

/// The beat of the screen: one per picture the system puts together. `None` where that is not known.
#[cfg(windows)]
pub fn screen_beat() -> Option<Beat> {
    // SAFETY: takes nothing and returns a status.
    Some(Beat::new(|| unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() == 0 }))
}

#[cfg(not(windows))]
pub fn screen_beat() -> Option<Beat> {
    None
}

/// Has the system run the calling thread before the ordinary ones: for little work that must be done on time.
pub fn prefer_this_thread() {
    #[cfg(windows)]
    // SAFETY: the handle of the calling thread is a constant that needs no closing.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

/// Current working set (resident memory) of this process in bytes.
/// `None` where the platform is unsupported or the query fails.
#[cfg(windows)]
pub fn working_set_bytes() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing; `counters`
    // is a valid, correctly sized out-buffer.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, cb) };
    (ok != 0).then_some(counters.WorkingSetSize as u64)
}

#[cfg(not(windows))]
pub fn working_set_bytes() -> Option<u64> {
    None
}

/// Closes the clipboard when dropped, so every exit path releases it.
#[cfg(windows)]
struct ClipboardGuard;

#[cfg(windows)]
impl ClipboardGuard {
    /// Opens the clipboard, retrying briefly because another process may hold it.
    fn open() -> Option<ClipboardGuard> {
        use windows_sys::Win32::System::DataExchange::OpenClipboard;

        for attempt in 0..5 {
            // SAFETY: a null owner window associates the open clipboard with the current task.
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Some(ClipboardGuard);
            }
            if attempt < 4 {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        None
    }
}

#[cfg(windows)]
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: a guard exists only after a successful OpenClipboard.
        unsafe { windows_sys::Win32::System::DataExchange::CloseClipboard() };
    }
}

/// The clipboard's text (`CF_UNICODETEXT`), or `None` if it is empty, holds no text or cannot be opened.
#[cfg(windows)]
pub fn clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::GetClipboardData;
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    let _guard = ClipboardGuard::open()?;
    // SAFETY: the clipboard is open; the returned handle stays owned by the system.
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT as u32) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: `handle` is a movable global block; locked here and unlocked below.
    let ptr = unsafe { GlobalLock(handle) } as *const u16;
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the block holds `GlobalSize` bytes; the scan stops at the first NUL or at that bound.
    let text = unsafe {
        let units = GlobalSize(handle) / 2;
        let slice = std::slice::from_raw_parts(ptr, units);
        let len = slice.iter().position(|&u| u == 0).unwrap_or(units);
        String::from_utf16_lossy(&slice[..len])
    };
    // SAFETY: balances the GlobalLock above.
    unsafe { GlobalUnlock(handle) };
    Some(text)
}

#[cfg(not(windows))]
pub fn clipboard_text() -> Option<String> {
    None
}

/// Replaces the clipboard content with `text` (`CF_UNICODETEXT`). `false` if it could not be done.
#[cfg(windows)]
pub fn set_clipboard_text(text: &str) -> bool {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{EmptyClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = units.len() * 2;
    let Some(_guard) = ClipboardGuard::open() else { return false };
    // SAFETY: the clipboard is open (guard held for the whole block).
    unsafe {
        if EmptyClipboard() == 0 {
            return false;
        }
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if handle.is_null() {
            return false;
        }
        let dst = GlobalLock(handle) as *mut u16;
        if dst.is_null() {
            GlobalFree(handle);
            return false;
        }
        // `dst` points at `bytes` writable bytes, exactly `units.len()` u16 values.
        std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
        GlobalUnlock(handle);
        if SetClipboardData(CF_UNICODETEXT as u32, handle).is_null() {
            // On failure the block is still ours.
            GlobalFree(handle);
            return false;
        }
        // On success the system owns the block; it must not be freed.
        true
    }
}

#[cfg(not(windows))]
pub fn set_clipboard_text(_text: &str) -> bool {
    false
}
