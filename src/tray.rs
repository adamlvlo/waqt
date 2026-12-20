//! The notification-area icon and its menu.
//!
//! A left click opens Prayer Times; a right click shows the menu. The menu
//! only reports what was picked: the app acts on it once the menu's modal
//! loop has returned.

use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::notification::NotificationStyle;

/// Callback message the icon sends to the notch window.
pub const WM_TRAY: u32 = WM_APP + 2;

/// Something picked from the tray menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    OpenPrayer,
    Settings,
    StopAdhan,
    Preview(NotificationStyle),
    CheckUpdates,
    About,
    Quit,
}

const OPEN: usize = 1;
const SETTINGS: usize = 2;
const STOP: usize = 3;
const UPDATES: usize = 4;
const ABOUT: usize = 5;
const QUIT: usize = 6;
const PREVIEW: usize = 20;

/// "TaskbarCreated": Explorer restarted, so the icon must be added again.
pub fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
    let tip: Vec<u16> = "Waqt \u{00B7} prayer times".encode_utf16().collect();
    data.szTip[..tip.len()].copy_from_slice(&tip);
    data
}

pub fn add(hwnd: HWND) {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = app_icon(32);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
    }
}

pub fn remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
    }
}

/// Waqt's icon at `size` pixels, from the copy of Waqt.ico built into the
/// exe. Falls back to the stock application icon.
pub fn app_icon(size: u32) -> HICON {
    static ICO: &[u8] = include_bytes!("../assets/branding/Waqt.ico");
    ico_entry(ICO, size)
        .and_then(|png| unsafe { CreateIconFromResourceEx(png, true, 0x0003_0000, size as i32, size as i32, LR_DEFAULTCOLOR).ok() })
        .or_else(|| unsafe { LoadIconW(None, IDI_APPLICATION).ok() })
        .unwrap_or_default()
}

/// The image of the given width inside an .ico file.
fn ico_entry(ico: &[u8], width: u32) -> Option<&[u8]> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(ico.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(ico.get(o..o + 4)?.try_into().ok()?));
    if u16_at(2)? != 1 {
        return None;
    }
    (0..usize::from(u16_at(4)?)).find_map(|i| {
        let entry = 6 + i * 16;
        let w = match *ico.get(entry)? {
            0 => 256,
            w => u32::from(w),
        };
        if w != width {
            return None;
        }
        let (len, at) = (u32_at(entry + 8)? as usize, u32_at(entry + 12)? as usize);
        ico.get(at..at.checked_add(len)?)
    })
}

fn preview_label(style: NotificationStyle) -> PCWSTR {
    match style {
        NotificationStyle::Indicator => w!("Indicator"),
        NotificationStyle::TimeCapsule => w!("Time"),
        NotificationStyle::PrayerCard => w!("Prayer card"),
        NotificationStyle::AmbientWash => w!("Ambient"),
        NotificationStyle::ImmersiveRings => w!("Immersive"),
    }
}

/// Show the menu at the pointer and return what was picked.
pub fn menu(hwnd: HWND, adhan_playing: bool) -> Option<Choice> {
    unsafe {
        let root = CreatePopupMenu().ok()?;
        let previews = CreatePopupMenu().ok()?;
        for (i, style) in NotificationStyle::ALL.into_iter().enumerate() {
            let _ = AppendMenuW(previews, MF_STRING, PREVIEW + i, preview_label(style));
        }
        if adhan_playing {
            let _ = AppendMenuW(root, MF_STRING, STOP, w!("Stop the adhan"));
            let _ = AppendMenuW(root, MF_SEPARATOR, 0, None);
        }
        let _ = AppendMenuW(root, MF_STRING, OPEN, w!("Prayer times"));
        let _ = SetMenuDefaultItem(root, OPEN as u32, 0);
        let _ = AppendMenuW(root, MF_STRING, SETTINGS, w!("Settings"));
        let _ = AppendMenuW(root, MF_POPUP, previews.0 as usize, w!("Preview a reminder"));
        let _ = AppendMenuW(root, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(root, MF_STRING, UPDATES, w!("Check for updates"));
        let _ = AppendMenuW(root, MF_STRING, ABOUT, w!("About Waqt"));
        let _ = AppendMenuW(root, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(root, MF_STRING, QUIT, w!("Quit Waqt"));

        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // The menu closes on an outside click only if its owner is in front.
        let _ = SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(root, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, at.x, at.y, 0, hwnd, None).0 as usize;
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(root);
        match picked {
            OPEN => Some(Choice::OpenPrayer),
            SETTINGS => Some(Choice::Settings),
            STOP => Some(Choice::StopAdhan),
            UPDATES => Some(Choice::CheckUpdates),
            ABOUT => Some(Choice::About),
            QUIT => Some(Choice::Quit),
            n if (PREVIEW..PREVIEW + NotificationStyle::ALL.len()).contains(&n) => Some(Choice::Preview(NotificationStyle::ALL[n - PREVIEW])),
            _ => None,
        }
    }
}

pub fn about() {
    let text = windows::core::HSTRING::from(format!(
        "Waqt {}\n\nPrayer times and gentle reminders for Windows.\nCopyright (c) 2026 Adam Mohammed. All rights reserved.\n\n{}\n\nYour settings stay in %APPDATA%\\Waqt. Privacy policy and open-source licences: Settings > Privacy.",
        crate::identity::VERSION,
        crate::prayer::DISCLAIMER
    ));
    unsafe {
        MessageBoxW(None, &text, w!("About Waqt"), MB_OK | MB_ICONINFORMATION);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_icon_has_every_size_windows_asks_for() {
        static ICO: &[u8] = include_bytes!("../assets/branding/Waqt.ico");
        for size in [16, 20, 24, 32, 48, 256] {
            assert!(ico_entry(ICO, size).is_some_and(|png| png.starts_with(b"\x89PNG")), "{size}px");
        }
        assert!(ico_entry(ICO, 77).is_none());
    }
}
