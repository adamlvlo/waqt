//! Drawing the notch: the resting shapes, the open panel with its tab
//! bar, reminders and toasts, and tooltips.

use super::frame::ease_out;
use super::layout::Mode;
use super::{App, CANVAS, ID_ACK, ID_GEAR, ID_SHAPE, ID_TOAST_BODY, OWNER_APP, OWNER_TOAST, PAD, TAB_GAP, TAB_H};
use crate::gfx::*;
use crate::modules::{Glance, Toast};
use crate::notch;
use crate::notification::{self, NotificationStyle, Presentation};
use crate::store::NotchStyle;
use crate::time::Now;
use crate::ui::{Hit, Ui};

/// The acknowledgement, on the compact styles and on the cards.
const ACK_SHORT: &str = "Going to pray";
const ACK_LONG: &str = "I\u{2019}m going to pray";
const ACK_TIP: &str = "Acknowledge the prayer time. The adhan plays for at least 10 seconds.";

/// How long the pointer rests on a control before its tooltip shows.
const TIP_DELAY: f64 = 0.6;

/// The tab switch runs this long (s).
const SWITCH_SECS: f64 = 0.32;

/// The surface a reminder style draws on, inside the animated notch rect.
/// The card styles sit a little below the edge.
fn reminder_surface(r: Rect, style: NotificationStyle) -> Rect {
    let gap: f32 = if matches!(style, NotificationStyle::Indicator | NotificationStyle::TimeCapsule) { 0.0 } else { 6.0 };
    Rect::new(r.x, r.y + gap.min(r.h), r.w, (r.h - gap).max(0.0))
}

fn shifted(r: Rect, dx: f32) -> Rect {
    Rect::new(r.x + dx, r.y, r.w, r.h)
}

/// Draw a countdown ring that fills clockwise from 12 o'clock.
/// The media visualiser: five bars that grow out of the centre line as
/// they fade in.
fn pill_bars(g: &mut Gfx, cx: f32, cy: f32, shown: f32, t: f64) {
    const BARS: usize = 5;
    let (width, gap) = (2.5, 2.5);
    let span = BARS as f32 * width + (BARS - 1) as f32 * gap;
    let x0 = cx - span / 2.0;
    for k in 0..BARS {
        let phase = t * (5.0 + k as f64 * 1.7) + k as f64 * 1.3;
        let level = 0.25 + (phase.sin() * 0.5 + 0.5) as f32 * 0.75;
        let h = (3.0 + level * 9.0) * (0.4 + 0.6 * shown);
        g.fill_rr(Rect::new(x0 + k as f32 * (width + gap), cy - h / 2.0, width, h), width / 2.0, col::TEXT);
    }
}

/// Water: the prayer ring's twin in water blue, filling anticlockwise from
/// the top as the day's goal is drunk, with a drop where the prayer ring
/// has its dot.
fn pill_water(g: &mut Gfx, cx: f32, cy: f32, share: f32) {
    let (radius, width) = (7.5, 2.0);
    g.stroke_circle(cx, cy, radius, col::SURFACE_ACTIVE, width);
    let share = share.clamp(0.0, 1.0);
    if share >= 0.999 {
        g.stroke_circle(cx, cy, radius, col::BLUE, width);
    } else if share > 0.0 {
        g.arc(cx, cy, radius, 0.0, -notch::progress_sweep(share), col::BLUE, width);
    }
    g.icon(glyph::DROP, Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0), 8.0, col::BLUE);
}

/// Performance: the processor's or memory's last few seconds as one small
/// line, the newest reading marked with a dot. Low and flat reads as idle;
/// a climb at the right means something just got busy.
fn pill_trace(g: &mut Gfx, cx: f32, cy: f32, levels: &[f32], ink: Color) {
    const W: f32 = 24.0;
    const H: f32 = 12.0;
    let slots = crate::modules::monitor::GLANCE;
    if levels.len() < 2 {
        return;
    }
    // Readings fill in from the right until the line is full width.
    let step = W / (slots - 1) as f32;
    let (x0, bottom) = (cx + W / 2.0 - step * (levels.len() - 1) as f32, cy + H / 2.0);
    let pts: Vec<(f32, f32)> = levels.iter().enumerate().map(|(k, v)| (x0 + k as f32 * step, bottom - v.clamp(0.0, 1.0) * H)).collect();
    g.smooth_line(&pts, col::TEXT.with_a(0.85), 1.5);
    if let Some(&(x, y)) = pts.last() {
        g.circle(x, y, 2.0, ink);
    }
}

