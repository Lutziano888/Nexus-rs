//! What the mouse wheel did while the window's thread is busy.

/// Takes the turns of the wheel out of the queue of the window with the handle `window`, that wait there because its
/// thread is busy, and returns their sum in notches (up is positive); nothing else is taken or handled. To be called on
/// that thread.
#[cfg(windows)]
pub fn take_wheel(window: isize) -> f32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_QS_INPUT, PM_QS_POSTMESSAGE, PM_REMOVE, PeekMessageW, WHEEL_DELTA, WM_MOUSEWHEEL};
    let mut notches = 0.0;
    // SAFETY: all fields are plain numbers and `message` is a valid out-buffer; the window is only a number to the system.
    // Without `PM_QS_SENDMESSAGE` no window procedure is called.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        let what = PM_REMOVE | PM_QS_INPUT | PM_QS_POSTMESSAGE;
        while PeekMessageW(&mut message, window as windows_sys::Win32::Foundation::HWND, WM_MOUSEWHEEL, WM_MOUSEWHEEL, what) != 0 {
            notches += f32::from((message.wParam >> 16) as u16 as i16) / WHEEL_DELTA as f32;
        }
    }
    notches
}

#[cfg(not(windows))]
pub fn take_wheel(_window: isize) -> f32 {
    0.0
}

#[cfg(all(test, windows))]
mod tests {
    use super::take_wheel;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW, PostMessageW, WM_KEYDOWN, WM_MOUSEWHEEL};

    #[test]
    fn only_the_wheel_is_taken() {
        // SAFETY: a window without pixels of a class the system has, used on this thread alone.
        unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let window = CreateWindowExW(0, class.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            assert!(!window.is_null());
            let turn = |delta: i16| PostMessageW(window, WM_MOUSEWHEEL, (delta as u16 as usize) << 16, 0);
            assert_eq!(take_wheel(window as isize), 0.0);
            turn(-120);
            PostMessageW(window, WM_KEYDOWN, 65, 0);
            turn(-120);
            turn(60);
            assert_eq!(take_wheel(window as isize), -1.5);
            assert_eq!(take_wheel(window as isize), 0.0);
            let mut message: MSG = std::mem::zeroed();
            assert!(PeekMessageW(&mut message, window, 0, 0, PM_REMOVE) != 0 && message.message == WM_KEYDOWN, "the key still waits");
            DestroyWindow(window);
        }
    }
}
