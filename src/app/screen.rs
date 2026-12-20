//! The notch and the rest of the screen: stepping aside for full-screen
//! apps and maximized windows, showing and hiding, and staying put.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::layout::{monitor_info, Mode};
use super::{with_app, App, TIMER_POLL};
use crate::log;
use crate::store::NotchStyle;

/// Windows that belong to the shell (desktop, taskbar, Start) and never
/// count as a full-screen app, however big.
const SHELL_CLASSES: [&str; 7] = [
    // The taskbars, main and on other monitors.
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    // The desktop behind everything.
    "WorkerW",
    "Progman",
    // Start, search and the taskbar's overflow flyouts.
    "Windows.UI.Core.CoreWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
];

/// A window is full screen when it covers its whole monitor (taskbar
/// included) without being maximized, and is not part of the shell.
/// (Maximized windows stop at the taskbar, or are "zoomed" when the taskbar
/// auto-hides.)
pub(crate) fn is_fullscreen(window: RECT, monitor: RECT, zoomed: bool, class: &str) -> bool {
    !zoomed
        && !SHELL_CLASSES.contains(&class)
        && window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

/// Let the notch take focus (to type) or never take it.
pub(super) fn set_activatable(hwnd: HWND, on: bool) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let no_activate = WS_EX_NOACTIVATE.0 as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if on { style & !no_activate } else { style | no_activate });
        if on {
            let _ = SetForegroundWindow(hwnd);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
        }
    }
}

extern "system" fn foreground_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    with_app(|a| a.check_fullscreen());
}

