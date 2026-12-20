//! Temporary screen-wide prayer effects.
//!
//! The overlay is deliberately separate from the interactive notch window:
//! it never activates, never accepts input and owns no scheduler state.

use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI}, WindowsAndMessaging::*},
    },
};

use crate::gfx::{col, Gfx, Rect};
use crate::notification::{
    edge_glow, edge_pulse, entrance_flash, presentation_alpha, repeat_glow, ripple, MonitorTarget, NotificationStyle, Presentation,
    IMMERSIVE_PERIOD, IMMERSIVE_SECONDS, RIPPLES,
};

const OVERLAY_CLASS: PCWSTR = w!("WaqtNotificationOverlay");

fn overlay_ex_style() -> WINDOW_EX_STYLE {
    WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT
}

fn logical_extent(pixel_width: i32, pixel_height: i32, scale: f32) -> (f32, f32) {
    (pixel_width as f32 / scale.max(0.01), pixel_height as f32 / scale.max(0.01))
}

extern "system" fn overlay_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(-1); // HTTRANSPARENT
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// How far the Indicator's edge lights (and their glow) reach in from the
/// screen edge, in DIPs.
const STRIP: f32 = 36.0;

/// The Indicator's lights only ever touch the screen edge, so they are
/// drawn into four thin windows along it instead of one the size of the
/// monitor: a lap costs a few thin strips per frame, not a full-screen
/// redraw, so it can keep going until the prayer is acknowledged.
struct EdgeStrips {
    /// Top, bottom, left, right.
    windows: [HWND; 4],
    /// One renderer for the two long strips, one for the two side strips.
    across: Gfx,
    down: Gfx,
    shown: bool,
}

impl EdgeStrips {
    fn create(instance: HINSTANCE) -> Result<Self> {
        let mut windows = [HWND::default(); 4];
        for window in windows.iter_mut() {
            *window = unsafe {
                CreateWindowExW(
                    overlay_ex_style(),
                    OVERLAY_CLASS,
                    w!("Waqt prayer light"),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    instance,
                    None,
                )?
            };
        }
        Ok(Self { windows, across: Gfx::new(1, 1)?, down: Gfx::new(1, 1)?, shown: false })
    }

