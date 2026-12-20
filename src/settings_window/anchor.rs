//! Waqt Anchor for the settings window: a circular handle that emerges from
//! the top edge, picks the window up on click-and-release, carries it with
//! no button held, and places it on the next click (Escape cancels).
//!
//! The handle protrudes above the window, so it lives on its own tightly
//! bounded owned layered surface (96×64 DIP) that is shown only while
//! revealed. The settings window itself stays a normal, non-layered window
//! and keeps its design: only a discreet resting mark is drawn on it.
//!
//! First built as a stand-alone prototype, then brought into the app.

use std::cell::Cell;
use std::collections::HashMap;
use std::time::Instant;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::anim::{smoothstep, Anim, Ease};
use super::geom;
use super::{cursor, set_cursor, window_rect, SettingsWindow, BG, BLACK, GREEN, LIME, MID, WHITE};
use crate::gfx::{hex, Gfx, Rect};

/// Surface size (DIP). Outward, the window's top edge sits `ABOVE` from
/// the surface top; the rest overlaps the window by a few DIPs.
pub const PW: f32 = 96.0;
pub const PH: f32 = 64.0;
pub const ABOVE: f32 = 50.0;
/// Handle radius and how far its centre sits from the edge (full reveal).
const RADIUS: f32 = 15.0;
const LIFT: f32 = 12.0;
/// Magnetic attach distance, in DIPs of the target monitor.
pub const SNAP: f32 = 20.0;

const T_RETRACT: usize = 1;
const T_MOVE_WATCH: usize = 2;

thread_local! {
    /// Grab offset (DIPs) while the Anchor carries the window, so a DPI
    /// change mid-move can keep the window under the pointer.
    pub static MOVE_GRAB: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
}

