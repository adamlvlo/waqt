//! Waqt Dock for the settings window: collapse the window, while it is
//! docked to the left or right screen edge, into a small indicator on that
//! edge; click it for a compact prayer card; restore the full window to its
//! previous size, position and monitor.
//!
//! While collapsed the settings window is hidden and its frame buffer is
//! shrunk. The Dock surface is a small layered window whose pixel buffer is
//! sized to what it shows. It hides while a fullscreen app owns its monitor,
//! driven by WinEvent hooks (no polling), and never reserves work area.
//!
//! First built as a stand-alone prototype, then brought into the app for
//! the side edges only.

use std::cell::Cell;
use std::time::Instant;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::anim::{smoothstep, Anim, Ease};
use super::geom::{self, Side};
use super::{cursor, hhmm, remaining, set_cursor, window_rect, SettingsWindow, BLACK, CARD, GREEN, LIME, WELL, WHITE};
use crate::gfx::{col, hex, Align, Font, Gfx, Rect, Weight};
use crate::modules::prayer::{PrayerView, NAMES};

const IND_THICK: f32 = 10.0;
const IND_LEN: f32 = 64.0;
const CARD_W: f32 = 236.0;
const CARD_H: f32 = 318.0;

const T_FS: usize = 3;
/// After the window comes back, the dock stays over it until the window
/// has painted (or this timer fires), so nothing blinks between the two.
const T_LINGER: usize = 5;
/// The fold and the opening: one tween, the same length both ways.
const MORPH_MS: f32 = 340.0;
/// Hovering the collapsed indicator this long brings the window back.
const T_PEEK: usize = 4;
const WM_APP_FS: u32 = WM_APP + 0x31;

/// The five prayers (Sunrise is not one), in the day's order.
const PRAYERS: [usize; 5] = [0, 2, 3, 4, 5];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DockCtl {
    None,
    Open,
    Hide,
}

fn open_btn() -> Rect {
    Rect::new(20.0, 266.0, 132.0, 34.0)
}

fn hide_btn() -> Rect {
    Rect::new(160.0, 266.0, 56.0, 34.0)
}

thread_local! {
    static DOCK_HWND: Cell<isize> = const { Cell::new(0) };
}

pub struct Dock {
    pub hwnd: HWND,
    gfx: Option<Gfx>,
    pub collapsed: bool,
    expanded: bool,
    side: Side,
    work: RECT,
    full: RECT,
    scale: f32,
    /// Centre of the indicator along its edge, in screen px.
    along: i32,
    /// The full window's rect before collapsing (restored exactly).
    restore: RECT,
    /// 0 = indicator, 1 = compact card.
    size: Anim,
    content: Anim,
    hover: Anim,
    hidden_fs: bool,
    tracking: bool,
    hot: DockCtl,
    pressed: DockCtl,
    hook_fg: HWINEVENTHOOK,
    hook_loc: HWINEVENTHOOK,
    /// Growing back towards the window (the fold played in reverse); the
    /// window appears when it ends. `Some(activate)`.
    opening: Option<bool>,
    /// 1 = the full window's rect, 0 = the dock's own shape. While it moves
    /// the dock is drawn as the window shrinking or growing, as one motion.
    morph: Anim,
    morphing: bool,
    /// The window's rect at the big end of the morph.
    big: RECT,
    /// The window as it last looked (BGRA, px), shown while it morphs.
    snap: Option<(u32, u32, Vec<u8>)>,
    snap_bmp: Option<(u32, windows::Win32::Graphics::Direct2D::ID2D1Bitmap)>,
    /// A picture drawn fresh at the restored size, when the one taken at
    /// the fold was of another size (the window was maximised, say). The
    /// opening grows into this one.
    pub(super) fresh: Option<(u32, u32, Vec<u8>)>,
    /// The window is back; the dock waits for its first paint to hide.
    linger: bool,
    /// What the card shows; refreshed by the app while collapsed.
    pub prayer: Option<PrayerView>,
}

fn class_name() -> PCWSTR {
    w!("WaqtSettingsDock")
}

