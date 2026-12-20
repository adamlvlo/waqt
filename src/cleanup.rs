//! `waqt.exe --cleanup`, run by the uninstaller before it deletes files:
//! closes a running Waqt and removes the "Start with Windows" entry if it
//! points at this exe. The data folder is left alone; the uninstaller asks
//! about it separately.

use windows::core::HSTRING;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindow, PostMessageW, WM_CLOSE};

/// Ask a running copy to quit, waiting up to five seconds.
fn close_running() -> bool {
    let class = HSTRING::from(crate::identity::NOTCH_CLASS);
    let Ok(window) = (unsafe { FindWindowW(&class, None) }) else { return true };
    if window.0.is_null() {
        return true;
    }
    unsafe {
        let _ = PostMessageW(window, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    for _ in 0..50 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !unsafe { IsWindow(window) }.as_bool() {
            return true;
        }
    }
    false
}

pub fn run() -> i32 {
    let closed = close_running();
    if crate::startup::points_here() {
        crate::startup::set(false);
    }
    if closed {
        0
    } else {
        1
    }
}