/// Where hovering reveals the handle: the top centre of the window.
pub fn anchor_zone(w: f32) -> Rect {
    Rect::new(w / 2.0 - 48.0, 0.0, 96.0, 16.0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Revealed,
    Moving,
}

pub struct Anchor {
    pub hwnd: HWND,
    gfx: Option<Gfx>,
    pub phase: Phase,
    /// Carried by the keyboard (arrows), not the pointer.
    pub keyboard: bool,
    /// Picked up by press-and-drag: releasing the button places.
    held: bool,
    pub visible: bool,
    /// Hangs down into the window when there is no room above it.
    inward: bool,
    reveal: Anim,
    green: Anim,
    hot: Anim,
    press: Option<POINT>,
    swallow_up: bool,
    tracking: bool,
    grab: (f32, f32),
    origin: RECT,
    last: POINT,
    /// Refresh frames since the pointer last moved during a carry.
    still: u32,
    /// Cached outline geometry by (quantised reveal, inward).
    geo: HashMap<(i32, bool), (ID2D1PathGeometry, ID2D1PathGeometry)>,
}

fn class_name() -> PCWSTR {
    w!("WaqtSettingsAnchor")
}

extern "system" fn surface_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_MOUSEACTIVATE {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        match crate::app::with_app(|a| a.settings_surface_message(hwnd, msg, wp, lp)).flatten() {
            Some(r) => r,
            None => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

impl Anchor {
    /// An owned, hidden layered surface above `owner`.
    pub fn create(owner: HWND) -> Anchor {
        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(surface_proc),
                hInstance: hinst.into(),
                lpszClassName: class_name(),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name(),
                w!("Waqt Anchor"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                owner,
                None,
                hinst,
                None,
            )
            .unwrap_or_default()
        };
        Anchor::new(hwnd)
    }

    pub fn new(hwnd: HWND) -> Anchor {
        Anchor {
            hwnd,
            gfx: None,
            phase: Phase::Idle,
            keyboard: false,
            held: false,
            visible: false,
            inward: false,
            reveal: Anim::new(0.0),
            green: Anim::new(0.0),
            hot: Anim::new(0.0),
            press: None,
            swallow_up: false,
            tracking: false,
            grab: (0.0, 0.0),
            origin: RECT::default(),
            last: POINT::default(),
            still: 0,
            geo: HashMap::new(),
        }
    }

    pub fn wants_frames(&self) -> bool {
        self.reveal.active()
            || self.green.active()
            || self.hot.active()
            || (self.phase == Phase::Moving && !self.keyboard && self.still < 30)
    }

    /// Outline (closed, for the fill) and rim (open, for the stroke) of
    /// the bump at reveal `k`, in surface DIPs. Built once per step.
    fn outline(&mut self, k: f32) -> Option<(ID2D1PathGeometry, ID2D1PathGeometry)> {
        let q = (k * 48.0).round() as i32;
        let key = (q.clamp(0, 72), self.inward);
        if let Some(g) = self.geo.get(&key) {
            return Some(g.clone());
        }
        let gfx = self.gfx.as_ref()?;
        let k = key.0 as f32 / 48.0;
        let (e, dir) = if self.inward { (0.0, 1.0) } else { (ABOVE, -1.0) };
        let cx = PW / 2.0;
        // From the qaf: a soft flare out of the edge, a round crown.
        let outer = 24.0 + 12.0 * k.min(1.0);
        let sx = 13.0 + 6.5 * k.min(1.0);
        let sy = 12.0 * k;
        let crown = 40.5 * k;
        let segs = [
            ((cx - sx - 1.5, e), (cx - sx, e + dir * sy)),
            ((cx, e + dir * crown), (cx + sx, e + dir * sy)),
            ((cx + sx + 1.5, e), (cx + outer, e)),
        ];
        let start = (cx - outer, e);
        let g = (gfx.quad_path(start, &segs, true)?, gfx.quad_path(start, &segs, false)?);
        self.geo.insert(key, g.clone());
        Some(g)
    }

    /// Handle centre in surface DIPs at reveal `k`.
    fn handle_center(&self, k: f32) -> (f32, f32) {
        let (e, dir) = if self.inward { (0.0, 1.0) } else { (ABOVE, -1.0) };
        (PW / 2.0, e + dir * LIFT * k)
    }

    /// Drop the pixels while hidden (the geometry cache is tiny).
    fn release(&mut self) {
        if let Some(g) = self.gfx.as_mut() {
            let _ = g.resize(1, 1);
        }
    }

    pub fn destroy(&mut self) {
        unsafe {
            if !self.hwnd.is_invalid() && IsWindow(self.hwnd).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        self.hwnd = HWND::default();
    }
}

impl SettingsWindow {
    fn anchor_rect(&self) -> (i32, i32, i32, i32) {
        let r = window_rect(self.hwnd);
        let s = self.scale;
        let (pw, ph) = ((PW * s).round() as i32, (PH * s).round() as i32);
        let x = r.left + (geom::w(&r) - pw) / 2;
        let y = if self.anchor.inward {
            r.top
        } else {
            r.top - (ABOVE * s).round() as i32
        };
        (x, y, pw, ph)
    }

    fn anchor_present(&mut self) {
        let (x, y, pw, ph) = self.anchor_rect();
        let s = self.scale;
        let a = &mut self.anchor;
        if a.gfx.is_none() {
            a.gfx = Gfx::new(pw, ph).ok();
        }
        let k = a.reveal.v.max(0.0);
        let outline = a.outline(k);
        let (hx, hy) = a.handle_center(k);
        let (g, hot, moving, inward) = (a.green.v, a.hot.v, a.phase == Phase::Moving, a.inward);
        let hwnd = a.hwnd;
        let Some(gfx) = a.gfx.as_mut() else { return };
        let _ = gfx.resize(pw, ph);
        gfx.begin(s);
        draw_anchor(gfx, k, g, hot, moving, inward, outline, (hx, hy));
        gfx.end_and_present(hwnd, x, y);
    }

    pub(super) fn anchor_frame(&mut self, now: Instant) {
        self.anchor_move_step();
        let a = &mut self.anchor;
        let changed = a.reveal.step(now) | a.green.step(now) | a.hot.step(now);
        if !a.visible {
            return;
        }
        if a.phase == Phase::Idle && !a.reveal.active() && a.reveal.v <= 0.0 {
            // Fully retracted: hide the surface and drop its pixels.
            a.visible = false;
            unsafe {
                let _ = ShowWindow(a.hwnd, SW_HIDE);
            }
            a.release();
            return;
        }
        if changed {
            self.anchor_present();
        }
    }

    /// Pointer entered the top-centre zone of the window.
    pub(super) fn anchor_reveal(&mut self) {
        unsafe {
            let _ = KillTimer(self.anchor.hwnd, T_RETRACT);
        }
        if self.anchor.hwnd.is_invalid() || self.zoomed() || self.dock.collapsed || self.native_drag {
            return;
        }
        if self.anchor.phase == Phase::Idle {
            self.anchor.phase = Phase::Revealed;
            if !self.anchor.visible {
                // No room above (top of the monitor): hang inward instead.
                let r = window_rect(self.hwnd);
                let mon = geom::nearest_monitor(&r);
                self.anchor.inward = r.top - (ABOVE * self.scale) as i32 + 8 < mon.full.top;
            }
        }
        self.anchor.reveal.to(1.0, 280.0, Ease::OutBack);
        if !self.anchor.visible {
            self.anchor.visible = true;
            self.anchor_present();
            unsafe {
                let _ = ShowWindow(self.anchor.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    /// Pointer left the zone (or the window): retract after a short grace.
    pub(super) fn anchor_pointer_left(&mut self) {
        if self.anchor.phase == Phase::Revealed {
            self.anchor_schedule_retract(320);
        }
    }

    fn anchor_schedule_retract(&self, ms: u32) {
        unsafe {
            SetTimer(self.anchor.hwnd, T_RETRACT, ms, None);
        }
    }

    fn anchor_retract_check(&mut self) {
        unsafe {
            let _ = KillTimer(self.anchor.hwnd, T_RETRACT);
        }
        if self.anchor.phase != Phase::Revealed {
            return;
        }
        let c = cursor();
        // Still over the handle, or still in the reveal zone?
        let (x, y, pw, ph) = self.anchor_rect();
        let over_handle = geom::contains(
            &RECT {
                left: x,
                top: y,
                right: x + pw,
                bottom: y + ph,
            },
            c,
        ) && self.anchor.tracking;
        let r = window_rect(self.hwnd);
        let s = self.scale;
        let zone = anchor_zone(geom::w(&r) as f32 / s);
        let over_zone = zone.contains((c.x - r.left) as f32 / s, (c.y - r.top) as f32 / s);
        if over_handle || over_zone {
            return;
        }
        self.anchor.phase = Phase::Idle;
        self.anchor.hot.to(0.0, 120.0, Ease::OutCubic);
        self.anchor.reveal.to(0.0, 180.0, Ease::InCubic);
    }

    /// Hide immediately (minimise, native drag, collapse).
    pub(super) fn anchor_hide_now(&mut self) {
        self.anchor_cancel();
        let a = &mut self.anchor;
        a.phase = Phase::Idle;
        a.reveal.set(0.0);
        a.green.set(0.0);
        a.hot.set(0.0);
        if a.visible {
            a.visible = false;
            unsafe {
                let _ = ShowWindow(a.hwnd, SW_HIDE);
                let _ = KillTimer(a.hwnd, T_RETRACT);
            }
        }
        a.release();
    }

    /// Follow the window after Windows moved it (Snap, Win+arrows, DPI).
    pub(super) fn anchor_reposition(&mut self) {
        if !self.anchor.visible {
            return;
        }
        if self.zoomed() {
            self.anchor_hide_now();
            return;
        }
        let (x, y, pw, _) = self.anchor_rect();
        unsafe {
            let _ = SetWindowPos(self.anchor.hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if self.anchor.gfx.as_ref().map(|g| g.pw) != Some(pw) {
            self.anchor_present();
        }
    }

    // ------------------------------------------------------------- carry

    fn anchor_begin(&mut self, keyboard: bool, held: bool) {
        if self.zoomed() || self.anchor.phase == Phase::Moving {
            return;
        }
        let r = window_rect(self.hwnd);
        let c = cursor();
        let s = self.scale;
        let main = self.hwnd;
        let a = &mut self.anchor;
        a.origin = r;
        a.grab = ((c.x - r.left) as f32 / s, (c.y - r.top) as f32 / s);
        a.phase = Phase::Moving;
        a.keyboard = keyboard;
        a.held = held;
        a.press = None;
        a.last = c;
        a.still = 0;
        a.green.to(1.0, 160.0, Ease::OutCubic);
        a.reveal.to(1.0, 160.0, Ease::OutCubic);
        unsafe {
            let _ = KillTimer(a.hwnd, T_RETRACT);
            // Escape and focus loss need the window to be the active one.
            let _ = SetForegroundWindow(main);
            if !keyboard {
                MOVE_GRAB.with(|g| g.set(Some(a.grab)));
                SetCapture(a.hwnd);
                set_cursor(IDC_SIZEALL);
                // Capture without a held button only covers our own
                // windows; this slow timer (alive only while carrying)
                // catches up if a fast flick outruns the window.
                SetTimer(a.hwnd, T_MOVE_WATCH, 50, None);
            }
        }
        if !self.anchor.visible {
            self.anchor_reveal();
            self.anchor.phase = Phase::Moving;
        }
    }

    pub(super) fn anchor_keyboard_move(&mut self) {
        if self.dock.collapsed {
            return;
        }
        if !self.anchor.visible {
            self.anchor_reveal();
        }
        self.anchor_begin(true, false);
    }

    /// One reposition per frame, from the latest pointer position: every
    /// pointer event in between is coalesced into this.
    fn anchor_move_step(&mut self) {
        let a = &mut self.anchor;
        if a.phase != Phase::Moving || a.keyboard {
            return;
        }
        let c = cursor();
        if c.x == a.last.x && c.y == a.last.y {
            a.still = a.still.saturating_add(1);
            return;
        }
        a.last = c;
        a.still = 0;
        let s = self.scale;
        let cur = window_rect(self.hwnd);
        let target = geom::at(&cur, c.x - (a.grab.0 * s).round() as i32, c.y - (a.grab.1 * s).round() as i32);
        self.move_window_to(target, c);
    }

    fn move_window_to(&mut self, target: RECT, probe: POINT) {
        let mon = geom::monitor_at(probe);
        let (r, side) = geom::magnet(target, mon.work, (SNAP * mon.scale) as i32);
        let cur = window_rect(self.hwnd);
        if (r.left, r.top) != (cur.left, cur.top) {
            unsafe {
                let _ = SetWindowPos(self.hwnd, None, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            // A DPI change mid-move resizes the window; pick up the scale
            // now so the handle stays under the pointer.
            self.scale = super::dpi_scale(self.hwnd);
            let (x, y, pw, _) = self.anchor_rect();
            unsafe {
                let _ = SetWindowPos(self.anchor.hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if self.anchor.gfx.as_ref().map(|g| g.pw) != Some(pw) {
                self.anchor_present();
            }
        }
        if side != self.attach {
            self.attach = side;
            self.invalidate();
        }
    }

    pub(super) fn anchor_nudge(&mut self, dx: f32, dy: f32) {
        let s = self.scale;
        let cur = window_rect(self.hwnd);
        let target = geom::at(&cur, cur.left + (dx * s).round() as i32, cur.top + (dy * s).round() as i32);
        let centre = POINT {
            x: (target.left + target.right) / 2,
            y: (target.top + target.bottom) / 2,
        };
        // Arrow steps escape the magnet: only attach on the step that
        // lands inside it from outside.
        let mon = geom::monitor_at(centre);
        if geom::attach_of(&cur, &mon.work).docked() {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    target.left,
                    target.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            self.anchor_reposition();
            self.attach = geom::attach_of(&target, &mon.work);
            self.invalidate();
        } else {
            self.move_window_to(target, centre);
        }
    }

    pub(super) fn anchor_place(&mut self) {
        self.anchor_end(true);
    }

    pub(super) fn anchor_cancel(&mut self) {
        self.anchor_end(false);
    }

    pub(super) fn anchor_moving(&self) -> bool {
        self.anchor.phase == Phase::Moving
    }

    pub(super) fn anchor_keyboard(&self) -> bool {
        self.anchor.phase == Phase::Moving && self.anchor.keyboard
    }

    pub(super) fn anchor_visible(&self) -> bool {
        self.anchor.visible
    }

    /// Leave move mode. Safe to call twice or re-entrantly: the phase is
    /// changed before anything that can send us messages.
    fn anchor_end(&mut self, commit: bool) {
        if self.anchor.phase != Phase::Moving {
            return;
        }
        let a = &mut self.anchor;
        a.phase = Phase::Revealed;
        a.keyboard = false;
        a.held = false;
        a.press = None;
        a.green.to(0.0, 240.0, Ease::OutCubic);
        MOVE_GRAB.with(|g| g.set(None));
        unsafe {
            let _ = KillTimer(a.hwnd, T_MOVE_WATCH);
            if GetCapture() == a.hwnd {
                let _ = ReleaseCapture();
            }
        }
        if !commit {
            let o = self.anchor.origin;
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    o.left,
                    o.top,
                    geom::w(&o),
                    geom::h(&o),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            self.scale = super::dpi_scale(self.hwnd);
        }
        self.anchor_reposition();
        self.arm_autohide();
        self.invalidate();
        set_cursor(IDC_ARROW);
        self.anchor_schedule_retract(900);
    }

    // ---------------------------------------------------- surface input

    pub(super) fn anchor_msg(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        unsafe {
            match msg {
                WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
                WM_SETCURSOR => {
                    set_cursor(if self.anchor.phase == Phase::Moving {
                        IDC_SIZEALL
                    } else {
                        IDC_HAND
                    });
                    Some(LRESULT(1))
                }
                WM_MOUSEMOVE => {
                    if self.anchor.phase == Phase::Moving {
                        if !self.anchor.keyboard {
                            self.anchor.still = 0;
                            set_cursor(IDC_SIZEALL);
                        }
                        return Some(LRESULT(0));
                    }
                    if !self.anchor.tracking {
                        self.anchor.tracking = true;
                        crate::win::track_mouse_leave(self.anchor.hwnd);
                    }
                    let _ = KillTimer(self.anchor.hwnd, T_RETRACT);
                    if self.anchor.phase == Phase::Idle {
                        self.anchor_reveal();
                    }
                    self.anchor.hot.to(1.0, 120.0, Ease::OutCubic);
                    // Press and drag also works, like a classic title bar.
                    if let Some(p) = self.anchor.press {
                        let c = cursor();
                        let held = (wp.0 & 0x0001) != 0;
                        if held && ((c.x - p.x).abs() > 4 || (c.y - p.y).abs() > 4) {
                            self.anchor_begin(false, true);
                        }
                    }
                    Some(LRESULT(0))
                }
                super::WM_MOUSELEAVE_ => {
                    self.anchor.tracking = false;
                    self.anchor.hot.to(0.0, 160.0, Ease::OutCubic);
                    self.anchor_pointer_left();
                    Some(LRESULT(0))
                }
                WM_LBUTTONDOWN => {
                    match self.anchor.phase {
                        Phase::Moving => {
                            // The placing click is ours alone: it never
                            // reaches a control under the window.
                            self.anchor.swallow_up = true;
                            self.anchor_place();
                        }
                        _ => {
                            self.anchor.press = Some(cursor());
                            SetCapture(self.anchor.hwnd);
                        }
                    }
                    Some(LRESULT(0))
                }
                WM_LBUTTONUP => {
                    if self.anchor.swallow_up {
                        self.anchor.swallow_up = false;
                    } else if self.anchor.phase == Phase::Moving && self.anchor.held {
                        self.anchor_place();
                    } else if self.anchor.press.take().is_some() {
                        // Click and release: pick the window up.
                        self.anchor_begin(false, false);
                    }
                    Some(LRESULT(0))
                }
                WM_RBUTTONDOWN => {
                    self.anchor_cancel();
                    Some(LRESULT(0))
                }
                WM_CAPTURECHANGED => {
                    if HWND(lp.0 as _) != self.anchor.hwnd {
                        self.anchor.press = None;
                        self.anchor_cancel();
                    }
                    Some(LRESULT(0))
                }
                WM_CANCELMODE => {
                    self.anchor_cancel();
                    None
                }
                WM_TIMER => {
                    match wp.0 {
                        T_RETRACT => self.anchor_retract_check(),
                        T_MOVE_WATCH => {
                            // Wake the frame loop if the pointer moved while
                            // outside our windows.
                            let c = cursor();
                            if c.x != self.anchor.last.x || c.y != self.anchor.last.y {
                                self.anchor.still = 0;
                            }
                        }
                        _ => {}
                    }
                    Some(LRESULT(0))
                }
                WM_DPICHANGED => Some(LRESULT(0)),
                _ => None,
            }
        }
    }
}

/// The revealed handle (or, with `carrying`, the green carried state)
/// rendered offscreen at `scale`: (premultiplied BGRA, width, height).
pub fn demo(scale: f32, carrying: bool) -> Option<(Vec<u8>, i32, i32)> {
    let (pw, ph) = ((PW * scale).round() as i32, (PH * scale).round() as i32);
    let mut a = Anchor::new(HWND::default());
    a.gfx = Some(Gfx::new(pw, ph).ok()?);
    let outline = a.outline(1.0);
    let centre = a.handle_center(1.0);
    let g = a.gfx.as_mut()?;
    g.begin(scale);
    draw_anchor(g, 1.0, if carrying { 1.0 } else { 0.0 }, 1.0, false, false, outline, centre);
    g.end_offscreen();
    Some((g.pixels(), pw, ph))
}

#[allow(clippy::too_many_arguments)]
fn draw_anchor(
    g: &mut Gfx,
    k: f32,
    green: f32,
    hot: f32,
    moving: bool,
    inward: bool,
    outline: Option<(ID2D1PathGeometry, ID2D1PathGeometry)>,
    (hx, hy): (f32, f32),
) {
    if moving {
        // Alpha 1/255: invisible, but it keeps the placing click on our
        // surface when the magnet shifts the window under the pointer.
        g.fill_rect(Rect::new(0.0, 0.0, PW, PH), BLACK.with_a(1.0 / 255.0));
    }
    let cx = PW / 2.0;
    let outer = 24.0 + 12.0 * k.min(1.0);
    if !inward {
        // Cover the resting mark under the bump so the handle reads as
        // growing out of the window itself.
        g.alpha = smoothstep(0.0, 0.35, k);
        g.fill_rect(Rect::new(cx - outer + 1.0, ABOVE - 0.5, 2.0 * outer - 2.0, 12.0), BG);
        g.alpha = 1.0;
    }
    if let Some((fill, rim)) = outline {
        g.fill_geometry(&fill, BG);
        let rim_c = WHITE.lerp(MID, 0.25 * hot).with_a((0.10 + 0.08 * hot) * k.clamp(0.0, 1.0));
        g.stroke_geometry(&rim, rim_c, 1.0);
    }
    let r = RADIUS * k.clamp(0.0, 1.2).powf(0.8);
    if r < 1.5 {
        return;
    }
    let show = smoothstep(0.15, 0.6, k);
    g.alpha = show;
    let dark = hex(0x111811).lerp(hex(0x1A241B), hot * (1.0 - green));
    g.circle(hx, hy, r, dark);
    if green > 0.0 {
        g.alpha = show * green;
        g.fill_rr_gradient(
            Rect::new(hx - r, hy - r, 2.0 * r, 2.0 * r),
            r,
            (hx - r, hy - r),
            (hx + r, hy + r),
            GREEN,
            LIME,
        );
        g.alpha = show;
    }
    g.stroke_circle(hx, hy, r, LIME, 1.5);
    let plus = LIME.lerp(hex(0x10200D), green);
    let arm = r * 0.36;
    g.line(hx - arm, hy, hx + arm, hy, plus, 1.6);
    g.line(hx, hy - arm, hx, hy + arm, plus, 1.6);
    g.alpha = 1.0;
}