fn countdown_ring(g: &mut Gfx, cx: f32, cy: f32, radius: f32, progress: Option<f32>, width: f32) {
    g.stroke_circle(cx, cy, radius, col::SURFACE_ACTIVE, width);
    match progress.map(|p| p.clamp(0.0, 1.0)) {
        Some(p) if p >= 0.999 => g.stroke_circle(cx, cy, radius, col::ACCENT, width),
        Some(p) if p > 0.0 => g.arc(cx, cy, radius, 0.0, notch::progress_sweep(p), col::ACCENT, width),
        _ => {}
    }
}

impl App {
    fn ui(&mut self, owner: usize, mouse: (f32, f32), t: f64) -> Ui<'_> {
        Ui { g: &mut self.gfx, hits: &mut self.hits, module: owner, mouse, t }
    }

    /// The whole notch as a hit, so clicks anywhere on it count even while
    /// its content is still fading in.
    fn shape_hit(&mut self, rect: Rect) {
        self.hits.insert(0, Hit { rect, module: OWNER_APP, id: ID_SHAPE, tip: "" });
    }

    /// Draw one frame. `left` is how far the shape still has to move.
    pub(super) fn render(&mut self, target: (f32, f32, f32), left: f32) {
        let t = self.now();
        let (along, depth, radius) = self.size;
        let edge = self.edge();
        let mode = self.mode();
        if left <= 0.0 {
            self.float_gap = self.float_target();
        }
        let mut shape = self.edge_rect(along, depth);
        let mut goal = self.edge_rect(target.0, target.1);
        if self.float_gap > 0.01 {
            shape = notch::floating_rect(shape, edge, self.float_gap);
            goal = notch::floating_rect(goal, edge, self.float_target());
        }
        // Content fades in on its own clock as the notch changes shape (it
        // used to follow the spring, so it dimmed again whenever the shape
        // overshot: the flicker). The old content fades out meanwhile.
        let since = t - self.mode_at;
        let content_alpha = match mode {
            Mode::Resting => super::frame::content_fade(since, 0.10, 0.18),
            _ => super::frame::content_fade(since, 0.06, 0.20),
        };
        let leaving = (1.0 - (since / 0.12) as f32).clamp(0.0, 1.0);
        let from_rest = self.previous_mode == Mode::Resting && mode != Mode::Resting && leaving > 0.0;

        self.hits.clear();
        self.gfx.begin(self.scale);
        if depth >= 0.5 {
            match self.reminder_style() {
                Some(style) => self.paint_reminder_shape(style, shape, goal, content_alpha, t),
                None if mode == Mode::Resting && notch::shape_for(self.look()) == notch::RestingShape::Capsule => {
                    self.gfx.fill_rr(shape, radius, col::NOTCH);
                    self.gfx.alpha = content_alpha;
                    self.paint_resting(goal, t);
                    self.gfx.alpha = 1.0;
                    self.shape_hit(shape);
                }
                None => {
                    let triangle = mode == Mode::Resting && notch::shape_for(self.look()) == notch::RestingShape::Triangle;
                    let geometry = if triangle {
                        self.gfx.pointed_notch_geometry(shape, notch::MINIMAL_BASE_OVERHANG, edge)
                    } else {
                        self.gfx.notch_geometry(shape, radius, (depth / 4.0).min(9.0), edge)
                    };
                    if let Some(geometry) = geometry {
                        self.gfx.fill_geometry(&geometry, col::NOTCH);
                        if from_rest {
                            let was = self.resting_goal;
                            self.gfx.push_layer(Some(&geometry), leaving);
                            self.paint_resting(was, t);
                            self.gfx.pop_layer();
                        }
                        self.gfx.push_layer(Some(&geometry), content_alpha);
                        match mode {
                            Mode::Open => self.paint_open(shape, goal, t),
                            Mode::Reminder => self.paint_toast(goal, t),
                            Mode::Resting => self.paint_resting(goal, t),
                        }
                        self.gfx.pop_layer();
                        self.shape_hit(shape);
                    }
                }
            }
        }
        if left <= 0.0 {
            self.paint_tooltip(t);
        }
        self.gfx.end_and_present(self.hwnd, self.origin.0, self.origin.1);
        self.render_overlay(t);
    }

    fn paint_reminder_shape(&mut self, style: NotificationStyle, shape: Rect, goal: Rect, content_alpha: f32, t: f64) {
        let surface = reminder_surface(shape, style);
        let surface_goal = reminder_surface(goal, style);
        match style {
            NotificationStyle::Indicator => {
                // The triangle stays joined to the edge; its ring becomes a bell.
                let Some(geometry) = self.gfx.pointed_notch_geometry(surface, notch::MINIMAL_BASE_OVERHANG, crate::store::Edge::Top) else {
                    return;
                };
                self.gfx.fill_geometry(&geometry, col::NOTCH);
                self.gfx.push_layer(Some(&geometry), content_alpha);
                self.paint_toast(surface_goal, t);
                self.gfx.pop_layer();
                // The button hangs below the point, outside its clip.
                self.paint_prompt(style, surface_goal, t, content_alpha);
            }
            NotificationStyle::TimeCapsule => {
                let round = surface.h / 2.0;
                self.gfx.fill_rr(surface, round, col::NOTCH);
                self.gfx.stroke_rr(surface.inset(0.5), (round - 0.5).max(0.0), col::TEXT.with_a(0.10), 1.0);
                self.paint_toast(surface_goal, t);
                self.paint_prompt(style, surface_goal, t, content_alpha);
            }
            _ => {
                self.gfx.fill_rr(surface, 18.0, col::SURFACE_RAISED.with_a(0.96));
                self.gfx.stroke_rr(surface.inset(0.5), 17.5, col::TEXT.with_a(0.12), 1.0);
                self.gfx.line(surface.x + 18.0, surface.y + 1.0, surface.r() - 18.0, surface.y + 1.0, col::TEXT.with_a(0.08), 1.0);
                self.paint_toast(surface_goal, t);
                self.paint_prompt(style, surface_goal, t, content_alpha);
            }
        }
        self.shape_hit(surface);
    }

    /// The "going to pray" button, drawn to suit each style: a small chip
    /// hanging from the triangle, a lime pill inside the Time capsule, and
    /// a full-width button under the cards (off-white on the Prayer card,
    /// a quiet lime outline with Ambient's glow, solid lime with Immersive's
    /// ripples). Once pressed it shows a check while the reminder leaves.
    fn paint_prompt(&mut self, style: NotificationStyle, goal: Rect, t: f64, content_alpha: f32) {
        let Some(showing) = self.showing.as_ref().filter(|s| s.prompts()) else {
            return;
        };
        let Some(p) = showing.toast.presentation.clone() else { return };
        let (elapsed, remaining, acked) = ((t - showing.started()).max(0.0), (showing.until - t).max(0.0), showing.acked);
        let exit = notification::presentation_alpha(remaining, p.animate);
        // In after the prayer has been named.
        let delay = match style {
            NotificationStyle::Indicator => 0.65,
            NotificationStyle::TimeCapsule => 0.35,
            _ => 0.25,
        };
        let appear = if p.animate { ease_out(((elapsed - delay) / 0.32) as f32) } else { 1.0 };
        let alpha = appear * exit * content_alpha;
        if alpha <= 0.001 {
            return;
        }
        let pressed = self.pointer.press.is_some_and(|(h, _)| h.module == OWNER_TOAST && h.id == ID_ACK);
        let mouse = self.pointer.at;
        let mut ui = self.ui(OWNER_TOAST, mouse, t);
        ui.alpha = alpha;
        let rise = 6.0 * (1.0 - appear);
        match style {
            NotificationStyle::Indicator => {
                let w = ui.measure(ACK_SHORT, 12.5, Weight::Medium) + 46.0;
                let r = Rect::new(goal.cx() - w / 2.0, goal.b() + 8.0 - rise, w, 30.0);
                let hover = ui.hovered(r);
                let fill = if pressed {
                    col::SURFACE_ACTIVE
                } else if hover {
                    col::NOTCH.lerp(col::SURFACE_ACTIVE, 0.6)
                } else {
                    col::NOTCH
                };
                ui.fill_rr(r, 15.0, fill);
                ui.stroke_rr(r.inset(0.5), 14.5, col::TEXT.with_a(0.12), 1.0);
                prompt_label(&mut ui, r, ACK_SHORT, 12.5, col::TEXT, col::ACCENT, acked);
                ui.hit_tip(r, ID_ACK, ACK_TIP);
            }
            NotificationStyle::TimeCapsule => {
                let w = ui.measure(ACK_SHORT, 12.5, Weight::Semi) + 46.0;
                let r = Rect::new(goal.r() - 7.0 - w + rise, goal.cy() - 15.0, w, 30.0);
                let fill = if pressed {
                    col::ACCENT.lerp(col::NOTCH, 0.18)
                } else if ui.hovered(r) {
                    col::ACCENT.lerp(col::TEXT, 0.18)
                } else {
                    col::ACCENT
                };
                ui.fill_rr(r, 15.0, fill);
                prompt_label(&mut ui, r, ACK_SHORT, 12.5, col::NOTCH, col::NOTCH, acked);
                ui.hit_tip(r, ID_ACK, ACK_TIP);
            }
            _ => {
                let r = Rect::new(goal.x + 14.0, goal.b() - 14.0 - 32.0 + rise, goal.w - 28.0, 32.0);
                let hover = ui.hovered(r);
                let (fill, ink, edge) = match style {
                    NotificationStyle::AmbientWash => {
                        (col::ACCENT.with_a(if hover { 0.22 } else { 0.12 }), col::ACCENT, Some(col::ACCENT.with_a(0.42)))
                    }
                    NotificationStyle::ImmersiveRings => {
                        (if hover { col::ACCENT.lerp(col::TEXT, 0.18) } else { col::ACCENT }, col::NOTCH, None)
                    }
                    _ => (if hover { col::TEXT } else { col::TEXT.lerp(col::DIM, 0.12) }, col::NOTCH, None),
                };
                let fill = if pressed { fill.lerp(col::NOTCH, 0.18) } else { fill };
                ui.fill_rr(r, 10.0, fill);
                if let Some(edge) = edge {
                    ui.stroke_rr(r.inset(0.5), 9.5, edge, 1.0);
                }
                let check = if style == NotificationStyle::AmbientWash { col::ACCENT } else { col::NOTCH };
                prompt_label(&mut ui, r, ACK_LONG, 13.0, ink, check, acked);
                ui.hit_tip(r, ID_ACK, ACK_TIP);
            }
        }
        ui.alpha = 1.0;
    }

    /// The screen-wide glow and ripples, in their own click-through window.
    fn render_overlay(&mut self, t: f64) {
        let state = self.showing.as_ref().and_then(|s| {
            let p = s.toast.presentation.clone()?;
            Some((p, (t - s.started()).max(0.0), (s.until - t).max(0.0), super::frame::effect_repeats(s, t)))
        });
        let (hwnd, interactive) = (self.hwnd, self.interactive);
        let Some(overlay) = self.overlay.as_mut() else { return };
        match state {
            Some((p, elapsed, remaining, repeat)) => {
                // The effect window comes up on top: keep the card above it.
                if overlay.render(&p, elapsed, remaining, hwnd, interactive, repeat) {
                    self.raise();
                }
            }
            None => overlay.cancel(),
        }
    }

    // ------------------------------------------------------- resting

    fn paint_resting(&mut self, goal: Rect, t: f64) {
        if self.mode() == Mode::Resting {
            self.resting_goal = goal;
        }
        match self.look() {
            NotchStyle::Hidden => {}
            NotchStyle::Pill => self.paint_pill(goal, t),
            NotchStyle::Minimal => {
                let progress = self.live_module().and_then(|i| self.modules[i].live_progress());
                let (cx, cy) = notch::minimal_ring_center(goal, self.edge());
                countdown_ring(&mut self.gfx, cx, cy, notch::MINIMAL_RING_RADIUS, progress, 1.6);
            }
            NotchStyle::Full => self.paint_full(goal, t),
        }
    }

    /// The Pill: countdown ring on the left, the time in bold, and on the
    /// right the module picked in Settings > Notch & layout, fading in
    /// while it has something to show.
    fn paint_pill(&mut self, goal: Rect, t: f64) {
        let progress = self.prayer_index().and_then(|i| self.modules[i].live_progress());
        let glance = self.pill_glance();
        let want = if glance.is_some() { 1.0 } else { 0.0 };
        if glance.is_some() {
            self.glance_last = glance;
        }
        let dt = (t - self.glance_fade.1).clamp(0.0, 0.1) as f32;
        let mut shown = self.glance_fade.0 + (want - self.glance_fade.0) * (1.0 - (-dt * 9.0).exp());
        if (shown - want).abs() < 0.01 {
            shown = want;
        }
        self.glance_fade = (shown, t);
        let g = &mut self.gfx;
        let (cx, cy) = (goal.x + goal.h / 2.0 + 2.0, goal.cy());
        countdown_ring(g, cx, cy, 7.5, progress, 2.0);
        g.circle(cx, cy, 2.2, col::ACCENT.with_a(0.9));
        g.text(&Now::get().hhmm(), goal, 14.5, col::TEXT, Weight::Semi, Align::Center);
        if shown <= 0.001 {
            return;
        }
        let Some(last) = self.glance_last.as_ref() else { return };
        // The right side mirrors the prayer ring's place on the left.
        let rx = goal.r() - goal.h / 2.0 - 2.0;
        let base = g.alpha;
        g.alpha = base * shown;
        match last {
            Glance::Bars => pill_bars(g, rx, cy, shown, t),
            Glance::Ring(share) => pill_water(g, rx, cy, *share),
            Glance::Trace { levels, ink } => pill_trace(g, rx, cy, levels, *ink),
        }
        g.alpha = base;
    }

    /// The full notch: a live panel's two wings, or the clock.
    fn paint_full(&mut self, goal: Rect, t: f64) {
        let mouse = self.pointer.at;
        if let Some(i) = self.live_module() {
            let wing = 92.0;
            let left = Rect::new(goal.x + 12.0, goal.y + 2.0, wing, goal.h - 4.0);
            let right = Rect::new(goal.r() - 12.0 - wing, goal.y + 2.0, wing, goal.h - 4.0);
            let mut ui = Ui { g: &mut self.gfx, hits: &mut self.hits, module: i, mouse, t };
            self.modules[i].draw_live(&mut ui, left, right);
            // The wings only show; a click anywhere opens the panel.
            self.hits.retain(|h| h.module != i);
            return;
        }
        self.gfx.text(&Now::get().hhmm(), goal.inset_xy(14.0, 2.0), 14.0, col::TEXT, Weight::Semi, Align::Center);
    }

    // ---------------------------------------------------------- panel

    /// The open panel: the tab bar follows the moving shape; the content is
    /// laid out in the final rect so it never reflows while it grows.
    fn paint_open(&mut self, shape: Rect, goal: Rect, t: f64) {
        let content = self.inner(goal, 6.0, PAD, PAD);
        let content = Rect::new(content.x, content.y + TAB_H + 8.0, content.w, content.h - TAB_H - 8.0);
        let bar = self.inner(shape, 6.0, PAD, PAD).cut_top(TAB_H, 8.0);
        self.tab_bar = bar;
        self.paint_tab_bar(bar, t);
        self.paint_content(content, t);
    }

    fn paint_tab_bar(&mut self, mut bar: Rect, t: f64) {
        let now = Now::get();
        let tabs = self.tabs();
        let slot = TAB_H + TAB_GAP;
        let selected = tabs.iter().position(|&i| i == self.tab).unwrap_or(0) as f32 * slot;
        // The highlight glides to the picked tab.
        let (mut glide, last) = self.tab_glide;
        let gap = t - last;
        glide = if gap > 0.15 { selected } else { glide + (selected - glide) * (1.0 - (-(gap as f32) * 16.0).exp()) };
        if (glide - selected).abs() < 0.3 {
            glide = selected;
        }
        self.tab_glide = (glide, t);
        // The Islamic date replaces the Gregorian one when it is turned on.
        let date = self.modules.iter_mut().find_map(|m| m.as_prayer().and_then(|p| p.header_date(now.unix as i64))).unwrap_or_else(|| now.short_date());
        let title = self.modules[self.tab].title();
        let icons: Vec<(usize, &'static str, &'static str)> = tabs.iter().map(|&i| (i, self.modules[i].icon(), self.modules[i].title())).collect();
        let tab = self.tab;
        // Media takes its cover's colour; the other tabs keep the lime.
        let accent = self.modules[tab].tab_tint().unwrap_or(col::ACCENT);
        let mouse = self.pointer.at;

        let mut ui = self.ui(OWNER_APP, mouse, t);
        // The highlight is the one cue: a quiet surface step that glides to
        // the picked tab (no burst of colour on top of it).
        ui.fill_rr(Rect::new(bar.x + glide, bar.y, TAB_H, TAB_H), TAB_H / 2.0, accent.with_a(0.14));
        for (i, icon, name) in icons {
            let cell = bar.cut_left(TAB_H, TAB_GAP);
            let ink = if i == tab { accent } else { col::DIM };
            ui.icon_btn(cell, icon, i as u32, 14.0, ink, None, name);
        }
        // Settings, set a little apart from the tabs.
        bar.cut_left(4.0, 0.0);
        let gear = bar.cut_left(TAB_H, TAB_GAP);
        ui.icon_btn(gear, "", ID_GEAR, 14.0, col::DIM, None, "Settings");
        ui.gear(gear.cx(), gear.cy(), 6.5, col::DIM, 1.3);
        // Clock on the right, then the date and the panel's name, dropping
        // the date first and then the name when the bar is short.
        let time = now.hhmm();
        let tw = ui.measure(&time, 14.0, Weight::Semi);
        let clock = bar.cut_right(tw + 2.0, 8.0);
        ui.text(&time, clock, 14.0, col::TEXT, Weight::Semi, Align::Right);
        let title_w = ui.measure_heading(title, 14.0) + 10.0;
        let date_w = ui.measure(&date, 12.0, Weight::Regular) + 8.0;
        if bar.w >= title_w + date_w {
            let d = bar.cut_right(date_w, 0.0);
            ui.text(&date, d, 12.0, col::DIM, Weight::Regular, Align::Right);
        }
        if bar.w >= title_w {
            ui.heading(title, Rect::new(bar.x + 6.0, bar.y, bar.w - 6.0, bar.h), 14.0, col::TEXT, Align::Left);
        }
    }

    /// Where panel `i` draws inside `r`: its own size, centred.
    fn panel_rect(&self, i: usize, r: Rect) -> Rect {
        let (w, h) = self.modules[i].size();
        let (w, h) = (w.min(r.w), h.min(r.h));
        Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h)
    }

    /// The panel content; on a tab switch the old one slides out as the new
    /// one slides in from the side that was picked.
    fn paint_content(&mut self, r: Rect, t: f64) {
        let p = ((t - self.switch.at) / SWITCH_SECS).clamp(0.0, 1.0) as f32;
        let eased = ease_out(p);
        let travel = 40.0 * self.switch.direction;
        let previous = self.switch.previous;
        let sliding = p < 1.0 && previous != self.tab && previous < self.modules.len();
        let base = self.gfx.alpha;
        let mouse = self.pointer.at;
        self.gfx.push_clip(r.inset(-2.0));
        if sliding {
            let out = (1.0 - p / 0.55).clamp(0.0, 1.0);
            if out > 0.0 {
                let hits_before = self.hits.len();
                self.gfx.alpha = base * out;
                let rect = shifted(self.panel_rect(previous, r), -travel * eased);
                let mut ui = Ui { g: &mut self.gfx, hits: &mut self.hits, module: previous, mouse: (-1e4, -1e4), t };
                self.modules[previous].draw(&mut ui, rect);
                // The outgoing panel is only a picture.
                self.hits.truncate(hits_before);
            }
        }
        let fade_in = ((p - 0.15) / 0.85).clamp(0.0, 1.0);
        self.gfx.alpha = base * fade_in * fade_in * (3.0 - 2.0 * fade_in);
        let i = self.tab;
        let rect = shifted(self.panel_rect(i, r), if sliding { travel * (1.0 - eased) } else { 0.0 });
        let mut ui = Ui { g: &mut self.gfx, hits: &mut self.hits, module: i, mouse, t };
        self.modules[i].draw(&mut ui, rect);
        self.gfx.pop_clip();
        self.gfx.alpha = base;
    }

    // -------------------------------------------------------- toasts

    fn paint_toast(&mut self, goal: Rect, t: f64) {
        let Some(showing) = self.showing.clone() else { return };
        let toast = &showing.toast;
        if let Some(p) = &toast.presentation {
            let elapsed = (t - showing.started()).max(0.0);
            self.paint_reminder(goal, t, elapsed, (showing.until - t).max(0.0), p);
            return;
        }
        let picture = self.toast_bitmap(toast);
        let mut r = self.inner(goal, 8.0, 10.0, 18.0);
        let mouse = self.pointer.at;
        let mut ui = self.ui(OWNER_TOAST, mouse, t);
        let mut top = r.cut_top(44.0, 6.0);
        if toast.click.is_some() {
            ui.hit(top, ID_TOAST_BODY);
        }
        let icon = top.cut_left(36.0, 12.0);
        match &picture {
            Some(bitmap) => ui.g.image_rr(bitmap, icon.centered(34.0, 34.0), 9.0),
            None => {
                ui.circle(icon.cx(), icon.cy(), 18.0, toast.color.with_a(0.18));
                ui.icon(toast.icon, icon, 16.0, toast.color);
            }
        }
        if !toast.right.is_empty() {
            let w = ui.measure(&toast.right, 16.0, Weight::Semi) + 4.0;
            let right = top.cut_right(w, 8.0);
            ui.text(&toast.right, right, 16.0, toast.color, Weight::Semi, Align::Right);
        }
        if let Some(progress) = toast.progress {
            let bar = top.cut_bottom(8.0, 0.0);
            ui.progress(bar.inset_xy(0.0, 2.0), progress, toast.color, None);
        }
        let title = top.cut_top(top.h * 0.55, 0.0);
        ui.text(&toast.title, title, 14.0, col::TEXT, Weight::Semi, Align::Left);
        ui.text(&toast.sub, top, 12.0, col::DIM, Weight::Regular, Align::Left);
        if !toast.actions.is_empty() {
            let row = r.cut_top(28.0, 0.0);
            for (k, (cell, (label, _))) in row.columns(toast.actions.len(), 8.0).into_iter().zip(&toast.actions).enumerate() {
                if k == toast.primary {
                    ui.button_accent(cell, label, k as u32, toast.color);
                } else {
                    ui.button(cell, label, k as u32);
                }
            }
        }
    }

    /// The toast's picture as a bitmap, made once per picture and target.
    fn toast_bitmap(&mut self, toast: &Toast) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap> {
        let picture = toast.image.as_ref()?;
        let key = std::sync::Arc::as_ptr(picture) as usize;
        if let Some((k, generation, bitmap)) = &self.toast_picture {
            if *k == key && *generation == self.gfx.gen {
                return Some(bitmap.clone());
            }
        }
        let bitmap = self.gfx.make_bitmap(picture.0, picture.1, &picture.2)?;
        self.toast_picture = Some((key, self.gfx.gen, bitmap.clone()));
        Some(bitmap)
    }

    /// A prayer reminder in its chosen style.
    fn paint_reminder(&mut self, goal: Rect, t: f64, elapsed: f64, remaining: f64, p: &Presentation) {
        let motion = notification::motion_frame(p.style, elapsed, p.animate);
        let exit = notification::presentation_alpha(remaining, p.animate);
        let looping = self.showing.as_ref().is_some_and(|s| super::frame::effect_repeats(s, t));
        let mouse = self.pointer.at;
        let mut ui = self.ui(OWNER_TOAST, mouse, t);
        match p.style {
            NotificationStyle::Indicator => paint_bell(&mut ui, goal, elapsed, exit, p.animate, looping),
            NotificationStyle::TimeCapsule => paint_capsule(&mut ui, goal, elapsed, exit, p),
            _ => {
                ui.alpha = motion.text * exit;
                paint_prayer_card(&mut ui, goal, p);
            }
        }
        ui.alpha = 1.0;
        // A reminder waiting for its button only answers to the button.
        let tip = if p.preview {
            "Close preview"
        } else if p.holds() {
            ""
        } else {
            "Close prayer reminder"
        };
        ui.hit_tip(goal, ID_TOAST_BODY, tip);
    }

    // -------------------------------------------------------- tooltip

    fn tip_text(&self, hit: &Hit) -> &'static str {
        if !hit.tip.is_empty() {
            return hit.tip;
        }
        match hit.module {
            m if m < self.modules.len() => self.modules[m].tip(hit.id),
            _ => "",
        }
    }

    /// The tooltip of the control under the pointer, once it has rested
    /// there a moment; drawn on the open side of the control, inside the canvas.
    fn paint_tooltip(&mut self, t: f64) {
        let hit = if self.pointer.press.is_none() && !self.dragging { self.hit_at(self.pointer.at.0, self.pointer.at.1) } else { None };
        let Some(hit) = hit else {
            self.pointer.tip = None;
            return;
        };
        let text = self.tip_text(&hit);
        if text.is_empty() {
            self.pointer.tip = None;
            return;
        }
        if !matches!(self.pointer.tip, Some((owner, id, _, _)) if owner == hit.module && id == hit.id) {
            self.pointer.tip = Some((hit.module, hit.id, t, false));
        }
        let Some((_, _, since, clicked)) = self.pointer.tip else { return };
        if clicked || t - since < TIP_DELAY {
            return;
        }
        let size = 11.5;
        let (w, h, gap) = (self.gfx.measure(text, size, Weight::Regular) + 16.0, 22.0, 6.0);
        let r = hit.rect;
        let below = self.edge() == crate::store::Edge::Top;
        let mut y = if below { r.b() + gap } else { r.y - gap - h };
        if y + h > CANVAS.1 || y < 0.0 {
            y = if below { r.y - gap - h } else { r.b() + gap };
        }
        let x = (r.cx() - w / 2.0).clamp(2.0, (CANVAS.0 - w - 2.0).max(2.0));
        let y = y.clamp(2.0, (CANVAS.1 - h - 2.0).max(2.0));
        let tip = Rect::new(x, y, w, h);
        self.gfx.alpha = ((t - since - TIP_DELAY) / 0.12).clamp(0.0, 1.0) as f32;
        self.gfx.fill_rr(tip, 7.0, hex(0x2A2A2E));
        self.gfx.stroke_rr(tip, 7.0, col::TEXT.with_a(0.14), 1.0);
        self.gfx.text(text, tip, size, col::TEXT, Weight::Regular, Align::Center);
        self.gfx.alpha = 1.0;
    }
}