    /// The strips of a `width` x `height` DIP monitor: (x, y, w, h) DIPs.
    fn rects(width: f32, height: f32) -> [Rect; 4] {
        let t = STRIP.min(height / 2.0).min(width / 2.0);
        [
            Rect::new(0.0, 0.0, width, t),
            Rect::new(0.0, height - t, width, t),
            Rect::new(0.0, t, t, height - 2.0 * t),
            Rect::new(width - t, t, t, height - 2.0 * t),
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, monitor: RECT, scale: f32, width: f32, height: f32, reach: f32, opacity: f32, strength: f32) {
        for (k, r) in Self::rects(width, height).into_iter().enumerate() {
            let (x, y) = ((r.x * scale).round() as i32, (r.y * scale).round() as i32);
            let (pw, ph) = (((r.r() * scale).round() as i32 - x).max(1), ((r.b() * scale).round() as i32 - y).max(1));
            let g = if k < 2 { &mut self.across } else { &mut self.down };
            let _ = g.resize(pw, ph);
            g.begin(scale);
            g.set_offset(-x as f32 / scale, -y as f32 / scale);
            draw_pulse(g, width, height, reach, opacity, strength);
            g.end_and_present(self.windows[k], monitor.left + x, monitor.top + y);
        }
        if !self.shown {
            self.shown = true;
            for window in self.windows {
                unsafe {
                    let _ = SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
            }
        }
    }

    fn hide(&mut self) {
        if self.shown {
            self.shown = false;
            for window in self.windows {
                unsafe {
                    let _ = ShowWindow(window, SW_HIDE);
                }
            }
            let _ = self.across.resize(1, 1);
            let _ = self.down.resize(1, 1);
        }
    }
}

impl Drop for EdgeStrips {
    fn drop(&mut self) {
        for window in self.windows {
            unsafe {
                let _ = DestroyWindow(window);
            }
        }
    }
}

/// Two thin lights leave the notch, one each way (left: anticlockwise,
/// right: clockwise), run all the way round the screen edge, cross at the
/// bottom centre and come home to the notch. `reach` is how far round they
/// are (0 at the notch, 1 home again). Kept subtle: a crisp line with a
/// soft glow, fading along its tail.
fn draw_pulse(g: &mut Gfx, width: f32, height: f32, reach: f32, opacity: f32, strength: f32) {
    if opacity <= 0.001 {
        return;
    }
    let perimeter = 2.0 * (width + height);
    // They leave from beside the triangle and come home to it.
    let start = (crate::notch::MINIMAL_WIDTH / 2.0 + crate::notch::MINIMAL_BASE_OVERHANG).min(width / 2.0);
    let end = perimeter - start;
    let trail = (width.min(height) * 0.32).min(perimeter * 0.15);
    let head = start + (end - start) * reach;
    // Corners along the clockwise path from the top centre.
    let corners = [width / 2.0, width / 2.0 + height, width * 1.5 + height, width * 1.5 + 2.0 * height];
    // A point `d` along the clockwise path, mirrored for the other light.
    let point = |d: f32, mirror: bool| -> (f32, f32) {
        let (x, y) = if d <= corners[0] {
            (width / 2.0 + d, 0.0)
        } else if d <= corners[1] {
            (width, d - corners[0])
        } else if d <= corners[2] {
            (width - (d - corners[1]), height)
        } else if d <= corners[3] {
            (0.0, height - (d - corners[2]))
        } else {
            (d - corners[3], 0.0)
        };
        if mirror {
            (width - x, y)
        } else {
            (x, y)
        }
    };
    let a = opacity * (0.55 + strength * 0.35);
    let lime = col::ACCENT;
    let pieces = 18;
    for mirror in [false, true] {
        for k in 0..pieces {
            let f0 = k as f32 / pieces as f32;
            let f1 = (k + 1) as f32 / pieces as f32;
            let d0 = (head - trail * (1.0 - f0)).max(start);
            let d1 = (head - trail * (1.0 - f1)).max(start);
            if d1 - d0 < 0.5 {
                continue;
            }
            // Brightest at the head, fading along the tail.
            let fade = f1 * f1;
            let mut stroke = |p0: (f32, f32), p1: (f32, f32)| {
                g.line(p0.0, p0.1, p1.0, p1.1, lime.with_a(a * fade * 0.10), 22.0);
                g.line(p0.0, p0.1, p1.0, p1.1, lime.with_a(a * fade * 0.28), 8.0);
                g.line(p0.0, p0.1, p1.0, p1.1, lime.with_a(a * fade * 0.95), 3.0);
            };
            // A segment that turns a corner is drawn as two lines.
            let mut from = point(d0, mirror);
            for c in corners.into_iter().filter(|c| d0 < *c && d1 > *c) {
                let turn = point(c, mirror);
                stroke(from, turn);
                from = turn;
            }
            stroke(from, point(d1, mirror));
        }
        // A small bright head.
        let (hx, hy) = point(head, mirror);
        g.glow(hx, hy, 26.0, 26.0, lime.with_a(a * 0.35));
    }
}

pub struct NotificationOverlay {
    hwnd: HWND,
    strips: Option<EdgeStrips>,
    gfx: Gfx,
    active: bool,
    rect: RECT,
    scale: f32,
    /// The last frame is the settled still: no need to draw it again.
    still: bool,
    drawn: Option<(NotificationStyle, u8, u32)>,
    /// Which Immersive burst is playing (0 = the first). Further bursts
    /// start only while the adhan plays.
    burst: u32,
    last_elapsed: f64,
}

impl NotificationOverlay {
    pub fn create() -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(overlay_wndproc),
                hInstance: instance.into(),
                lpszClassName: OVERLAY_CLASS,
                ..Default::default()
            };
            let _ = RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                overlay_ex_style(),
                OVERLAY_CLASS,
                w!("Waqt prayer effect"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                instance,
                None,
            )?;
            Ok(Self {
                hwnd,
                strips: EdgeStrips::create(instance.into()).ok(),
                gfx: Gfx::new(1, 1)?,
                active: false,
                rect: RECT::default(),
                scale: 1.0,
                still: false,
                drawn: None,
                burst: 0,
                last_elapsed: 0.0,
            })
        }
    }

    fn monitor_for(target: MonitorTarget, owner: HWND) -> HMONITOR {
        unsafe {
            match target {
                MonitorTarget::Primary => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
                MonitorTarget::Pointer => {
                    let mut point = POINT::default();
                    let _ = GetCursorPos(&mut point);
                    MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
                }
                MonitorTarget::Selected => MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            }
        }
    }

    fn place(&mut self, presentation: &Presentation, owner: HWND, show: bool) {
        unsafe {
            let monitor = Self::monitor_for(presentation.monitor_target, owner);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            self.scale = dpi_x as f32 / 96.0;
            self.rect = info.rcMonitor;
            let width = (self.rect.right - self.rect.left).max(1);
            let height = (self.rect.bottom - self.rect.top).max(1);
            let _ = self.gfx.resize(width, height);
            let mut flags = if show { SWP_NOACTIVATE | SWP_SHOWWINDOW } else { SWP_NOACTIVATE };
            // Only the first frame lifts the effect to the top; after that
            // it keeps its place under the notch's prayer card.
            if self.active {
                flags |= SWP_NOZORDER;
            }
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, self.rect.left, self.rect.top, width, height, flags);
        }
    }

    /// Draw the effect for this moment. Returns true if a new frame was
    /// put on screen (the notch then lifts its card above it). `repeat`
    /// keeps the Immersive ripples coming (the adhan is still playing).
    pub fn render(&mut self, presentation: &Presentation, elapsed: f64, remaining: f64, owner: HWND, show: bool, repeat: bool) -> bool {
        let style = presentation.style;
        if !style.draws_on_overlay() {
            self.cancel();
            return false;
        }
        if elapsed < self.last_elapsed || !self.active {
            self.burst = 0;
        }
        self.last_elapsed = elapsed;
        // The Indicator's lights lap the edge in their own thin windows:
        // once, or until the prayer is acknowledged.
        let done = crate::notification::animation_seconds(style);
        if style == NotificationStyle::Indicator {
            self.hide_full();
            if !presentation.animate || (!repeat && elapsed >= done) {
                self.cancel();
                return false;
            }
            return self.render_strips(presentation, elapsed, remaining, owner, repeat);
        }
        // Each new Immersive burst starts on the period, while repeating.
        if style == NotificationStyle::ImmersiveRings && presentation.animate && repeat {
            let due = (elapsed / IMMERSIVE_PERIOD).floor() as u32;
            self.burst = self.burst.max(due);
        }
        let local = elapsed - f64::from(self.burst) * IMMERSIVE_PERIOD;
        // The effect moves only during its entrance (or a burst) and its
        // exit; in between it is one still frame, so a game never pays for
        // a redraw.
        let settled = !presentation.animate
            || match style {
                NotificationStyle::ImmersiveRings => local >= IMMERSIVE_SECONDS,
                _ => elapsed >= done,
            };
        let exiting = presentation.animate && remaining < 0.25;
        let key = (style, presentation.intensity, self.burst);
        if self.active && settled && !exiting && self.still && self.drawn == Some(key) {
            return false;
        }
        self.drawn = Some(key);
        self.place(presentation, owner, show);
        let (width, height) = logical_extent(self.gfx.pw, self.gfx.ph, self.scale);
        let exit = presentation_alpha(remaining, presentation.animate);
        let strength = f32::from(presentation.intensity.min(100)) / 100.0;
        self.gfx.begin(self.scale);
        match style {
            NotificationStyle::ImmersiveRings => {
                let glow = if self.burst == 0 {
                    edge_glow(style, elapsed, presentation.animate)
                } else {
                    repeat_glow(local)
                };
                self.draw_edges(width, height, glow * exit, strength);
                self.draw_ripples(width, height, local, self.burst == 0, exit, strength, presentation.animate);
            }
            _ => {
                let glow = edge_glow(style, elapsed, presentation.animate);
                self.draw_edges(width, height, glow * exit, strength);
            }
        }
        self.gfx.end_and_present(self.hwnd, self.rect.left, self.rect.top);
        let first = !self.active;
        self.active = true;
        self.still = settled && !exiting;
        first
    }

    /// A clean glow around every screen edge, brightest at the edge and
    /// strongest along the top, under the notch: noticeable over a game
    /// without covering its centre.
    fn draw_edges(&mut self, width: f32, height: f32, level: f32, strength: f32) {
        if level <= 0.001 {
            return;
        }
        let a = level * (0.55 + strength * 0.45);
        let short = width.min(height);
        let band = short * (0.085 + strength * 0.055);
        let lime = col::ACCENT;
        let green = col::GREEN;
        let clear = green.with_a(0.0);
        // Wide soft bands on all four sides...
        let sides = [
            (Rect::new(0.0, 0.0, width, band * 1.35), (0.0, 0.0), (0.0, band * 1.35)),
            (Rect::new(0.0, height - band, width, band), (0.0, height), (0.0, height - band)),
            (Rect::new(0.0, 0.0, band, height), (0.0, 0.0), (band, 0.0)),
            (Rect::new(width - band, 0.0, band, height), (width, 0.0), (width - band, 0.0)),
        ];
        for (r, from, to) in sides {
            self.gfx.fill_rr_gradient(r, 0.0, from, to, green.with_a(a * 0.55), clear);
        }
        // ...a bright, thin rim right at the edge...
        let rim = (band * 0.16).max(4.0);
        let rims = [
            (Rect::new(0.0, 0.0, width, rim), (0.0, 0.0), (0.0, rim)),
            (Rect::new(0.0, height - rim, width, rim), (0.0, height), (0.0, height - rim)),
            (Rect::new(0.0, 0.0, rim, height), (0.0, 0.0), (rim, 0.0)),
            (Rect::new(width - rim, 0.0, rim, height), (width, 0.0), (width - rim, 0.0)),
        ];
        for (r, from, to) in rims {
            self.gfx.fill_rr_gradient(r, 0.0, from, to, lime.with_a(a * 0.95), lime.with_a(0.0));
        }
        // ...and a halo below the notch, where the reminder card sits.
        self.gfx.glow(width / 2.0, 0.0, width * 0.30, height * 0.22, lime.with_a(a * 0.45));
    }

    /// Rings ripple out from the notch across the whole screen.
    #[allow(clippy::too_many_arguments)]
    fn draw_ripples(&mut self, width: f32, height: f32, elapsed: f64, first: bool, exit: f32, strength: f32, animate: bool) {
        // The flash marks the start only; repeats are the rings alone.
        let flash = if first { entrance_flash(elapsed, animate) * exit } else { 0.0 };
        if flash > 0.001 {
            self.gfx.fill_rect(
                Rect::new(0.0, 0.0, width, height),
                col::GREEN.with_a(flash * (0.10 + strength * 0.08)),
            );
        }
        let (cx, cy) = (width / 2.0, 0.0);
        let farthest = (width / 2.0).hypot(height);
        let thick = 0.75 + strength * 0.5;
        for index in 0..RIPPLES {
            let Some((reach, opacity)) = ripple(index, elapsed, animate) else {
                continue;
            };
            let a = opacity * exit;
            if a <= 0.001 {
                continue;
            }
            let r = farthest * reach;
            let c = col::ACCENT.lerp(col::GREEN, reach * 0.8);
            // A soft halo, a body and a crisp core make each ring read as
            // light rather than a flat line.
            self.gfx.stroke_circle(cx, cy, r, c.with_a(a * 0.12), 34.0 * thick);
            self.gfx.stroke_circle(cx, cy, r, c.with_a(a * 0.30), 12.0 * thick);
            self.gfx.stroke_circle(cx, cy, r, c.with_a(a * 0.95), 3.0 * thick);
        }
    }

    /// The Indicator's frame, on the edge strips. True on its first frame.
    fn render_strips(&mut self, presentation: &Presentation, elapsed: f64, remaining: f64, owner: HWND, repeat: bool) -> bool {
        let monitor = Self::monitor_for(presentation.monitor_target, owner);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        unsafe {
            let _ = GetMonitorInfoW(monitor, &mut info);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        }
        let scale = dpi_x as f32 / 96.0;
        let rect = info.rcMonitor;
        let (width, height) = logical_extent(rect.right - rect.left, rect.bottom - rect.top, scale);
        let exit = presentation_alpha(remaining, presentation.animate);
        let strength = f32::from(presentation.intensity.min(100)) / 100.0;
        let (reach, opacity) = edge_pulse(elapsed, presentation.animate, repeat).unwrap_or((0.0, 0.0));
        let Some(strips) = self.strips.as_mut() else { return false };
        // Between laps there is nothing to draw: one clear frame, then rest.
        let lit = opacity * exit > 0.001;
        if !lit && self.still {
            return false;
        }
        strips.draw(rect, scale, width, height, reach, opacity * exit, strength);
        self.still = !lit;
        let first = !self.active;
        self.active = true;
        first
    }

    /// Put the full-screen effect window away (the strips may stay).
    fn hide_full(&mut self) {
        if self.gfx.pw > 1 {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            let _ = self.gfx.resize(1, 1);
        }
    }

    pub fn cancel(&mut self) {
        if let Some(strips) = self.strips.as_mut() {
            strips.hide();
        }
        if self.active {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.active = false;
            self.still = false;
            // Free the monitor-sized frame buffer until the next reminder.
            let _ = self.gfx.resize(1, 1);
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn snapshot(&self) -> (i32, i32, Vec<u8>, Option<(i32, i32, i32, i32)>) {
        (self.gfx.pw, self.gfx.ph, self.gfx.pixels(), self.gfx.bbox())
    }
}

impl Drop for NotificationOverlay {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_is_layered_click_through_and_never_activates() {
        let flags = overlay_ex_style().0;
        for required in [
            WS_EX_LAYERED.0,
            WS_EX_TOPMOST.0,
            WS_EX_TOOLWINDOW.0,
            WS_EX_NOACTIVATE.0,
            WS_EX_TRANSPARENT.0,
        ] {
            assert_ne!(flags & required, 0);
        }
    }

    #[test]
    fn overlay_geometry_is_dpi_independent() {
        assert_eq!(logical_extent(1920, 1080, 1.0), (1920.0, 1080.0));
        assert_eq!(logical_extent(1920, 1080, 1.25), (1536.0, 864.0));
        assert_eq!(logical_extent(1920, 1080, 1.5), (1280.0, 720.0));
    }
}
