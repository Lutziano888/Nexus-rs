//! The dialog of the system in which the user picks a file.

/// Asks for a file whose name fits one of `patterns` (`*.html;*.htm`), which the dialog calls `kind`. Blocks until the user is
/// done, so it wants a thread of its own. The dialog stands before the window `owner` (its handle), which takes no input
/// until then: otherwise it comes up in a corner of the screen, and a second click opens a second one. `None`: the user changed their mind, or the system has no such dialog.
#[cfg(windows)]
pub fn pick_file(owner: Option<isize>, title: &str, kind: &str, patterns: &str) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW};

    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let title = wide(title);
    // Pairs of name and pattern, and an empty string at the end.
    let filter = wide(&format!("{kind}\0{patterns}\0"));
    let mut file = vec![0u16; 32 * 1024];
    // SAFETY: a plain C struct for which zero is "not given".
    let mut ask: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ask.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ask.hwndOwner = owner.unwrap_or(0) as _;
    ask.lpstrTitle = title.as_ptr();
    ask.lpstrFilter = filter.as_ptr();
    ask.lpstrFile = file.as_mut_ptr();
    ask.nMaxFile = file.len() as u32;
    ask.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
    // SAFETY: a window that is gone makes the call fail; every pointer in `ask` is to a buffer that lives until it returns, and `nMaxFile` is the length of `file`.
    if unsafe { GetOpenFileNameW(&mut ask) } == 0 {
        return None;
    }
    let len = file.iter().position(|&c| c == 0)?;
    Some(std::ffi::OsString::from_wide(&file[..len]).into())
}

#[cfg(not(windows))]
pub fn pick_file(_owner: Option<isize>, _title: &str, _kind: &str, _patterns: &str) -> Option<std::path::PathBuf> {
    None
}