/// Indicator: the triangle's countdown ring closes and shrinks away while
/// a bell grows in its place and swings a few times.
fn paint_bell(ui: &mut Ui, goal: Rect, elapsed: f64, exit: f32, animate: bool, looping: bool) {
    let frame = notification::bell_frame(elapsed, animate, looping);
    let (cx, cy) = notch::minimal_ring_center(goal, crate::store::Edge::Top);
    ui.alpha = exit;
    if frame.ring > 0.001 {
        let r = notch::MINIMAL_RING_RADIUS * (0.55 + 0.45 * frame.ring);
        ui.stroke_circle(cx, cy, r, col::SURFACE_ACTIVE.with_a(frame.ring), 1.5);
        ui.arc(cx, cy, r, 0.0, notch::progress_sweep(1.0 - 0.4 * frame.ring), col::ACCENT.with_a(frame.ring), 1.6);
    }
    if frame.bell > 0.001 {
        // It swings from its top, like a real bell.
        ui.g.set_rotation(cx, cy - 5.0, frame.swing, frame.bell.max(0.0));
        ui.icon(glyph::BELL, Rect::new(cx - 8.0, cy - 8.0, 16.0, 16.0), 11.0, col::ACCENT.with_a(frame.bell.clamp(0.0, 1.0)));
        ui.g.reset_rotation();
    }
}

