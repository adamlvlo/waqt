//! Small Win32 helpers shared by Waqt's windows.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};

/// Asks Windows for one WM_MOUSELEAVE when the pointer next leaves `hwnd`.
/// The request is used up by that message, so ask again after it.
pub fn track_mouse_leave(hwnd: HWND) {
    let mut request = TRACKMOUSEEVENT { dwFlags: TME_LEAVE, hwndTrack: hwnd, ..Default::default() };
    request.cbSize = std::mem::size_of_val(&request) as u32;
    let _ = unsafe { TrackMouseEvent(&mut request) };
}
