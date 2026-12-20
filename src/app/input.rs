//! Pointer, wheel, keyboard and window messages for the notch.

use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::layout::{monitor_info, Mode};
use super::{run_after, with_app, After, App, ID_ACK, ID_GEAR, ID_SHAPE, ID_TOAST_BODY, OWNER_APP, OWNER_TOAST, TIMER_FRAME, TIMER_POLL, TIMER_TICK, WM_APP_WAKE};
use crate::store::Edge;
use crate::ui::Hit;
use crate::{log, notch, sound, tray};

const WM_MOUSELEAVE: u32 = 0x02A3;
const VK_ESCAPE_: u16 = 0x1B;

/// Pointer position from a mouse message, in DIPs.
fn point_from(lp: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    (x / scale, y / scale)
}

impl App {
    /// The topmost hit under (x, y). The resting notch's own hit follows its
    /// shape (triangle, capsule) rather than its bounding box.
    pub(super) fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        let resting = self.mode() == Mode::Resting;
        self.hits
            .iter()
            .rev()
            .find(|h| {
                if resting && h.module == OWNER_APP && h.id == ID_SHAPE {
                    notch::contains(self.look(), h.rect, self.edge(), x, y)
                } else {
                    h.rect.contains(x, y)
                }
            })
            .copied()
    }

    fn arm_leave_notice(&mut self) {
        // Windows drops the request when the window hides or moves, so
        // re-arm it whenever it is not armed.
        if self.pointer.tracking {
            return;
        }
        self.pointer.tracking = true;
        crate::win::track_mouse_leave(self.hwnd);
    }

    pub(super) fn on_move(&mut self, x: f32, y: f32) {
        self.pointer.at = (x, y);
        if let Some(hit) = self.pointer.scrub {
            let rel = ((x - hit.rect.x) / hit.rect.w.max(1.0)).clamp(0.0, 1.0);
            self.call(hit.module, |m, _| m.scrub(hit.id, rel, false));
            self.close_at = None;
            self.request_frame();
            return;
        }
        self.arm_leave_notice();
        if !self.pointer.inside {
            self.pointer.inside = true;
            // A quick out-and-in on the thin edge keeps the hover timer.
            let now = self.now();
            if now - self.pointer.left > 0.2 {
                self.pointer.entered = now;
            }
            if self.may_open_on_hover() && self.look().hover_delay() <= 0.0 {
                self.open_from_hover();
            }
        }
        self.close_at = None;
        self.request_frame();
    }

    /// Hovering opens the panel, but not over a toast's buttons, not over a
    /// screen-wide reminder (which is its own dismiss control), and not
    /// straight after a toast was clicked.
    pub(super) fn may_open_on_hover(&self) -> bool {
        let next = self.showing.as_ref().map(|s| &s.toast).or_else(|| self.queue.front());
        let buttons = next.is_some_and(|t| !t.actions.is_empty());
        let screen_wide = self.showing.as_ref().is_some_and(|s| s.toast.presentation.as_ref().is_some_and(|p| p.style.uses_screen_overlay()));
        // Nor over a prayer reminder waiting for its button.
        let prompting = self.showing.as_ref().is_some_and(|s| s.prompts());
        !self.open && !self.dragging && !self.pointer.blocked && !buttons && !screen_wide && !prompting
    }

    /// Hovering opens on the panel viewed last (or on Prayer Times when
    /// Settings asks for that, or when the last one has no tab now).
    pub(super) fn open_from_hover(&mut self) {
        // Opening the notch on purpose counts as seeing the reminder.
        self.acknowledge_reminder();
        if self.settings.notch_enabled {
            if let Some(i) = self.remembered_tab().or_else(|| self.prayer_index()) {
                self.tab = i;
            }
        }
        self.open = true;
        self.raise();
        self.request_frame();
    }

    pub(super) fn on_leave(&mut self) {
        self.pointer.tracking = false;
        // Dragging a slider holds the mouse, wherever it goes.
        if self.pointer.scrub.is_some() {
            return;
        }
        self.pointer.inside = false;
        self.pointer.blocked = false;
        self.pointer.tip = None;
        self.pointer.press = None;
        self.pointer.at = (-1e4, -1e4);
        self.pointer.left = self.now();
        self.close_at = Some(self.now() + 0.35);
        self.request_frame();
    }

    fn on_down(&mut self, x: f32, y: f32) {
        self.pointer.press = self.hit_at(x, y).map(|hit| (hit, (x, y)));
        // A slider takes the drag from the first press, and follows the
        // pointer 1:1 until release, even outside the notch.
        if let Some((hit, _)) = self.pointer.press.filter(|(h, _)| h.module < self.modules.len()) {
            let rel = ((x - hit.rect.x) / hit.rect.w.max(1.0)).clamp(0.0, 1.0);
            if self.call(hit.module, |m, _| m.scrub(hit.id, rel, false)) {
                self.pointer.scrub = Some(hit);
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.request_frame();
            }
        }
        // A click hides the tooltip until the pointer reaches another control.
        if let Some(tip) = self.pointer.tip.as_mut() {
            tip.3 = true;
        }
    }

    fn on_up(&mut self, x: f32, y: f32) {
        if let Some(hit) = self.pointer.scrub.take() {
            self.pointer.press = None;
            unsafe {
                let _ = ReleaseCapture();
            }
            let rel = ((x - hit.rect.x) / hit.rect.w.max(1.0)).clamp(0.0, 1.0);
            self.call(hit.module, |m, _| m.scrub(hit.id, rel, true));
            self.request_frame();
            return;
        }
        let Some((hit, _)) = self.pointer.press.take() else { return };
        if !hit.rect.contains(x, y) {
            return;
        }
        let rel = ((x - hit.rect.x) / hit.rect.w.max(1.0), (y - hit.rect.y) / hit.rect.h.max(1.0));
        match hit.module {
            OWNER_APP => match hit.id {
                // The notch itself: open, or take the keyboard back.
                ID_SHAPE => {
                    self.open = true;
                    self.blur_panel();
                }
                ID_GEAR => self.open_settings_window(None),
                tab => {
                    self.tab = tab as usize;
                    self.remember_tab();
                    self.blur_panel();
                }
            },
            OWNER_TOAST => self.click_toast(hit.id),
            i if i < self.modules.len() => {
                self.call(i, |m, c| m.action(hit.id, rel, c));
            }
            _ => {}
        }
        self.sync_visibility();
        self.request_frame();
    }

    fn blur_panel(&mut self) {
        if let Some(k) = self.keyboard {
            self.modules[k].blur();
            self.drop_keyboard();
        }
    }

    /// "Going to pray": the reminder leaves (showing a check as it goes)
    /// and the adhan plays out its minimum before fading.
    pub(super) fn acknowledge(&mut self) {
        let t = self.now();
        let Some(showing) = self.showing.as_mut().filter(|s| !s.acked) else {
            return;
        };
        let live = showing.toast.presentation.as_ref().is_some_and(|p| !p.preview);
        showing.acked = true;
        showing.end_at(t + 0.45);
        sound::finish_adhan();
        self.pointer.blocked = true;
        log::debug("prayer acknowledged");
        if live {
            self.acknowledge_reminder();
        }
        self.request_frame();
    }

    pub(super) fn click_toast(&mut self, id: u32) {
        if id == ID_ACK {
            self.acknowledge();
            return;
        }
        // A reminder waiting for its button only answers to the button.
        let t = self.now();
        if id == ID_TOAST_BODY
            && self.showing.as_ref().is_some_and(|s| s.held(t) && s.toast.presentation.as_ref().is_some_and(|p| !p.preview))
        {
            return;
        }
        // The pointer is still here: don't let the closing toast become
        // the full panel under it.
        self.pointer.blocked = true;
        self.open = false;
        let Some(showing) = self.showing.take() else { return };
        let toast = showing.toast;
        // Dismissing a prayer reminder stops its adhan too, and answers it.
        if let Some(p) = &toast.presentation {
            sound::stop_adhan();
            if !p.preview {
                self.acknowledge_reminder();
            }
        }
        let action = if id == ID_TOAST_BODY { toast.click } else { toast.actions.get(id as usize).map(|a| a.1) };
        if let Some(action) = action {
            self.call(toast.module, |m, c| m.action(action, (0.0, 0.0), c));
        }
        self.place();
    }

    /// The wheel over the open notch scrolls a list that can scroll, and
    /// otherwise (always over the tab bar) moves one tab per notch of the
    /// wheel, round in a loop: away from you is the tab to the right,
    /// toward you the tab to the left, so down from the first tab lands on
    /// the last.
    fn on_wheel(&mut self, delta: f32) {
        if self.mode() != Mode::Open || self.keyboard.is_some() {
            return;
        }
        self.request_frame();
        let (mx, my) = self.pointer.at;
        let over_bar = self.tab_bar.inset_xy(-8.0, -6.0).contains(mx, my);
        if !over_bar && self.modules[self.tab].scroll(delta) {
            self.wheel.0 = 0.0;
            return;
        }
        let t = self.now();
        let (mut sum, switched, last) = self.wheel;
        // A new gesture starts fresh; a fast flick moves only one tab.
        if t - last > 0.6 {
            sum = 0.0;
        }
        if t - switched < 0.18 {
            self.wheel = (0.0, switched, t);
            return;
        }
        sum += delta;
        if sum.abs() < 0.99 {
            self.wheel = (sum, switched, t);
            return;
        }
        self.wheel = (0.0, t, t);
        self.step_tab(if sum < 0.0 { -1 } else { 1 });
    }

    /// Keep the picked panel so the notch opens on it next time, also after
    /// a restart.
    fn remember_tab(&mut self) {
        let title = self.modules[self.tab].title();
        if self.settings.last_tab != title {
            self.settings.last_tab = title.to_owned();
            self.settings.save();
        }
    }

    /// The panel the notch opens on: Prayer Times when Settings asks for
    /// it, otherwise the one picked last.
    pub(super) fn remembered_tab(&self) -> Option<usize> {
        if self.settings.open_on_prayer {
            return self.tabs().into_iter().find(|&i| self.modules[i].resting_notch());
        }
        self.tabs().into_iter().find(|&i| self.modules[i].title() == self.settings.last_tab)
    }

    /// The next (+1) or previous (-1) tab; stops at the ends.
    fn step_tab(&mut self, step: i32) {
        let tabs = self.tabs();
        let Some(at) = tabs.iter().position(|&i| i == self.tab) else {
            return;
        };
        let next = tabs[(at as i32 + step).rem_euclid(tabs.len() as i32) as usize];
        if next == self.tab {
            return;
        }
        self.modules[self.tab].blur();
        self.tab = next;
        self.remember_tab();
        self.close_at = None;
    }

    fn on_key(&mut self, vk: u16) -> bool {
        // Esc closes a preview reminder.
        if vk == VK_ESCAPE_ && self.showing.as_ref().is_some_and(|s| s.toast.presentation.as_ref().is_some_and(|p| p.preview)) {
            self.showing = None;
            self.place();
            self.sync_visibility();
            self.request_frame();
            return true;
        }
        // Otherwise the key goes to whichever panel holds the keyboard.
        match self.keyboard {
            Some(owner) => {
                let ctrl_down = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                self.call(owner, |panel, ctx| panel.key(vk, ctrl_down, ctx))
            }
            None => false,
        }
    }

    fn on_char(&mut self, ch: char) -> bool {
        self.keyboard.is_some_and(|owner| self.call(owner, |panel, ctx| panel.chr(ch, ctx)))
    }

    // ------------------------------------------------------ right-drag

    /// Right-drag moves the notch to the top or bottom edge of whichever
    /// monitor the pointer is on, following it along the edge.
    fn on_right_drag(&mut self) {
        let Some(start) = self.right_press else { return };
        let mut at = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        if !self.dragging {
            if (at.x - start.x).abs() + (at.y - start.y).abs() < 8 {
                return;
            }
            self.dragging = true;
            self.open = false;
            self.showing = None;
        }
        self.move_to_point(at);
    }

    pub fn move_to_point(&mut self, at: POINT) {
        let monitor = unsafe { windows::Win32::Graphics::Gdi::MonitorFromPoint(at, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST) };
        let info = monitor_info(monitor);
        let work = info.rcWork;
        let width = (work.right - work.left).max(1) as f32;
        self.settings.edge = if at.y - work.top <= work.bottom - at.y { Edge::Top } else { Edge::Bottom };
        self.settings.pos = ((at.x - work.left) as f32 / width).clamp(0.0, 1.0);
        let screen = info.rcMonitor;
        self.settings.monitor = Some(((screen.left + screen.right) / 2, (screen.top + screen.bottom) / 2));
        self.place();
        self.request_frame();
    }

    /// The right button came up: keep where the notch was dropped.
    fn end_drag(&mut self) {
        self.settings.save();
        self.dragging = false;
        log::debug(&format!("moved to {} at {:.3}", self.settings.edge.key(), self.settings.pos));
        self.request_frame();
    }

    /// Moves the notch to another edge, optionally back to the middle.
    pub fn set_edge(&mut self, edge: Edge, centre: bool) {
        let pos = if centre { 0.5 } else { self.settings.pos };
        self.settings.edge = edge;
        self.settings.pos = pos;
        self.place();
        self.request_frame();
        self.settings.save();
    }

    // -------------------------------------------------------- messages

    /// Messages the app answers itself; None passes one on to Windows.
    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        const HANDLED: Option<LRESULT> = Some(LRESULT(0));
        match msg {
            WM_TIMER if wp.0 == TIMER_FRAME => {
                self.frame_timer();
                HANDLED
            }
            WM_TIMER if wp.0 == TIMER_POLL => {
                self.poll_cursor();
                HANDLED
            }
            WM_TIMER if wp.0 == TIMER_TICK => {
                self.tick();
                HANDLED
            }
            WM_TIMER => HANDLED,
            // Workers finished something, Windows resumed, or the clock
            // changed: prayer deadlines are absolute, so look again now.
            WM_HOTKEY if wp.0 as i32 == super::follow_up::HOTKEY_ACKNOWLEDGE => {
                self.acknowledge_from_hotkey();
                HANDLED
            }
            WM_APP_WAKE | WM_TIMECHANGE => {
                self.tick();
                HANDLED
            }
            WM_POWERBROADCAST if matches!(wp.0 as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
                self.tick();
                Some(LRESULT(1))
            }
            WM_MOUSEMOVE => {
                if self.right_press.is_some() {
                    self.on_right_drag();
                } else {
                    let (x, y) = point_from(lp, self.scale);
                    self.on_move(x, y);
                }
                HANDLED
            }
            WM_MOUSELEAVE => {
                self.on_leave();
                HANDLED
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point_from(lp, self.scale);
                self.on_down(x, y);
                HANDLED
            }
            WM_LBUTTONUP => {
                let (x, y) = point_from(lp, self.scale);
                self.on_up(x, y);
                HANDLED
            }
            WM_RBUTTONDOWN => {
                let mut at = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut at);
                    SetCapture(self.hwnd);
                }
                self.right_press = Some(at);
                self.dragging = false;
                HANDLED
            }
            WM_RBUTTONUP => {
                let dragged = self.dragging;
                self.right_press = None;
                unsafe {
                    let _ = ReleaseCapture();
                }
                // A plain right-click opens Settings; a drag moved the notch.
                if dragged {
                    self.end_drag();
                } else {
                    self.open_settings_window(None);
                }
                HANDLED
            }
            WM_CAPTURECHANGED => {
                // Capture taken away mid-drag: finish where the pointer was.
                if let Some(hit) = self.pointer.scrub.take() {
                    let rel = ((self.pointer.at.0 - hit.rect.x) / hit.rect.w.max(1.0)).clamp(0.0, 1.0);
                    self.call(hit.module, |m, _| m.scrub(hit.id, rel, true));
                }
                if self.right_press.take().is_some() && self.dragging {
                    self.end_drag();
                }
                None
            }
            WM_MOUSEWHEEL => {
                self.on_wheel(((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0);
                HANDLED
            }
            WM_KEYDOWN => self.on_key(wp.0 as u16).then_some(LRESULT(0)),
            WM_CHAR => char::from_u32(wp.0 as u32).filter(|c| !c.is_control()).and_then(|c| self.on_char(c).then_some(LRESULT(0))),
            WM_KILLFOCUS => {
                self.blur_panel();
                self.request_frame();
                None
            }
            WM_MOUSEACTIVATE if self.keyboard.is_none() => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
                // Includes time-zone changes; "system" zones re-resolve in tick.
                if msg == WM_SETTINGCHANGE {
                    self.tick();
                }
                self.place();
                self.request_frame();
                None
            }
            tray::WM_TRAY => {
                match (lp.0 & 0xFFFF) as u32 {
                    WM_LBUTTONUP => self.open_prayer(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => self.after.push(After::TrayMenu),
                    _ => {}
                }
                HANDLED
            }
            m if m == tray::taskbar_created() => {
                tray::add(self.hwnd);
                None
            }
            _ => None,
        }
    }
}

pub(super) extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        // The notch window going away ends Waqt: take the tray icon with it.
        tray::remove(hwnd);
        unsafe { PostQuitMessage(0) };
        return LRESULT::default();
    }
    // WM_CLOSE (the uninstaller asking) quits like the tray's Quit.
    if msg == WM_CLOSE {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return LRESULT(0);
    }
    let handled = with_app(|app| (app.handle(msg, wp, lp), std::mem::take(&mut app.after)));
    if let Some((reply, after)) = handled {
        run_after(after);
        if let Some(reply) = reply {
            return reply;
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