/// Time capsule: the pill's ring grows into a lit bell badge, the prayer's
/// name and "Time to pray" slide in beside it, the time on the right.
fn paint_capsule(ui: &mut Ui, goal: Rect, elapsed: f64, exit: f32, p: &Presentation) {
    let grow = if p.animate { ease_out((elapsed / 0.5) as f32) } else { 1.0 };
    let text_in = if p.animate { ease_out(((elapsed - 0.18) / 0.45) as f32) } else { 1.0 };
    let badge = 7.5 + (13.0 - 7.5) * grow;
    let (bx, by) = (goal.x + goal.h / 2.0 + 2.0 * (1.0 - grow), goal.cy());
    ui.alpha = exit;
    ui.circle(bx, by, badge, col::ACCENT.with_a(0.16 * grow));
    ui.stroke_circle(bx, by, badge, col::ACCENT.with_a(0.35 + 0.65 * (1.0 - grow)), 1.6);
    ui.alpha = exit * grow;
    ui.icon(glyph::BELL, Rect::new(bx - 10.0, by - 10.0, 20.0, 20.0), 12.5, col::ACCENT);
    ui.alpha = exit * text_in;
    let left = goal.x + goal.h + 4.0 + 10.0 * (1.0 - text_in);
    if p.prompts() {
        // The button takes the right; the time joins the second line.
        let w = ui.measure(ACK_SHORT, 12.5, Weight::Semi) + 28.0 + 14.0;
        let name = Rect::new(left, goal.y + 5.0, goal.r() - left - w, 19.0);
        ui.text(p.prayer.name(), name, 15.0, col::ACCENT, Weight::Semi, Align::Left);
        let line = format!("{} \u{00B7} {}", p.supporting_copy(), p.scheduled_time);
        ui.text(&line, Rect::new(left, goal.y + 23.0, name.w, 15.0), 11.0, col::TEXT.with_a(0.72), Weight::Regular, Align::Left);
        return;
    }
    let time_w = 56.0;
    let name = Rect::new(left, goal.y + 5.0, goal.r() - left - time_w - 10.0, 19.0);
    ui.text(p.prayer.name(), name, 15.0, col::ACCENT, Weight::Semi, Align::Left);
    ui.text(&p.supporting_copy(), Rect::new(left, goal.y + 23.0, name.w, 15.0), 11.0, col::TEXT.with_a(0.72), Weight::Regular, Align::Left);
    ui.text(&p.scheduled_time, Rect::new(goal.r() - time_w - 14.0, goal.y, time_w, goal.h), 15.0, col::TEXT, Weight::Semi, Align::Right);
}

