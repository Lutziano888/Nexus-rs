//! A window that draws its own title bar.
//!
//! Only the title row of the system goes: the borders to size it by, the shadow, the round corners, the animations and
//! docking at the edges of the screen stay the system's. The free places of the bar drawn instead are a title bar to the
//! system, which moves the window there, maximizes it at a double click and shows its menu at a right click.

/// What a point of the window is to the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// The window handles the mouse itself.
    Client,
    /// The free part of the bar.
    Caption,
    /// The upper border, to size the window by.
    Top,
    TopLeft,
    TopRight,
}

/// The bar in device px from the top left corner of the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    pub height: i32,
    /// What can be clicked in it: left, top, right, bottom.
    pub parts: Vec<[i32; 4]>,
}

impl Bar {
    /// The zone of the point (x, y) of a window `width` px wide whose upper `border` px size it (0: none).
    pub fn zone(&self, x: i32, y: i32, width: i32, border: i32) -> Zone {
        if y < border {
            // The corners are easier to hit than the border is high.
            return match () {
                _ if x < 2 * border => Zone::TopLeft,
                _ if x >= width - 2 * border => Zone::TopRight,
                _ => Zone::Top,
            };
        }
        let part = |&[left, top, right, bottom]: &[i32; 4]| (left..right).contains(&x) && (top..bottom).contains(&y);
        if y >= self.height || self.parts.iter().any(part) { Zone::Client } else { Zone::Caption }
    }
}

#[cfg(windows)]
pub use system::OwnCaption;

#[cfg(windows)]
mod system {
    use std::sync::{Arc, Mutex, MutexGuard};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, IsZoomed, SetWindowPos, HTCAPTION, HTCLIENT, HTTOP, HTTOPLEFT, HTTOPRIGHT, NCCALCSIZE_PARAMS, SM_CXPADDEDBORDER,
        SM_CYSIZEFRAME, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST,
    };

    use super::{Bar, Zone};

    const ID: usize = 0x6c61_7a75;

    #[derive(Default)]
    struct State {
        on: bool,
        bar: Bar,
    }

    type Shared = Arc<Mutex<State>>;

    fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
        state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lets a window go without the title row of the system.
    pub struct OwnCaption {
        window: HWND,
        state: Shared,
    }

    impl OwnCaption {
        /// For the window with this handle, which belongs to the calling thread. It keeps its title row until
        /// [`OwnCaption::set`]. `None` if the system refuses.
        pub fn new(window: isize) -> Option<OwnCaption> {
            let (window, state) = (window as HWND, Shared::default());
            let data = Arc::into_raw(state.clone());
            // SAFETY: `data` lives until the window procedure takes it back at the end of the window.
            if unsafe { SetWindowSubclass(window, Some(procedure), ID, data as usize) } == 0 {
                // SAFETY: nobody else got the pointer.
                drop(unsafe { Arc::from_raw(data) });
                return None;
            }
            Some(OwnCaption { window, state })
        }

        /// Takes the title row away or gives it back. With `now` the window changes at once, else with the next change of
        /// its size or style (one that goes fullscreen changes anyway).
        pub fn set(&self, on: bool, now: bool) {
            // The lock is free again before the system calls the window procedure.
            let changed = std::mem::replace(&mut lock(&self.state).on, on) != on;
            if changed && now {
                let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                // SAFETY: plain call; a window that is gone makes it fail.
                unsafe { SetWindowPos(self.window, std::ptr::null_mut(), 0, 0, 0, 0, flags) };
            }
        }

        /// Where the bar is and what can be clicked in it.
        pub fn set_bar(&self, bar: Bar) {
            lock(&self.state).bar = bar;
        }
    }

    /// How far a maximized window reaches beyond its screen, which is also how high the border is.
    unsafe fn border(window: HWND) -> i32 {
        // SAFETY: plain calls with a window handle.
        unsafe {
            let dpi = GetDpiForWindow(window);
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
        }
    }

    /// Whether the taskbar takes nothing of the screen of `window`, as one that hides itself.
    unsafe fn whole_screen(window: HWND) -> bool {
        // SAFETY: `info` is a valid out-buffer that says its size.
        unsafe {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            let same = |a: RECT, b: RECT| (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom);
            GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) != 0 && same(info.rcMonitor, info.rcWork)
        }
    }

    unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM, _id: usize, data: usize) -> LRESULT {
        // SAFETY: the system calls this with valid arguments for `message`; `data` is the pointer of `OwnCaption::new`,
        // which is taken back only at the last message of the window.
        unsafe {
            if message == WM_NCDESTROY {
                RemoveWindowSubclass(window, Some(procedure), ID);
                drop(Arc::from_raw(data as *const Mutex<State>));
                return DefSubclassProc(window, message, w, l);
            }
            let state = &*(data as *const Mutex<State>);
            match message {
                WM_NCCALCSIZE if w != 0 && lock(state).on => {
                    let params = l as *mut NCCALCSIZE_PARAMS;
                    let top = (*params).rgrc[0].top;
                    let result = DefSubclassProc(window, message, w, l);
                    let rect = &mut (*params).rgrc[0];
                    rect.top = top;
                    if IsZoomed(window) != 0 {
                        rect.top += border(window);
                        // One that covers all of the screen would keep a hidden taskbar from coming up.
                        rect.bottom -= i32::from(whole_screen(window));
                    }
                    result
                }
                WM_NCHITTEST if lock(state).on => {
                    let result = DefSubclassProc(window, message, w, l);
                    if result != HTCLIENT as LRESULT {
                        return result;
                    }
                    let mut at = POINT { x: i32::from(l as i16), y: i32::from((l >> 16) as i16) };
                    let mut client: RECT = std::mem::zeroed();
                    if ScreenToClient(window, &mut at) == 0 || GetClientRect(window, &mut client) == 0 {
                        return result;
                    }
                    // Half of the border is enough above tabs that are to be hit.
                    let top = if IsZoomed(window) != 0 { 0 } else { border(window) / 2 };
                    (match lock(state).bar.zone(at.x, at.y, client.right, top) {
                        Zone::Client => HTCLIENT,
                        Zone::Caption => HTCAPTION,
                        Zone::Top => HTTOP,
                        Zone::TopLeft => HTTOPLEFT,
                        Zone::TopRight => HTTOPRIGHT,
                    }) as LRESULT
                }
                _ => DefSubclassProc(window, message, w, l),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_places_of_the_bar_move_the_window_and_its_upper_edge_sizes_it() {
        let bar = Bar { height: 80, parts: vec![[10, 5, 100, 33], [200, 40, 600, 72]] };
        let zone = |x, y| bar.zone(x, y, 800, 4);
        assert_eq!((zone(300, 0), zone(300, 3), zone(3, 2), zone(797, 2)), (Zone::Top, Zone::Top, Zone::TopLeft, Zone::TopRight));
        assert_eq!((zone(50, 4), zone(10, 5), zone(99, 32), zone(100, 20)), (Zone::Caption, Zone::Client, Zone::Client, Zone::Caption));
        assert_eq!((zone(400, 50), zone(700, 50), zone(700, 79), zone(700, 80)), (Zone::Client, Zone::Caption, Zone::Caption, Zone::Client));
        // A maximized window has no border there, and without a bar all of it is the window's own.
        assert_eq!(bar.zone(300, 0, 800, 0), Zone::Caption);
        assert_eq!(Bar::default().zone(300, 0, 800, 0), Zone::Client);
    }
}