extern "system" fn surface_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match crate::app::with_app(|a| a.settings_surface_message(hwnd, msg, wp, lp)).flatten() {
            Some(r) => r,
            None => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

impl Dock {
    /// A hidden, unowned layered surface (the settings window it stands in
    /// for is hidden while it shows).
    pub fn create() -> Dock {
        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(surface_proc),
                hInstance: hinst.into(),
                lpszClassName: class_name(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name(),
                w!("Waqt Dock"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                hinst,
                None,
            )
            .unwrap_or_default()
        };
        Dock::new(hwnd)
    }

    pub fn new(hwnd: HWND) -> Dock {
        if !hwnd.is_invalid() {
            DOCK_HWND.with(|c| c.set(hwnd.0 as isize));
        }
        Dock {
            hwnd,
            gfx: None,
            collapsed: false,
            expanded: false,
            side: Side::Right,
            work: RECT::default(),
            full: RECT::default(),
            scale: 1.0,
            along: 0,
            restore: RECT::default(),
            size: Anim::new(0.0),
            content: Anim::new(0.0),
            hover: Anim::new(0.0),
            hidden_fs: false,
            tracking: false,
            hot: DockCtl::None,
            pressed: DockCtl::None,
            hook_fg: HWINEVENTHOOK::default(),
            hook_loc: HWINEVENTHOOK::default(),
            opening: None,
            morph: Anim::new(0.0),
            morphing: false,
            big: RECT::default(),
            snap: None,
            snap_bmp: None,
            fresh: None,
            linger: false,
            prayer: None,
        }
    }

    pub fn wants_frames(&self) -> bool {
        self.collapsed && (self.size.active() || self.content.active() || self.hover.active() || self.morph.active())
    }

    pub fn expanded(&self) -> bool {
        self.collapsed && self.expanded
    }

    /// Current surface size in DIPs and its screen rect: while morphing,
    /// part way between the dock's own shape and the full window.
    fn geometry(&self) -> ((f32, f32), RECT) {
        let own = self.own_geometry();
        if !self.morphing {
            return own;
        }
        let k = self.morph.v.clamp(0.0, 1.0);
        let (a, b) = (own.1, self.big);
        let mix = |x: i32, y: i32| x + ((y - x) as f32 * k).round() as i32;
        let r = RECT {
            left: mix(a.left, b.left),
            top: mix(a.top, b.top),
            right: mix(a.right, b.right),
            bottom: mix(a.bottom, b.bottom),
        };
        let s = self.scale.max(0.01);
        ((geom::w(&r) as f32 / s, geom::h(&r) as f32 / s), r)
    }

    fn own_geometry(&self) -> ((f32, f32), RECT) {
        let m = self.size.v.clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| a + (b - a) * m;
        let thick = IND_THICK + 4.0 * self.hover.v;
        let (wd, hd) = (lerp(thick, CARD_W), lerp(IND_LEN, CARD_H));
        let s = self.scale;
        let (pw, ph) = ((wd * s).round() as i32, (hd * s).round() as i32);
        let wk = self.work;
        let y = (self.along - ph / 2).clamp(wk.top, (wk.bottom - ph).max(wk.top));
        let x = if self.side == Side::Left { wk.left } else { wk.right - pw };
        (
            (wd, hd),
            RECT {
                left: x,
                top: y,
                right: x + pw,
                bottom: y + ph,
            },
        )
    }

    fn ctl_at(&self, x: f32, y: f32) -> DockCtl {
        if !self.expanded || self.opening.is_some() || self.morphing || self.size.v < 0.95 {
            return DockCtl::None;
        }
        if open_btn().contains(x, y) {
            DockCtl::Open
        } else if hide_btn().contains(x, y) {
            DockCtl::Hide
        } else {
            DockCtl::None
        }
    }

    fn release(&mut self) {
        if let Some(g) = self.gfx.as_mut() {
            let _ = g.resize(1, 1);
        }
    }

    pub(super) fn lingering(&self) -> bool {
        self.linger
    }

    /// Hide the dock once the restored window is on screen.
    pub(super) fn finish_linger(&mut self) {
        if !self.linger {
            return;
        }
        self.linger = false;
        unsafe {
            let _ = KillTimer(self.hwnd, T_LINGER);
            if !self.collapsed {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        if !self.collapsed {
            self.release();
            self.snap = None;
            self.snap_bmp = None;
        }
    }

    fn unhook(&mut self) {
        unsafe {
            if !self.hook_fg.is_invalid() {
                let _ = UnhookWinEvent(self.hook_fg);
                self.hook_fg = HWINEVENTHOOK::default();
            }
            if !self.hook_loc.is_invalid() {
                let _ = UnhookWinEvent(self.hook_loc);
                self.hook_loc = HWINEVENTHOOK::default();
            }
        }
    }

    /// Watch only the foreground window's moves (fullscreen toggles),
    /// re-targeted whenever the foreground changes. Event driven; no polls.
    fn hook_foreground(&mut self) {
        unsafe {
            if !self.hook_loc.is_invalid() {
                let _ = UnhookWinEvent(self.hook_loc);
                self.hook_loc = HWINEVENTHOOK::default();
            }
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return;
            }
            let mut pid = 0u32;
            let tid = GetWindowThreadProcessId(fg, Some(&mut pid));
            if pid == std::process::id() {
                return;
            }
            self.hook_loc = SetWinEventHook(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(win_event),
                pid,
                tid,
                WINEVENT_OUTOFCONTEXT,
            );
        }
    }

    pub fn destroy(&mut self) {
        self.unhook();
        unsafe {
            if !self.hwnd.is_invalid() && IsWindow(self.hwnd).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        if DOCK_HWND.with(|c| c.get()) == self.hwnd.0 as isize {
            DOCK_HWND.with(|c| c.set(0));
        }
        self.hwnd = HWND::default();
    }
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if event == EVENT_OBJECT_LOCATIONCHANGE && (id_object != OBJID_WINDOW.0 || hwnd != GetForegroundWindow()) {
        return;
    }
    let dock = DOCK_HWND.with(|c| c.get());
    if dock != 0 {
        let _ = PostMessageW(HWND(dock as _), WM_APP_FS, WPARAM(event as usize), LPARAM(0));
    }
}

/// A full-screen game, video or presentation (exclusive or borderless)
/// owns the dock's monitor. Same rule as the notch (`app::is_fullscreen`).
fn fullscreen_on(full: &RECT) -> bool {
    unsafe {
        if let Ok(st) = SHQueryUserNotificationState() {
            if st == QUNS_RUNNING_D3D_FULL_SCREEN || st == QUNS_PRESENTATION_MODE {
                return true;
            }
        }
        let fg = GetForegroundWindow();
        if fg.0.is_null() || IsIconic(fg).as_bool() || !IsWindowVisible(fg).as_bool() {
            return false;
        }
        let mut class = [0u16; 128];
        let n = GetClassNameW(fg, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n.min(class.len())]);
        crate::app::is_fullscreen(window_rect(fg), *full, IsZoomed(fg).as_bool(), &class)
    }
}

impl SettingsWindow {
    /// Collapse the window into the Dock on the side edge it is attached to
    /// (a floating window is first pushed to the nearer side edge).
    pub(super) fn collapse(&mut self) {
        if self.dock.collapsed || self.dock.hwnd.is_invalid() {
            return;
        }
        self.anchor_hide_now();
        unsafe {
            if self.zoomed() || IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
        }
        let mut r = window_rect(self.hwnd);
        let mon = geom::nearest_monitor(&r);
        let mut side = geom::attach_of(&r, &mon.work);
        if !side.docked() {
            (r, side) = geom::flush_to_nearest_side(r, mon.work);
        }
        // Keep how the window looks now, so it can visibly shrink into
        // the dock (and grow back out of it).
        let snap = (self.gfx.pw > 1 && self.gfx.ph > 1).then(|| (self.gfx.pw as u32, self.gfx.ph as u32, self.gfx.pixels()));
        let window_now = window_rect(self.hwnd);
        let d = &mut self.dock;
        d.linger = false;
        d.snap_bmp = None;
        // Only a picture of the window at its current size (not, say, the
        // maximized frame before a restore) is worth showing.
        // A picture of another size still folds better than none; the
        // window draws a fresh one at its real size for the opening.
        let fits = snap.as_ref().is_some_and(|(w, h, _)| (*w as i32 - geom::w(&window_now)).abs() <= 16 && (*h as i32 - geom::h(&window_now)).abs() <= 16);
        d.snap = snap;
        d.fresh = None;
        if !fits {
            unsafe {
                let _ = PostMessageW(self.hwnd, super::WM_APP_SNAP, WPARAM(0), LPARAM(0));
            }
        }
        d.restore = r;
        d.side = side;
        d.work = mon.work;
        d.full = mon.full;
        d.scale = mon.scale;
        d.along = (r.top + r.bottom) / 2;
        d.collapsed = true;
        d.expanded = false;
        d.hidden_fs = false;
        // The window itself shrinks into the indicator: the dock starts as
        // an exact copy of it and folds down in one motion.
        d.size.set(0.0);
        d.content.set(0.0);
        d.hover.set(0.0);
        d.morphing = true;
        d.big = window_now;
        d.morph.set(1.0);
        d.morph.to(0.0, MORPH_MS, Ease::InOutCubic);
        self.attach = Side::None;
        self.dock_redraw();
        unsafe {
            // Show the copy first, then hide the real window under it
            // (without Windows' own fade), so there is no gap or flash.
            let _ = SetWindowPos(self.dock.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = ShowWindow(self.dock.hwnd, SW_SHOWNOACTIVATE);
            // Let the copy reach the screen before the window goes.
            let _ = windows::Win32::Graphics::Dwm::DwmFlush();
            dwm_transitions(self.hwnd, false);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            dwm_transitions(self.hwnd, true);
            self.dock.hook_fg = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
        }
        self.dock.hook_foreground();
        // A full-screen app may already own this monitor.
        unsafe {
            let _ = PostMessageW(self.dock.hwnd, WM_APP_FS, WPARAM(0), LPARAM(0));
        }
        // Drop the hidden window's frame buffer.
        let _ = self.gfx.resize(1, 1);
    }

    /// Bring the full window back exactly where it was, on the same
    /// monitor if it still exists.
    pub(super) fn dock_restore(&mut self) {
        self.dock_open(true);
    }

    /// Bring the window back with the fold played in reverse: in one
    /// motion the indicator (or the card) grows into the window, which
    /// fades in as it grows; the real window then takes its place.
    fn dock_open(&mut self, activate: bool) {
        let d = &mut self.dock;
        if !d.collapsed || d.opening.is_some() {
            return;
        }
        if d.hidden_fs {
            // Nothing to animate on screen: restore straight away.
            self.dock_restore_with(activate);
            return;
        }
        // Make sure the restored rect is on a monitor before growing to it.
        if geom::monitor_of_rect(&d.restore).is_none() {
            d.restore = geom::clamp_into(d.restore, geom::nearest_monitor(&d.restore).work);
        }
        d.opening = Some(activate);
        d.hot = DockCtl::None;
        d.big = d.restore;
        if let Some(fresh) = d.fresh.take() {
            d.snap = Some(fresh);
            d.snap_bmp = None;
        }
        d.content.to(0.0, 120.0, Ease::OutCubic);
        d.hover.to(0.0, 160.0, Ease::OutCubic);
        // The same tween as the fold, played forwards: one smooth growth.
        if !d.morphing {
            d.morphing = true;
            d.morph.set(0.0);
        }
        d.morph.to(1.0, MORPH_MS * (1.0 - d.morph.v).max(0.3), Ease::InOutCubic);
        unsafe {
            let _ = KillTimer(d.hwnd, T_PEEK);
        }
    }

    /// `activate: false` (brought back by hovering the indicator) shows the
    /// window without taking the keyboard from the app in use, and folds it
    /// again once the pointer leaves.
    fn dock_restore_with(&mut self, activate: bool) {
        if !self.dock.collapsed {
            return;
        }
        let d = &mut self.dock;
        // When the dock has grown to the window's size it stays on top
        // until the window has painted under it, then hides: no blink.
        let covering = d.morphing && d.morph.v >= 0.999 && !d.hidden_fs;
        d.collapsed = false;
        d.expanded = false;
        d.opening = None;
        d.hot = DockCtl::None;
        d.size.set(0.0);
        d.content.set(0.0);
        d.morph.set(0.0);
        d.morphing = false;
        d.unhook();
        unsafe {
            let _ = KillTimer(d.hwnd, T_FS);
        }
        if covering {
            d.linger = true;
            unsafe {
                SetTimer(d.hwnd, T_LINGER, 700, None);
            }
        } else {
            unsafe {
                let _ = ShowWindow(d.hwnd, SW_HIDE);
            }
            d.release();
            d.snap = None;
            d.snap_bmp = None;
        }
        let mut r = d.restore;
        if geom::monitor_of_rect(&r).is_none() {
            r = geom::clamp_into(r, geom::nearest_monitor(&r).work);
        }
        unsafe {
            let _ = KillTimer(self.dock.hwnd, T_PEEK);
            let flags = if activate {
                SWP_SHOWWINDOW
            } else {
                SWP_SHOWWINDOW | SWP_NOACTIVATE
            };
            // No Windows open animation: the dock already played ours.
            dwm_transitions(self.hwnd, false);
            let _ = SetWindowPos(self.hwnd, HWND_TOP, r.left, r.top, geom::w(&r), geom::h(&r), flags);
            dwm_transitions(self.hwnd, true);
            if activate {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        self.scale = super::dpi_scale(self.hwnd);
        self.refresh_attach();
        self.invalidate();
        if !activate {
            self.arm_autohide();
        }
    }

    fn dock_expand(&mut self) {
        let d = &mut self.dock;
        if d.opening.is_some() || d.morphing {
            return;
        }
        d.expanded = true;
        d.size.to(1.0, 260.0, Ease::OutCubic);
        d.content.to(1.0, 300.0, Ease::InOutCubic);
        d.hover.to(0.0, 120.0, Ease::OutCubic);
        unsafe {
            let _ = SetForegroundWindow(d.hwnd);
        }
    }

    fn dock_fold(&mut self) {
        let d = &mut self.dock;
        if !d.expanded || d.opening.is_some() || d.morphing {
            return;
        }
        d.expanded = false;
        d.hot = DockCtl::None;
        d.content.to(0.0, 110.0, Ease::InCubic);
        d.size.to(0.0, 240.0, Ease::InOutCubic);
    }

    pub(super) fn dock_frame(&mut self, now: Instant) {
        let d = &mut self.dock;
        if !d.collapsed {
            return;
        }
        let changed = d.size.step(now) | d.content.step(now) | d.hover.step(now) | d.morph.step(now);
        // The fold has reached the indicator: back to the dock's own shape.
        if d.morphing && d.opening.is_none() && !d.morph.active() {
            d.morphing = false;
            d.snap_bmp = None;
        }
        if changed {
            self.dock_redraw();
        }
        let d = &self.dock;
        if let Some(activate) = d.opening {
            if !d.morph.active() && !d.content.active() {
                self.dock_restore_with(activate);
            }
        }
    }

    pub(super) fn dock_redraw(&mut self) {
        let d = &mut self.dock;
        if !d.collapsed || d.hidden_fs {
            return;
        }
        let ((wd, hd), r) = d.geometry();
        let (pw, ph) = (geom::w(&r), geom::h(&r));
        if d.gfx.is_none() {
            d.gfx = Gfx::new(pw, ph).ok();
        }
        let m = d.size.v.clamp(0.0, 1.0);
        let (c, hover, hot, s, hwnd) = (d.content.v, d.hover.v, d.hot, d.scale, d.hwnd);
        let own = d.own_geometry().0;
        let prayer = d.prayer.as_ref();
        let Some(g) = d.gfx.as_mut() else { return };
        let _ = g.resize(pw, ph);
        g.begin(s);
        if d.morphing {
            // The window's picture, made once per fold or opening.
            if d.snap_bmp.as_ref().map_or(true, |(gen, _)| *gen != g.gen) {
                d.snap_bmp = d.snap.as_ref().and_then(|(w, h, px)| g.make_bitmap(*w, *h, px)).map(|b| (g.gen, b));
            }
            let bmp = d.snap_bmp.as_ref().map(|(_, b)| b);
            draw_morph(g, wd, hd, d.morph.v.clamp(0.0, 1.0), own, m, bmp, (c, prayer));
        } else {
            draw_dock(g, wd, hd, m, c, hover, hot, prayer);
        }
        g.end_and_present(hwnd, r.left, r.top);
    }

    pub(super) fn dock_monitors_changed(&mut self) {
        if !self.dock.collapsed {
            return;
        }
        let d = &mut self.dock;
        let probe = d.work;
        let mon = geom::monitor_of_rect(&probe).unwrap_or_else(|| geom::nearest_monitor(&probe));
        d.work = mon.work;
        d.full = mon.full;
        d.scale = mon.scale;
        self.dock_redraw();
    }

    pub(super) fn dock_msg(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let s = self.dock.scale;
        let local = |lp: LPARAM| ((lp.0 & 0xFFFF) as i16 as f32 / s, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s);
        unsafe {
            match msg {
                WM_MOUSEMOVE => {
                    if !self.dock.tracking {
                        self.dock.tracking = true;
                        crate::win::track_mouse_leave(self.dock.hwnd);
                    }
                    if self.dock.expanded {
                        let (x, y) = local(lp);
                        let h = self.dock.ctl_at(x, y);
                        if h != self.dock.hot {
                            self.dock.hot = h;
                            self.dock_redraw();
                        }
                    } else if self.dock.opening.is_none() && !self.dock.morphing {
                        self.dock.hover.to(1.0, 140.0, Ease::OutCubic);
                        SetTimer(self.dock.hwnd, T_PEEK, 150, None);
                    }
                    Some(LRESULT(0))
                }
                super::WM_MOUSELEAVE_ => {
                    self.dock.tracking = false;
                    let _ = KillTimer(self.dock.hwnd, T_PEEK);
                    self.dock.hover.to(0.0, 200.0, Ease::OutCubic);
                    if self.dock.hot != DockCtl::None {
                        self.dock.hot = DockCtl::None;
                        self.dock_redraw();
                    }
                    Some(LRESULT(0))
                }
                WM_SETCURSOR => {
                    let c = cursor();
                    let r = window_rect(self.dock.hwnd);
                    let (x, y) = ((c.x - r.left) as f32 / s, (c.y - r.top) as f32 / s);
                    let hand = !self.dock.expanded || self.dock.ctl_at(x, y) != DockCtl::None;
                    set_cursor(if hand { IDC_HAND } else { IDC_ARROW });
                    Some(LRESULT(1))
                }
                WM_LBUTTONDOWN => {
                    let (x, y) = local(lp);
                    self.dock.pressed = self.dock.ctl_at(x, y);
                    Some(LRESULT(0))
                }
                WM_LBUTTONUP => {
                    let (x, y) = local(lp);
                    if !self.dock.expanded {
                        self.dock_expand();
                    } else {
                        let c = self.dock.ctl_at(x, y);
                        if c == self.dock.pressed {
                            match c {
                                DockCtl::Open => self.dock_restore(),
                                DockCtl::Hide => self.dock_fold(),
                                DockCtl::None => {}
                            }
                        }
                    }
                    self.dock.pressed = DockCtl::None;
                    Some(LRESULT(0))
                }
                WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
                    VK_ESCAPE => {
                        self.dock_fold();
                        Some(LRESULT(0))
                    }
                    VK_RETURN => {
                        self.dock_restore();
                        Some(LRESULT(0))
                    }
                    _ => None,
                },
                WM_ACTIVATE => {
                    if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                        self.dock_fold();
                    }
                    None
                }
                WM_APP_FS => {
                    if wp.0 as u32 == EVENT_SYSTEM_FOREGROUND {
                        self.dock.hook_foreground();
                    }
                    // Coalesce bursts of move events into one check.
                    SetTimer(self.dock.hwnd, T_FS, 120, None);
                    Some(LRESULT(0))
                }
                WM_TIMER if wp.0 == T_PEEK => {
                    let _ = KillTimer(self.dock.hwnd, T_PEEK);
                    let over = geom::contains(&window_rect(self.dock.hwnd), cursor());
                    if over && self.dock.collapsed && !self.dock.hidden_fs && !self.dock.expanded {
                        self.dock_open(false);
                    }
                    Some(LRESULT(0))
                }
                WM_TIMER if wp.0 == T_LINGER => {
                    self.dock.finish_linger();
                    Some(LRESULT(0))
                }
                WM_TIMER if wp.0 == T_FS => {
                    let _ = KillTimer(self.dock.hwnd, T_FS);
                    if !self.dock.collapsed {
                        return Some(LRESULT(0));
                    }
                    let fs = fullscreen_on(&self.dock.full);
                    if fs && !self.dock.hidden_fs {
                        self.dock.hidden_fs = true;
                        self.dock_fold();
                        let _ = ShowWindow(self.dock.hwnd, SW_HIDE);
                        self.dock.release();
                    } else if !fs && self.dock.hidden_fs {
                        self.dock.hidden_fs = false;
                        self.dock.size.set(0.0);
                        self.dock.content.set(0.0);
                        self.dock_redraw();
                        let _ = SetWindowPos(
                            self.dock.hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                    Some(LRESULT(0))
                }
                WM_DPICHANGED | WM_DISPLAYCHANGE => {
                    self.dock_monitors_changed();
                    Some(LRESULT(0))
                }
                _ => None,
            }
        }
    }
}

/// Turn Windows' own show/hide animation for `hwnd` off (or back on): the
/// dock draws the window's opening and closing itself.
fn dwm_transitions(hwnd: HWND, on: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
    let off = BOOL::from(!on);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &off as *const _ as *const _,
            std::mem::size_of_val(&off) as u32,
        );
    }
}

/// The window part way through folding into (or growing out of) the dock:
/// the dock's own shape at `k` = 0, the window's picture at `k` = 1.
fn draw_morph(
    g: &mut Gfx,
    wd: f32,
    hd: f32,
    k: f32,
    own: (f32, f32),
    m: f32,
    bmp: Option<&windows::Win32::Graphics::Direct2D::ID2D1Bitmap>,
    card: (f32, Option<&PrayerView>),
) {
    let full = Rect::new(0.0, 0.0, wd, hd);
    let thick = own.0.min(own.1);
    let own_rad = (thick / 2.0) + (16.0 - thick / 2.0) * smoothstep(0.0, 0.6, m);
    // Windows 11 rounds a window's corners by 8 px.
    let rad = (own_rad + (8.0 - own_rad) * k).min(wd / 2.0).min(hd / 2.0);
    let base = WELL.lerp(CARD, m).lerp(super::BG, smoothstep(0.0, 0.5, k));
    g.fill_rr(full, rad, base);
    // The indicator's dot fades as it starts to grow.
    let dot = (1.0 - k * 5.0).clamp(0.0, 1.0) * (1.0 - m);
    if dot > 0.01 {
        g.alpha = dot;
        g.circle(wd / 2.0, hd / 2.0, 2.2, LIME);
        g.alpha = 1.0;
    }
    // Opened from the card: its contents fade out as the window's picture
    // fades in, instead of vanishing in one frame.
    draw_card(g, full, card.0, DockCtl::None, card.1);
    // The window's picture fades in as it grows (and out as it folds).
    if let Some(bmp) = bmp {
        // Show the picture almost at once, so the growing shape never reads
        // as an empty dark box before the window's content arrives.
        let show = smoothstep(0.0, 0.3, k);
        if show > 0.001 {
            g.alpha = show;
            g.image_rr(bmp, full, rad);
            g.alpha = 1.0;
        }
    }
    g.stroke_rr(full.inset(0.5), (rad - 0.5).max(0.0), WHITE.with_a(0.10 * (1.0 - k)), 1.0);
}

/// The folded indicator (hovered) or the open card, rendered offscreen at
/// `scale`: (premultiplied BGRA, width, height).
pub fn demo(scale: f32, card: bool, prayer: Option<&PrayerView>) -> Option<(Vec<u8>, i32, i32)> {
    let (wd, hd, m, hover) = if card {
        (CARD_W, CARD_H, 1.0, 0.0)
    } else {
        (IND_THICK + 4.0, IND_LEN, 0.0, 1.0)
    };
    let (pw, ph) = ((wd * scale).round() as i32, (hd * scale).round() as i32);
    let mut g = Gfx::new(pw, ph).ok()?;
    g.begin(scale);
    draw_dock(&mut g, wd, hd, m, m, hover, DockCtl::None, prayer);
    g.end_offscreen();
    Some((g.pixels(), pw, ph))
}

#[allow(clippy::too_many_arguments)]
fn draw_dock(g: &mut Gfx, wd: f32, hd: f32, m: f32, c: f32, hover: f32, hot: DockCtl, pv: Option<&PrayerView>) {
    let thick = wd.min(hd);
    let rad = (thick / 2.0) + (16.0 - thick / 2.0) * smoothstep(0.0, 0.6, m);
    let full = Rect::new(0.0, 0.0, wd, hd);
    g.fill_rr(full, rad, WELL.lerp(CARD, m));
    g.stroke_rr(full.inset(0.5), rad - 0.5, WHITE.with_a(0.10 + 0.04 * m), 1.0);

    let dot = (1.0 - m * 4.0).clamp(0.0, 1.0);
    if dot > 0.0 {
        g.alpha = dot;
        if hover > 0.0 {
            g.circle(wd / 2.0, hd / 2.0, 2.2 + 2.6 * hover, LIME.with_a(0.22 * hover));
        }
        g.circle(wd / 2.0, hd / 2.0, 2.2, LIME);
        g.alpha = 1.0;
    }
    draw_card(g, full, c, hot, pv);
}

/// The open card's contents at opacity `c`, clipped to `full`.
fn draw_card(g: &mut Gfx, full: Rect, c: f32, hot: DockCtl, pv: Option<&PrayerView>) {
    if c <= 0.01 {
        return;
    }
    g.push_clip(full);
    g.alpha = c;
    g.text_in(
        Font::Heading,
        "Next prayer",
        Rect::new(20.0, 16.0, 196.0, 24.0),
        17.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    match pv.and_then(|p| p.next.as_ref().map(|n| (p, n))) {
        Some((pv, (next, clock))) => {
            g.text_in(
                Font::Body,
                NAMES[*next],
                Rect::new(20.0, 40.0, 196.0, 20.0),
                14.0,
                col::DIM,
                Weight::Medium,
                Align::Left,
            );
            g.text_in(
                Font::Heading,
                clock,
                Rect::new(18.0, 60.0, 200.0, 52.0),
                40.0,
                LIME,
                Weight::Semi,
                Align::Left,
            );
            if let Some(secs) = pv.next_in {
                g.text_in(
                    Font::Body,
                    &remaining(secs),
                    Rect::new(20.0, 112.0, 196.0, 18.0),
                    12.0,
                    col::DIM,
                    Weight::Regular,
                    Align::Left,
                );
            }
            let track = Rect::new(20.0, 138.0, 196.0, 3.0);
            g.fill_rr(track, 1.5, hex(0x51634B));
            let progress = pv.progress.unwrap_or(0.0).clamp(0.0, 1.0);
            let fill = Rect::new(track.x, track.y, (track.w * progress).max(3.0), track.h);
            g.fill_rr_gradient(fill, 1.5, (fill.x, 0.0), (fill.r(), 0.0), GREEN, LIME);
            let at = PRAYERS.iter().position(|&i| i == *next).unwrap_or(0);
            for k in 1..PRAYERS.len() {
                let i = PRAYERS[(at + k) % PRAYERS.len()];
                let y = 154.0 + (k - 1) as f32 * 24.0;
                g.text_in(
                    Font::Body,
                    NAMES[i],
                    Rect::new(20.0, y, 120.0, 22.0),
                    13.0,
                    hex(0xBBC5BA),
                    Weight::Medium,
                    Align::Left,
                );
                g.text_in(
                    Font::Heading,
                    &hhmm(pv.times[i]),
                    Rect::new(100.0, y, 102.0, 22.0),
                    13.0,
                    col::DIM,
                    Weight::Medium,
                    Align::Right,
                );
                g.circle(212.0, y + 11.0, 1.8, LIME);
            }
        }
        None => {
            g.text_wrap_in(
                Font::Body,
                "Set your location in Waqt to see prayer times here.",
                Rect::new(20.0, 44.0, 196.0, 60.0),
                13.0,
                col::DIM,
                Weight::Regular,
                Align::Left,
            );
        }
    }
    let open = open_btn();
    g.fill_rr_gradient(open, 17.0, (open.x, open.y), (open.r(), open.b()), GREEN, LIME);
    if hot == DockCtl::Open {
        g.fill_rr(open, 17.0, WHITE.with_a(0.12));
    }
    g.text_in(Font::Body, "Open settings", open, 13.0, BLACK, Weight::Semi, Align::Center);
    let hide = hide_btn();
    g.fill_rr(hide, 17.0, WHITE.with_a(if hot == DockCtl::Hide { 0.12 } else { 0.06 }));
    g.text_in(Font::Body, "Hide", hide, 13.0, col::TEXT, Weight::Semi, Align::Center);
    g.alpha = 1.0;
    g.pop_clip();
}