/// A prompt button's label, or a check once it has been pressed.
fn prompt_label(ui: &mut Ui, r: Rect, label: &str, size: f32, ink: Color, check: Color, acked: bool) {
    if acked {
        ui.icon(glyph::CHECK, r, size + 1.0, check);
        return;
    }
    let w = ui.measure(label, size, Weight::Semi);
    let group = 16.0 + 6.0 + w;
    let icon = Rect::new(r.cx() - group / 2.0, r.y, 16.0, r.h);
    ui.icon(glyph::CHECK, icon, size - 1.5, check);
    ui.text(label, Rect::new(icon.r() + 6.0, r.y, w + 2.0, r.h), size, ink, Weight::Semi, Align::Left);
}

/// The prayer card: the prayer's name with a moon badge, what it is and
/// the time.
fn paint_prayer_card(ui: &mut Ui, goal: Rect, p: &Presentation) {
    let prayer = p.prayer.name();
    let (name_size, badge) = (22.0, 16.0);
    let name_w = ui.measure(prayer, name_size, Weight::Regular);
    let group = name_w + 8.0 + badge;
    let top = Rect::new(goal.cx() - group / 2.0, goal.y + 6.0, group, 32.0);
    ui.text(prayer, Rect::new(top.x, top.y, name_w, top.h), name_size, col::ACCENT, Weight::Regular, Align::Left);
    let icon = Rect::new(top.x + name_w + 8.0, top.y, badge, top.h);
    ui.stroke_circle(icon.cx(), icon.cy(), 7.0, col::ACCENT.with_a(0.84), 1.0);
    ui.icon(crate::modules::prayer::MOON, icon, 7.5, col::ACCENT);
    let line = Rect::new(goal.x + 16.0, goal.y + 43.0, goal.w - 32.0, 20.0);
    ui.text(&p.supporting_copy(), Rect::new(line.x, line.y, line.w * 0.70, line.h), 11.0, col::TEXT.with_a(0.82), Weight::Regular, Align::Left);
    ui.text(&p.scheduled_time, Rect::new(line.x + line.w * 0.68, line.y, line.w * 0.32, line.h), 12.5, col::TEXT, Weight::Regular, Align::Right);
}