/// Look at full screen again the moment another window comes forward or
/// is minimized or restored (the one-second tick covers the rest).
pub(super) fn watch_foreground() {
    for (first, last) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)] {
        unsafe {
            SetWinEventHook(first, last, None, Some(foreground_changed), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
    }
}

impl App {
    /// Put the notch above other always-on-top windows again.
    pub(super) fn raise(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// The foreground window, if it is someone else's, visible and not minimized.
    fn other_foreground(&self) -> Option<HWND> {
        let fg = unsafe { GetForegroundWindow() };
        let usable = !fg.0.is_null() && fg != self.hwnd && unsafe { IsWindowVisible(fg).as_bool() && !IsIconic(fg).as_bool() };
        usable.then_some(fg)
    }

    fn same_monitor(&self, other: HWND) -> bool {
        unsafe { MonitorFromWindow(other, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) }
    }

    fn foreground_fullscreen(&self) -> bool {
        let Some(fg) = self.other_foreground() else { return false };
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(fg, &mut rect) }.is_err() {
            return false;
        }
        let monitor = monitor_info(unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) });
        is_fullscreen(rect, monitor.rcMonitor, unsafe { IsZoomed(fg).as_bool() }, &class_of(fg))
    }

    /// Hide while a game, video or presentation fills the notch's screen.
    /// (Windows' own "busy" state is not enough: it also says busy while
    /// the desktop has focus.)
    pub fn check_fullscreen(&mut self) {
        if !self.interactive {
            return;
        }
        let exclusive = unsafe { matches!(SHQueryUserNotificationState(), Ok(QUNS_RUNNING_D3D_FULL_SCREEN) | Ok(QUNS_PRESENTATION_MODE)) };
        let busy = exclusive || self.foreground_fullscreen();
        let exclusive_changed = exclusive != self.exclusive;
        self.exclusive = exclusive;
        if busy == self.hidden {
            if exclusive_changed {
                self.sync_visibility();
            }
            return;
        }
        log::debug(&format!("full screen: {busy}"));
        self.hidden = busy;
        if !busy {
            // A game may have changed the display while it ran.
            self.place();
        }
        self.sync_visibility();
        if !busy {
            self.raise();
        }
        self.request_frame();
    }

    fn maximized_window_under(&self) -> bool {
        self.other_foreground().is_some_and(|fg| unsafe { IsZoomed(fg).as_bool() } && self.same_monitor(fg))
    }

    pub fn update_make_room(&mut self) {
        let under = self.interactive && self.maximized_window_under();
        if under != self.maximized_under {
            self.maximized_under = under;
            self.request_frame();
        }
        self.sync_passthrough();
    }

    /// While the resting notch makes room for a maximized window, clicks
    /// pass through to the window's tabs; a cursor poll opens it instead.
    pub(super) fn sync_passthrough(&mut self) {
        let want = self.settings.make_room
            && self.maximized_under
            && !self.hidden
            && self.mode() == Mode::Resting
            && self.queue.is_empty()
            && !self.dragging
            && self.right_press.is_none();
        if want == self.passthrough {
            return;
        }
        self.set_passthrough(want);
        if want {
            // No pointer messages arrive until it opens again.
            self.pointer.inside = false;
            self.pointer.tip = None;
        }
    }

    fn set_passthrough(&mut self, on: bool) {
        self.passthrough = on;
        self.poll_since = None;
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { style | through } else { style & !through });
            if on {
                SetTimer(self.hwnd, TIMER_POLL, 90, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_POLL);
            }
        }
    }

    pub(super) fn poll_cursor(&mut self) {
        if !self.passthrough {
            return;
        }
        let mut at = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        self.poll_at((at.x - self.origin.0) as f32 / self.scale, (at.y - self.origin.1) as f32 / self.scale);
        // The window was restored or another came forward: stop at once.
        self.update_make_room();
    }

    /// Pointer at canvas (x, y) while clicks pass through: resting on the
    /// thin bar for the Pill's delay opens the notch.
    pub fn poll_at(&mut self, x: f32, y: f32) {
        if !self.edge_rect(220.0, 16.0).contains(x, y) {
            self.poll_since = None;
            self.pointer.blocked = false;
            return;
        }
        if !self.may_open_on_hover() {
            return;
        }
        let now = self.now();
        if now - *self.poll_since.get_or_insert(now) >= NotchStyle::Pill.hover_delay() {
            self.set_passthrough(false);
            self.on_move(x, y);
            self.open_from_hover();
        }
    }

    /// Show the window when there is something to see, hide it otherwise.
    pub(super) fn sync_visibility(&mut self) {
        let next = self.showing.as_ref().map(|s| &s.toast).or_else(|| self.queue.front());
        let screen_wide = next.is_some_and(|t| self.shows_over_fullscreen(t));
        let reminder = self.showing.is_some() || !self.queue.is_empty();
        // On a first run the notch stays out of sight until setup is done.
        let in_setup = self.interactive && super::onboarding::setup_in_progress(self);
        let show = !in_setup
            && crate::identity::should_show_window(self.interactive, self.hidden && !screen_wide, self.settings.notch_enabled, self.open, reminder);
        if show != self.visible {
            self.visible = show;
            if show {
                // Nothing was drawn while it was hidden.
                self.request_frame();
            } else {
                // Hidden under the pointer, no leave message comes.
                self.forget_pointer();
            }
        }
        // Only when it differs: re-showing a shown window every frame can
        // drop the pointer's leave tracking and nudge the compositor.
        unsafe {
            if IsWindowVisible(self.hwnd).as_bool() != show {
                let _ = ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    fn forget_pointer(&mut self) {
        let left = self.pointer.left;
        self.pointer = super::Pointer { at: (-1e4, -1e4), left, ..Default::default() };
        self.poll_since = None;
    }

    /// Once a second: put the notch back if something moved it (a game
    /// changing the display, Windows re-arranging after a resolution
    /// change) and notice a pointer that left without saying so.
    pub(super) fn heal(&mut self) {
        if !self.interactive || self.dragging || self.right_press.is_some() || !unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            return;
        }
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut rect) }.is_err() {
            return;
        }
        let expected = (self.origin.0, self.origin.1, self.gfx.pw, self.gfx.ph);
        let actual = (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top);
        if actual != expected {
            log::debug(&format!("notch moved from {expected:?} to {actual:?}: putting it back"));
            self.place();
            self.request_frame();
        }
        if !self.pointer.inside {
            self.pointer.blocked = false;
            return;
        }
        let mut at = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        let (x, y) = ((at.x - self.origin.0) as f32 / self.scale, (at.y - self.origin.1) as f32 / self.scale);
        let over = self.hits.iter().any(|h| h.rect.contains(x, y));
        if !over && unsafe { WindowFromPoint(at) } != self.hwnd {
            self.on_leave();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn full_screen_means_covering_the_monitor_unmaximized() {
        let monitor = rect(0, 0, 1920, 1080);
        assert!(is_fullscreen(rect(0, 0, 1920, 1080), monitor, false, "Chrome_WidgetWin_1"));
        assert!(is_fullscreen(rect(-8, -8, 1928, 1088), monitor, false, "UnityWndClass"));
        assert!(!is_fullscreen(rect(0, 0, 1920, 1040), monitor, false, "Notepad"));
        assert!(!is_fullscreen(rect(-8, -8, 1928, 1088), monitor, true, "Notepad"));
        assert!(!is_fullscreen(rect(0, 0, 1920, 1080), monitor, false, "Progman"));
    }
}
