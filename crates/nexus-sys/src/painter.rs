//! Puts pixels into a window from any thread.

/// The client area of a window of this program.
#[derive(Clone, Copy)]
pub struct WindowPainter {
    #[cfg_attr(not(windows), allow(dead_code))]
    window: isize,
}

impl WindowPainter {
    /// For the window with the handle `window`; `None` where this is not supported.
    pub fn new(window: isize) -> Option<WindowPainter> {
        (cfg!(windows) && window != 0).then_some(WindowPainter { window })
    }

    /// Puts `pixels` (0RGB words, `stride` from row to row) at `x`, `y` (device px), `width` × `height` of them. False if
    /// they are too few or the window is gone.
    #[cfg(windows)]
    pub fn put(&self, pixels: &[u32], stride: usize, [x, y, width, height]: [u32; 4]) -> bool {
        use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GdiFlush, GetDC, ReleaseDC, SetDIBitsToDevice};

        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || w > stride || pixels.len() < (h - 1) * stride + w {
            return false;
        }
        let (Ok(across), Ok(down), Ok(x), Ok(y)) = (i32::try_from(stride), i32::try_from(height), i32::try_from(x), i32::try_from(y)) else { return false };
        // SAFETY: all fields are plain numbers.
        let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: across,
            // From top to bottom.
            biHeight: -down,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..info.bmiHeader
        };
        // SAFETY: the window is only a number to the system, which refuses one that is gone. The last row is read up to
        // `width`, which lies inside `pixels` (checked above).
        unsafe {
            let window = self.window as windows_sys::Win32::Foundation::HWND;
            let dc = GetDC(window);
            if dc.is_null() {
                return false;
            }
            let rows = SetDIBitsToDevice(dc, x, y, width, height, 0, 0, 0, height, pixels.as_ptr().cast(), &info, DIB_RGB_COLORS);
            GdiFlush();
            ReleaseDC(window, dc);
            rows != 0
        }
    }

    #[cfg(not(windows))]
    pub fn put(&self, _pixels: &[u32], _stride: usize, _at: [u32; 4]) -> bool {
        false
    }
}
