//! Drawing each onboarding step, its controls and the window chrome, after
//! the design mockup (`tools/onboarding_art`): dark green glass, lime for
//! what is chosen, and painted scenery beside the words.
//!
//! Every step is laid out for the window's one size, in the mockup's own
//! coordinates. `dx` slides a whole step sideways while it changes; only
//! the arriving step takes clicks.

use super::art::{self, Layer};
use super::{Cmd, Locating, State, Step, DOTS, SIZE, STYLES};
use crate::design::brand;
use crate::gfx::*;
use crate::notification::NotificationStyle;

const LIME: Color = hex(brand::LIME);
const BLACK: Color = hex(brand::BLACK);
const WHITE: Color = hex(0xFFFFFF);
/// Headings and labels, and the quieter lines under them.
const INK: Color = hex(0xF4F7F1);
const SUB: Color = hex(0xF2F5EF).with_a(0.62);
const NOTE: Color = hex(0xF2F5EF).with_a(0.56);
const ICON: Color = hex(0xF2F5EF).with_a(0.78);
/// Text on lime.
const ON_LIME: Color = hex(0x0E1A05);

/// The window's background: a deep green, lit from the upper left.
pub fn background(g: &mut Gfx) {
    let r = Rect::new(0.0, 0.0, SIZE.0, SIZE.1);
    g.fill_rect(r, hex(0x090C0A));
    g.fill_rect_radial(
        r,
        (SIZE.0 * 0.22, 0.0),
        SIZE.0 * 1.3,
        SIZE.1,
        &[(0.0, hex(0x151C16)), (0.48, hex(0x0D120E)), (1.0, hex(0x090C0A))],
    );
}

/// The hairline that edges the window, drawn last.
pub fn edge(g: &mut Gfx) {
    g.stroke_rr(Rect::new(0.0, 0.0, SIZE.0, SIZE.1).inset(0.5), 0.0, WHITE.with_a(0.07), 1.0);
}

// ------------------------------------------------------------------ icons

type Icon = &'static [(&'static str, bool)];

const MOON: Icon = &[("M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z", false)];
const BELL: Icon = &[
    ("M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9", false),
    ("M10.3 21a1.94 1.94 0 0 0 3.4 0", false),
];
const GRID: Icon = &[
    (
        "M5.1 3.5h3.8a1.6 1.6 0 0 1 1.6 1.6v3.8a1.6 1.6 0 0 1-1.6 1.6H5.1a1.6 1.6 0 0 1-1.6-1.6V5.1a1.6 1.6 0 0 1 1.6-1.6Z",
        false,
    ),
    (
        "M15.1 3.5h3.8a1.6 1.6 0 0 1 1.6 1.6v3.8a1.6 1.6 0 0 1-1.6 1.6h-3.8a1.6 1.6 0 0 1-1.6-1.6V5.1a1.6 1.6 0 0 1 1.6-1.6Z",
        false,
    ),
    (
        "M15.1 13.5h3.8a1.6 1.6 0 0 1 1.6 1.6v3.8a1.6 1.6 0 0 1-1.6 1.6h-3.8a1.6 1.6 0 0 1-1.6-1.6v-3.8a1.6 1.6 0 0 1 1.6-1.6Z",
        false,
    ),
    (
        "M5.1 13.5h3.8a1.6 1.6 0 0 1 1.6 1.6v3.8a1.6 1.6 0 0 1-1.6 1.6H5.1a1.6 1.6 0 0 1-1.6-1.6v-3.8a1.6 1.6 0 0 1 1.6-1.6Z",
        false,
    ),
];
const LOCATE: Icon = &[
    ("M5 12a7 7 0 1 0 14 0a7 7 0 1 0-14 0Z", false),
    ("M9.4 12a2.6 2.6 0 1 0 5.2 0a2.6 2.6 0 1 0-5.2 0Z", true),
    ("M2 12h3M19 12h3M12 2v3M12 19v3", false),
];
const SEARCH: Icon = &[("M4 11a7 7 0 1 0 14 0a7 7 0 1 0-14 0Z", false), ("M20.5 20.5 16 16", false)];
const CHEVRON: Icon = &[("M9 18l6-6-6-6", false)];
const ARROW: Icon = &[("M5 12h14M13 6l6 6-6 6", false)];
const INDICATOR: Icon = &[
    ("M3 5h5.5M15.5 5H21", false),
    ("M8.5 5h7l-2.7 4.4a.95.95 0 0 1-1.6 0Z", false),
    ("M12 14v6", false),
];
const TIME: Icon = &[
    ("M7 7.5h10a4.5 4.5 0 0 1 0 9H7a4.5 4.5 0 0 1 0-9Z", false),
    ("M5 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0Z", false),
    ("M11.5 12h6", false),
];
const PRAYER: Icon = &[
    (
        "M6.5 4.5h11a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3h-11a3 3 0 0 1-3-3v-9a3 3 0 0 1 3-3Z",
        false,
    ),
    ("M7.5 9.5h6M7.5 13.5h9", false),
];
const AMBIENT: Icon = &[
    ("M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Z", false),
    ("M8 7.5h1.5M11.25 7.5h1.5M14.5 7.5H16M17.5 9v1.5M17.5 12.25v1.5M17.5 15v.5M16 16.5h-1.5M12.75 16.5h-1.5M9.5 16.5H8M6.5 15v-1.5M6.5 11.75v-1.5M6.5 8.5V9", false),
];
const IMMERSIVE: Icon = &[
    ("M9.6 12a2.4 2.4 0 1 0 4.8 0a2.4 2.4 0 1 0-4.8 0Z", false),
    ("M6 12a6 6 0 1 0 12 0a6 6 0 1 0-12 0Z", false),
    ("M2.5 12a9.5 9.5 0 1 0 19 0a9.5 9.5 0 1 0-19 0Z", false),
];
const ADHAN: Icon = &[
    ("M11 4.7a.7.7 0 0 0-1.2-.5L6.4 7.6a1.4 1.4 0 0 1-1 .4H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.4a1.4 1.4 0 0 1 1 .4l3.4 3.4a.7.7 0 0 0 1.2-.5Z", false),
    ("M15.5 9a4.5 4.5 0 0 1 0 6", false),
    ("M18.6 6a8.5 8.5 0 0 1 0 12", false),
];
const MEDIA: Icon = &[
    ("M9 18V5l11-2v13", false),
    ("M3 18a3 3 0 1 0 6 0a3 3 0 1 0-6 0Z", false),
    ("M14 16a3 3 0 1 0 6 0a3 3 0 1 0-6 0Z", false),
];
const WATER: Icon = &[(
    "M12 21.5a7 7 0 0 0 7-7c0-2-1-3.9-3-5.5s-3.5-4-4-6.5c-.5 2.5-2 4.9-4 6.5S5 12.5 5 14.5a7 7 0 0 0 7 7Z",
    false,
)];
const MONITOR: Icon = &[
    (
        "M4.5 3.5h15a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2Z",
        false,
    ),
    ("M8 21h8M12 16.5V21", false),
    ("M6 11h2.5l1.5-3 2.5 5 1.5-2H18", false),
];

fn style_icon(style: NotificationStyle) -> Icon {
    match style {
        NotificationStyle::Indicator => INDICATOR,
        NotificationStyle::TimeCapsule => TIME,
        NotificationStyle::PrayerCard => PRAYER,
        NotificationStyle::AmbientWash => AMBIENT,
        NotificationStyle::ImmersiveRings => IMMERSIVE,
    }
}

fn style_detail(style: NotificationStyle) -> &'static str {
    match style {
        NotificationStyle::Indicator => "A lit point at the top of the screen",
        NotificationStyle::TimeCapsule => "The pill grows to name the prayer",
        NotificationStyle::PrayerCard => "A small card with a countdown",
        NotificationStyle::AmbientWash => "A soft glow around the screen edges",
        NotificationStyle::ImmersiveRings => "Rings fill the screen as prayer begins",
    }
}

/// The name, line and icon a module switch shows.
fn describe(title: &str) -> (&'static str, &'static str, Icon) {
    match title {
        "Adhan" => ("Adhan", "The full adhan at prayer", ADHAN),
        "Media" => ("Media", "Now playing, with controls", MEDIA),
        "Water" => ("Water reminder", "Nudges to drink water", WATER),
        "Performance" => ("System monitor", "Processor and memory", MONITOR),
        _ => ("Module", "", GRID),
    }
}

// ---------------------------------------------------------------- painter

pub struct Painter<'a> {
    pub g: &'a mut Gfx,
    pub art: &'a mut art::Cache,
    pub hits: &'a mut Vec<(Rect, Cmd)>,
    pub mouse: (f32, f32),
    pub pressed: Option<Cmd>,
    /// This layer takes the pointer (the step leaving does not).
    pub live: bool,
}

impl Painter<'_> {
    fn hovered(&self, r: Rect) -> bool {
        self.live && r.contains(self.mouse.0, self.mouse.1)
    }

    fn down(&self, cmd: Cmd) -> bool {
        self.live && self.pressed == Some(cmd)
    }

    fn hit(&mut self, r: Rect, cmd: Cmd) {
        if self.live {
            self.hits.push((r, cmd));
        }
    }

    /// One line of text whose box starts at `y`, like a CSS line box of
    /// `size` * 1.5.
    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, font: Font, s: &str, x: f32, y: f32, w: f32, size: f32, c: Color, weight: Weight, align: Align) {
        self.g.text_in(font, s, Rect::new(x, y, w, size * 1.5), size, c, weight, align);
    }

    /// A step's heading, one line per item, 34 px Outfit.
    fn heading(&mut self, lines: &[&str], x: f32, y: f32) {
        for (i, s) in lines.iter().enumerate() {
            let top = y + i as f32 * 41.5;
            self.g.text_in(
                Font::Heading,
                s,
                Rect::new(x, top, 640.0, 41.5),
                34.0,
                INK,
                Weight::Semi,
                Align::Left,
            );
        }
    }

    /// The lime pill that moves on, with a soft light under it.
    #[allow(clippy::too_many_arguments)]
    fn primary(&mut self, r: Rect, label: &str, arrow: bool, size: f32, enabled: bool, cmd: Cmd) {
        let radius = r.h / 2.0;
        if !enabled {
            self.g.fill_rr(r, radius, WHITE.with_a(0.07));
            self.g.stroke_rr(r.inset(0.5), radius, WHITE.with_a(0.06), 1.0);
        } else {
            let hov = self.hovered(r);
            let pressed = self.down(cmd);
            self.g.halo_rr(r, radius, LIME.with_a(if hov { 0.34 } else { 0.24 }), 22.0);
            let (top, bottom) = (hex(0xD6F955), hex(0xBFEB1E));
            let k = if pressed { 0.12 } else { 0.0 };
            let lift = if hov && !pressed { 0.06 } else { 0.0 };
            self.g.fill_rr_linear(
                r,
                radius,
                (r.x, r.y),
                (r.x, r.b()),
                &[
                    (0.0, top.lerp(WHITE, lift).lerp(BLACK, k)),
                    (1.0, bottom.lerp(WHITE, lift).lerp(BLACK, k)),
                ],
            );
            // Light catching the top edge.
            self.g
                .line(r.x + radius, r.y + 1.0, r.r() - radius, r.y + 1.0, WHITE.with_a(0.35), 1.0);
            self.hit(r, cmd);
        }
        let fg = if enabled { ON_LIME } else { INK.with_a(0.38) };
        let tw = self.g.measure_in(Font::Body, label, size, Weight::Semi);
        let iw = if arrow { size * 1.15 + 8.0 } else { 0.0 };
        let x0 = r.cx() - (tw + iw) / 2.0;
        self.g.text_in(
            Font::Body,
            label,
            Rect::new(x0, r.y, tw + 2.0, r.h),
            size,
            fg,
            Weight::Semi,
            Align::Left,
        );
        if arrow {
            let s = size * 1.15;
            self.g.line_icon(ARROW, Rect::new(x0 + tw + 8.0, r.cy() - s / 2.0, s, s), fg, 2.2);
        }
    }

    /// The quiet outlined pill that goes back.
    fn back(&mut self, r: Rect, cmd: Cmd) {
        let hov = self.hovered(r);
        let fill = if self.down(cmd) {
            WHITE.with_a(0.09)
        } else if hov {
            WHITE.with_a(0.06)
        } else {
            WHITE.with_a(0.035)
        };
        self.g.fill_rr(r, r.h / 2.0, fill);
        self.g.stroke_rr(r.inset(0.5), r.h / 2.0, WHITE.with_a(0.15), 1.0);
        self.g.text_in(Font::Body, "Back", r, 17.0, INK, Weight::Semi, Align::Center);
        self.hit(r, cmd);
    }

    /// A choice card: faint glass at rest, lime glass with a lime rim
    /// and a soft light when chosen.
    fn card(&mut self, r: Rect, on: bool, cmd: Option<Cmd>) {
        let radius = 16.0;
        let hov = cmd.is_some() && self.hovered(r);
        let pressed = cmd.is_some_and(|c| self.down(c));
        if on {
            self.g.halo_rr(r, radius, LIME.with_a(0.16), 26.0);
            self.g.fill_rr_linear(
                r,
                radius,
                (r.x, r.y),
                (r.x, r.b()),
                &[(0.0, LIME.with_a(0.13)), (1.0, hex(0x81CE25).with_a(0.06))],
            );
            self.g.stroke_rr(r.inset(-3.0), radius + 3.0, LIME.with_a(0.05), 4.0);
            self.g.stroke_rr(r.inset(0.75), radius, LIME.with_a(0.72), 1.5);
        } else {
            let lift = if pressed {
                0.03
            } else if hov {
                0.015
            } else {
                0.0
            };
            self.g.fill_rr_linear(
                r,
                radius,
                (r.x, r.y),
                (r.x, r.b()),
                &[(0.0, WHITE.with_a(0.045 + lift)), (1.0, WHITE.with_a(0.025 + lift))],
            );
            self.g
                .stroke_rr(r.inset(0.5), radius, WHITE.with_a(if hov { 0.14 } else { 0.075 }), 1.0);
        }
        // The top edge catches a little light.
        self.g
            .line(r.x + radius, r.y + 1.0, r.r() - radius, r.y + 1.0, WHITE.with_a(0.04), 1.0);
        if let Some(cmd) = cmd {
            self.hit(r, cmd);
        }
    }

    /// An icon in a card: lime with a glow when chosen.
    fn card_icon(&mut self, icon: Icon, r: Rect, on: bool, width: f32) {
        if on {
            self.g.glow(r.cx(), r.cy(), r.w * 0.8, r.h * 0.8, LIME.with_a(0.16));
            self.g.line_icon(icon, r, LIME, width);
        } else {
            self.g.line_icon(icon, r, ICON, width);
        }
    }

    /// A card's name and the line under it.
    fn card_text(&mut self, title: &str, detail: &str, x: f32, y: f32, w: f32, title_size: f32) {
        self.line(Font::Body, title, x, y, w, title_size, INK, Weight::Semi, Align::Left);
        self.line(
            Font::Body,
            detail,
            x,
            y + title_size * 1.5 - 1.0,
            w,
            14.0,
            NOTE,
            Weight::Regular,
            Align::Left,
        );
    }

    /// On/off switch, 58 by 32, its left edge at x. `t` runs from 0
    /// (off) to 1 (on), so the knob slides between them.
    fn switch(&mut self, x: f32, y: f32, t: f32) {
        let r = Rect::new(x, y, 58.0, 32.0);
        let t = t.clamp(0.0, 1.0);
        self.g.fill_rr(r, 16.0, WHITE.with_a(0.10));
        self.g.stroke_rr(r.inset(0.5), 16.0, WHITE.with_a(0.08), 1.0);
        if t > 0.0 {
            let a = self.g.alpha;
            self.g.alpha = a * t;
            self.g.halo_rr(r, 16.0, LIME.with_a(0.22), 12.0);
            self.g.fill_rr_linear(r, 16.0, (r.x, r.y), (r.x, r.b()), &[(0.0, hex(0xCFF742)), (1.0, hex(0xB4E31A))]);
            self.g.alpha = a;
        }
        let kx = r.x + 16.0 + 26.0 * t;
        self.g.circle(kx, r.cy() + 1.5 - 0.5 * t, 13.5, BLACK.with_a(0.3 - 0.05 * t));
        self.g.circle(kx, r.cy(), 13.0, hex(0xE9ECE7).lerp(hex(0x2F3B26), t));
    }
}

// ----------------------------------------------------------------- chrome

/// Window controls and the step indicator: circles for the other steps and
/// a lime diamond for this one. The chrome stays still while steps change
/// under it; the diamond glides from the old step to the new one.
pub fn chrome(p: &mut Painter, s: &State, turn: Option<(Step, f32)>) {
    // Close and minimise; the window does not resize, so the third light
    // is shown but off.
    let lights = [
        (hex(0xFF5F57), Some(Cmd::Close)),
        (hex(0xFEBC2E), Some(Cmd::Minimize)),
        (WHITE.with_a(0.16), None),
    ];
    let group = Rect::new(18.0, 16.0, 82.0, 32.0);
    let show = p.hovered(group);
    for (i, (c, cmd)) in lights.into_iter().enumerate() {
        let (cx, cy) = (33.0 + i as f32 * 25.0, 32.0);
        let c = if cmd.is_some_and(|c| p.down(c)) { c.lerp(BLACK, 0.25) } else { c };
        p.g.circle(cx, cy, 6.5, c);
        if let (true, Some(cmd)) = (show, cmd) {
            let ink = BLACK.with_a(0.55);
            if cmd == Cmd::Close {
                p.g.line(cx - 2.5, cy - 2.5, cx + 2.5, cy + 2.5, ink, 1.2);
                p.g.line(cx - 2.5, cy + 2.5, cx + 2.5, cy - 2.5, ink, 1.2);
            } else {
                p.g.line(cx - 3.0, cy, cx + 3.0, cy, ink, 1.2);
            }
        }
        if let Some(cmd) = cmd {
            p.hit(Rect::new(cx - 11.0, cy - 13.0, 22.0, 26.0), cmd);
        }
    }

    let place = |step: Step| match step {
        Step::Welcome => -1.0,
        Step::Done => DOTS as f32,
        s => s.dot().unwrap_or(0) as f32,
    };
    let at = match turn {
        Some((from, t)) => place(from) + (place(s.step) - place(from)) * t,
        None => place(s.step),
    };
    let visible = match turn {
        Some((from, t)) => {
            let a = if from == Step::Welcome { 0.0 } else { 1.0 };
            let b = if s.step == Step::Welcome { 0.0 } else { 1.0 };
            a + (b - a) * t
        }
        None if s.step == Step::Welcome => 0.0,
        None => 1.0,
    };
    if visible <= 0.0 {
        return;
    }
    p.g.alpha = visible;
    let gap = 72.0;
    let x0 = SIZE.0 / 2.0 - gap * (DOTS as f32 - 1.0) / 2.0;
    let cy = 44.0;
    let last = (DOTS - 1) as f32;
    // The diamond shows while a step is current; on the last screen every
    // step is done and it has gone.
    let diamond = (last + 1.0 - at).clamp(0.0, 1.0);
    let dx_at = x0 + at.clamp(0.0, last) * gap;
    for i in 0..DOTS - 1 {
        let (a, b) = (x0 + i as f32 * gap + 9.0, x0 + (i + 1) as f32 * gap - 9.0);
        p.g.fill_rr(Rect::new(a, cy - 1.5, b - a, 3.0), 1.5, WHITE.with_a(0.10));
        let fill = (at - i as f32).clamp(0.0, 1.0);
        if fill > 0.0 {
            p.g.fill_rr(Rect::new(a, cy - 1.5, (b - a) * fill, 3.0), 1.5, LIME);
        }
    }
    // A short lime trail ahead of the diamond.
    if diamond > 0.0 && at < last {
        let a = dx_at + 9.0;
        p.g.fill_rr_linear(
            Rect::new(a, cy - 1.5, 30.0, 3.0),
            1.5,
            (a, cy),
            (a + 30.0, cy),
            &[(0.0, LIME.with_a(diamond)), (1.0, LIME.with_a(0.0))],
        );
    }
    for i in 0..DOTS {
        let x = x0 + i as f32 * gap;
        let done = (at - i as f32 + 0.5).clamp(0.0, 1.0);
        if done > 0.0 {
            p.g.circle(x, cy, 6.5, LIME.with_a(done));
        }
        if done < 1.0 {
            p.g.alpha = visible * (1.0 - done);
            p.g.circle(x, cy, 5.5, hex(0x2C322D));
            p.g.stroke_circle(x, cy, 5.5, WHITE.with_a(0.10), 1.0);
            p.g.alpha = visible;
        }
    }
    if diamond > 0.0 {
        p.g.alpha = visible * diamond;
        p.g.glow(dx_at, cy, 18.0, 18.0, LIME.with_a(0.55));
        p.g.set_rotation(dx_at, cy, std::f32::consts::FRAC_PI_4, 1.0);
        p.g.fill_rr(Rect::new(dx_at - 7.0, cy - 7.0, 14.0, 14.0), 3.5, LIME);
        p.g.fill_rr(Rect::new(dx_at - 2.5, cy - 2.5, 5.0, 5.0), 1.2, ON_LIME.with_a(0.35));
        p.g.reset_rotation();
    }
    p.g.alpha = 1.0;
}

// ------------------------------------------------------------------ steps

/// Draw one step, shifted `dx` sideways.
pub fn draw(p: &mut Painter, s: &State, step: Step, dx: f32) {
    match step {
        Step::Welcome => welcome(p, dx),
        Step::Intro => intro(p, dx),
        Step::Location => location(p, s, dx),
        Step::Asr => asr(p, s, dx),
        Step::Reminders => reminders(p, s, dx),
        Step::Modules => modules(p, s, dx),
        Step::Done => done(p, dx),
    }
    if !matches!(step, Step::Welcome | Step::Done) {
        footer(p, s, step, dx);
    }
}

fn footer(p: &mut Painter, s: &State, step: Step, dx: f32) {
    if let Some(error) = s.error.as_ref().filter(|_| step == s.step) {
        p.g.text_in(
            Font::Body,
            error,
            Rect::new(200.0 + dx, 492.0, 456.0, 48.0),
            14.0,
            col::RED,
            Weight::Medium,
            Align::Center,
        );
    }
    p.back(Rect::new(48.0 + dx, 492.0, 136.0, 48.0), Cmd::Back);
    let label = if step == Step::Modules { "Finish" } else { "Next" };
    let enabled = step != s.step || s.can_continue();
    p.primary(Rect::new(672.0 + dx, 492.0, 162.0, 48.0), label, true, 17.0, enabled, Cmd::Next);
}

fn welcome(p: &mut Painter, dx: f32) {
    // The waves and the name in Arabic are painted; the wordmark is the
    // app's own.
    p.art.draw(p.g, Layer::Welcome, dx);
    let mark_w = 232.0;
    if let Some((pw, ph, px)) = crate::settings_window::wordmark(mark_w * p.g.scale) {
        if let Some(bmp) = p.g.make_bitmap(pw, ph, px) {
            let h = mark_w * ph as f32 / pw as f32;
            let s = p.g.scale;
            let x = ((SIZE.0 / 2.0 - mark_w / 2.0 + dx) * s).round() / s;
            p.g.image_rr(&bmp, Rect::new(x, 112.0, mark_w, h), 0.0);
        }
    }
    let tag = hex(0xF2F5EF).with_a(0.84);
    for (i, s) in ["A thoughtful companion for", "your prayer, time and daily life."]
        .iter()
        .enumerate()
    {
        p.line(
            Font::Body,
            s,
            dx,
            298.0 + i as f32 * 33.6,
            SIZE.0,
            21.0,
            tag,
            Weight::Regular,
            Align::Center,
        );
    }
    p.primary(
        Rect::new(326.0 + dx, 422.0, 228.0, 64.0),
        "Get started",
        true,
        20.0,
        true,
        Cmd::Next,
    );
}

fn intro(p: &mut Painter, dx: f32) {
    p.art.draw(p.g, Layer::Mosque, dx);
    p.heading(&["Your daily rhythm,", "centred around salah."], 80.0 + dx, 106.0);
    let rows = [
        (MOON, "Accurate prayer times", "Moonsighting Committee times for where you are"),
        (BELL, "Thoughtful reminders", "From a quiet indicator to fully immersive"),
        (GRID, "Useful everyday tools", "Adhan, media, water and a system monitor"),
    ];
    for (i, (icon, title, detail)) in rows.into_iter().enumerate() {
        let y = 212.0 + i as f32 * 90.0;
        let (cx, cy) = (110.0 + dx, y + 30.0);
        // A glass well, lit from above.
        let well =
            p.g.svg_path(&format!("M{} {cy}a30 30 0 1 0 60 0a30 30 0 1 0-60 0Z", cx - 30.0), 0.0, 0.0, 1.0);
        p.g.push_layer(well.as_ref(), 1.0);
        p.g.fill_rect_radial(
            Rect::new(cx - 30.0, cy - 30.0, 60.0, 60.0),
            (cx, cy - 9.0),
            40.0,
            40.0,
            &[(0.0, WHITE.with_a(0.07)), (1.0, WHITE.with_a(0.025))],
        );
        p.g.pop_layer();
        p.g.stroke_circle(cx, cy, 29.5, WHITE.with_a(0.07), 1.0);
        p.g.glow(cx, cy, 22.0, 22.0, LIME.with_a(0.10));
        p.g.line_icon(icon, Rect::new(cx - 13.0, cy - 13.0, 26.0, 26.0), LIME, 1.7);
        p.line(Font::Body, title, 162.0 + dx, y + 4.0, 380.0, 18.0, INK, Weight::Semi, Align::Left);
        p.line(
            Font::Body,
            detail,
            162.0 + dx,
            y + 31.0,
            380.0,
            15.0,
            NOTE,
            Weight::Regular,
            Align::Left,
        );
    }
}

fn location(p: &mut Painter, s: &State, dx: f32) {
    let chosen = s.location();
    let pin = chosen.as_ref().map(|(_, lat, lon, _)| (*lat as f32, *lon as f32));
    art::globe(p.g, p.art, dx, s.globe.0, s.globe.1, pin);
    let x = 70.0 + dx;
    p.heading(&["Set your location"], x, 104.0);
    for (i, l) in ["We use your location to work out accurate", "prayer times."].iter().enumerate() {
        p.line(
            Font::Body,
            l,
            x,
            158.0 + i as f32 * 25.5,
            440.0,
            17.0,
            SUB,
            Weight::Regular,
            Align::Left,
        );
    }
    let cx = 66.0 + dx;

    if s.searching {
        // The search field, with the closest matches under it.
        let r = Rect::new(cx, 236.0, 482.0, 72.0);
        p.card(r, true, None);
        p.g.line_icon(SEARCH, Rect::new(r.x + 28.0, r.cy() - 14.0, 28.0, 28.0), LIME, 1.7);
        let field = Rect::new(r.x + 80.0, r.y, r.w - 100.0, r.h);
        let size = 18.0;
        let typed = p.g.measure_in(Font::Body, &s.query, size, Weight::Regular);
        if s.query.is_empty() {
            p.g.text_in(Font::Body, "City name", field, size, NOTE, Weight::Regular, Align::Left);
        } else {
            p.g.text_in(Font::Body, &s.query, field, size, INK, Weight::Regular, Align::Left);
        }
        p.g.fill_rect(Rect::new(field.x + typed + 2.0, r.cy() - 11.0, 1.5, 22.0), LIME);
        let mut ry = r.b() + 10.0;
        if s.results.is_empty() && !s.query.trim().is_empty() {
            p.line(
                Font::Body,
                "No city by that name. Try another spelling",
                cx + 20.0,
                ry + 8.0,
                440.0,
                14.0,
                NOTE,
                Weight::Regular,
                Align::Left,
            );
        }
        for (i, city) in s.results.iter().enumerate() {
            let row = Rect::new(cx, ry, 482.0, 50.0);
            if i == s.cursor || p.hovered(row) {
                p.g.fill_rr(row, 12.0, WHITE.with_a(if i == s.cursor { 0.07 } else { 0.05 }));
            }
            let area = if city.region.is_empty() {
                city.country.to_owned()
            } else {
                format!("{}, {}", city.region, city.country)
            };
            p.card_text(city.name, &area, row.x + 24.0, row.y + 3.0, row.w - 48.0, 16.0);
            p.hit(row, Cmd::Result(i));
            ry += 52.0;
        }
        return;
    }

    // Use my current location. Its line says what happened, and names the
    // place once found.
    let here = chosen.is_some() && s.located_here;
    let r = Rect::new(cx, 236.0, 482.0, 92.0);
    let denied = s.locating == Locating::Denied;
    p.card(r, here, Some(if denied { Cmd::LocationSettings } else { Cmd::Locate }));
    p.card_icon(LOCATE, Rect::new(r.x + 30.0, r.y + 30.0, 32.0, 32.0), here || chosen.is_none(), 1.7);
    let place = chosen.as_ref().map(|c| c.0.clone()).unwrap_or_default();
    let note = match s.locating {
        Locating::Asking { .. } => "Finding this PC…".to_owned(),
        Locating::Denied => "Location is off for apps in Windows. Open settings".to_owned(),
        Locating::Failed => "Windows could not find this PC. Search instead".to_owned(),
        Locating::Remote => "No city nearby. Search for the closest one".to_owned(),
        Locating::Idle if here => place.clone(),
        Locating::Idle => "Recommended. Automatic and most accurate".to_owned(),
    };
    p.card_text("Use my current location", &note, r.x + 94.0, r.y + 20.0, r.w - 140.0, 18.0);
    if let Locating::Asking { since, .. } = s.locating {
        let turn = since.elapsed().as_secs_f32() * 5.0;
        p.g.arc(r.r() - 32.0, r.cy(), 9.0, turn, 4.0, LIME, 2.0);
    } else {
        p.card_icon(
            CHEVRON,
            Rect::new(r.r() - 44.0, r.cy() - 11.0, 22.0, 22.0),
            here || chosen.is_none(),
            2.0,
        );
    }

    // Enter a location by hand, which turns into the search field.
    let searched = chosen.is_some() && !s.located_here;
    let r = Rect::new(cx, 340.0, 482.0, 92.0);
    p.card(r, searched, Some(Cmd::Search));
    p.card_icon(SEARCH, Rect::new(r.x + 30.0, r.y + 30.0, 32.0, 32.0), searched, 1.7);
    let note = if searched {
        place
    } else {
        "Search for a city by name".to_owned()
    };
    p.card_text("Enter a location manually", &note, r.x + 94.0, r.y + 20.0, r.w - 140.0, 18.0);
    p.card_icon(CHEVRON, Rect::new(r.r() - 44.0, r.cy() - 11.0, 22.0, 22.0), searched, 2.0);

    privacy_line(p, cx + 4.0, 446.0);
}

/// "Your location stays on this PC", with the privacy policy beside it.
fn privacy_line(p: &mut Painter, x: f32, y: f32) {
    let size = 13.0;
    let lead = "Your location stays on this PC.";
    let faint = hex(0xF2F5EF).with_a(0.45);
    let lw = p.g.measure_in(Font::Body, lead, size, Weight::Regular);
    p.g.text_in(
        Font::Body,
        lead,
        Rect::new(x, y, lw + 2.0, 20.0),
        size,
        faint,
        Weight::Regular,
        Align::Left,
    );
    let link = "Privacy policy";
    let kw = p.g.measure_in(Font::Body, link, size, Weight::Medium);
    let r = Rect::new(x + lw + 6.0, y, kw + 2.0, 20.0);
    let hov = p.hovered(r.inset(-4.0));
    let c = if hov { INK } else { SUB };
    p.g.text_in(Font::Body, link, r, size, c, Weight::Medium, Align::Left);
    p.g.line(r.x, r.y + 17.0, r.x + kw, r.y + 17.0, c.with_a(if hov { 0.9 } else { 0.4 }), 1.0);
    p.hit(r.inset(-4.0), Cmd::PrivacyPolicy);
}

fn asr(p: &mut Painter, s: &State, dx: f32) {
    art::minaret(p.g, p.art, dx, s.shadow);
    let x = 80.0 + dx;
    p.heading(&["Select the Asr convention"], x, 96.0);
    p.line(
        Font::Body,
        "This changes when Asr begins.",
        x,
        150.0,
        440.0,
        17.0,
        SUB,
        Weight::Regular,
        Align::Left,
    );
    let options = [
        (
            false,
            204.0,
            "Standard (Shafi\u{2019}i, Maliki, Hanbali)",
            "Asr begins when a shadow equals the object\u{2019}s height",
        ),
        (
            true,
            302.0,
            "Hanafi",
            "Asr begins when a shadow is twice the object\u{2019}s height",
        ),
    ];
    for (hanafi, y, name, detail) in options {
        let r = Rect::new(74.0 + dx, y, 500.0, 86.0);
        // Nothing is chosen until the user picks.
        let on = s.asr_picked && s.draft.hanafi == hanafi;
        p.card(r, on, Some(Cmd::Asr(hanafi)));
        let (cx, cy) = (r.x + 39.0, r.y + 42.0);
        if on {
            p.g.glow(cx, cy, 20.0, 20.0, LIME.with_a(0.35));
            p.g.stroke_circle(cx, cy, 14.0, LIME, 2.0);
            p.g.circle(cx, cy, 9.0, LIME);
        } else {
            p.g.stroke_circle(cx, cy, 14.0, hex(0xF2F5EF).with_a(0.28), 2.0);
        }
        p.card_text(name, detail, r.x + 78.0, r.y + 20.0, r.w - 96.0, 17.0);
    }
    // Calculated times are an estimate; say so where they first appear.
    let note = "Prayer times are worked out on this PC from your location. They can differ from your local mosque by a few \
                minutes, so please check them with your mosque and adjust them if needed.";
    let faint = hex(0xF2F5EF).with_a(0.42);
    p.g.text_wrap_in(
        Font::Body,
        note,
        Rect::new(78.0 + dx, 404.0, 492.0, 60.0),
        12.5,
        faint,
        Weight::Regular,
        Align::Left,
    );
}

fn reminders(p: &mut Painter, s: &State, dx: f32) {
    p.heading(&["Choose a reminder style"], 88.0 + dx, 84.0);
    p.line(
        Font::Body,
        "How would you like to be reminded of each prayer?",
        88.0 + dx,
        138.0,
        640.0,
        17.0,
        SUB,
        Weight::Regular,
        Align::Left,
    );
    for (i, style) in STYLES.into_iter().enumerate() {
        let (col_i, row) = (i % 2, i / 2);
        let w = if i == STYLES.len() - 1 && STYLES.len() % 2 == 1 {
            750.0
        } else {
            366.0
        };
        let r = Rect::new(82.0 + col_i as f32 * 384.0 + dx, 184.0 + row as f32 * 96.0, w, 84.0);
        let on = s.style == style;
        p.card(r, on, Some(Cmd::Style(i)));
        p.card_icon(style_icon(style), Rect::new(r.x + 28.0, r.y + 28.0, 28.0, 28.0), on, 1.7);
        p.card_text(style.label(), style_detail(style), r.x + 84.0, r.y + 16.0, r.w - 100.0, 18.0);
    }
}

fn modules(p: &mut Painter, s: &State, dx: f32) {
    p.heading(&["Choose your modules"], 76.0 + dx, 84.0);
    p.line(
        Font::Body,
        "Turn on the tools you want in the notch. You can change these later.",
        76.0 + dx,
        138.0,
        720.0,
        17.0,
        SUB,
        Weight::Regular,
        Align::Left,
    );
    for (i, t) in s.toggles.iter().enumerate() {
        let r = Rect::new(70.0 + (i % 2) as f32 * 398.0 + dx, 192.0 + (i / 2) as f32 * 110.0, 366.0, 92.0);
        p.card(r, false, Some(Cmd::Toggle(i)));
        let (label, detail, icon) = describe(t.label);
        p.g.line_icon(icon, Rect::new(r.x + 24.0, r.y + 32.0, 28.0, 28.0), ICON, 1.6);
        p.card_text(label, detail, r.x + 72.0, r.y + 21.0, 200.0, 17.0);
        p.switch(r.r() - 80.0, r.y + 30.0, s.switches.get(i).copied().unwrap_or(if t.on { 1.0 } else { 0.0 }));
    }
}

fn done(p: &mut Painter, dx: f32) {
    p.art.draw(p.g, Layer::Done, dx);
    let (cx, cy) = (SIZE.0 / 2.0 + dx, 160.0);
    p.g.glow(cx, cy, 80.0, 80.0, LIME.with_a(0.12));
    p.g.halo_ring(cx, cy, 48.0, LIME.with_a(0.55), 14.0);
    p.g.circle(cx, cy, 48.0, LIME.with_a(0.06));
    p.g.stroke_circle(cx, cy, 48.0, LIME, 3.2);
    p.g.line_icon(
        &[("M4.8 12.2l4.3 4.3 8.3-9", false)],
        Rect::new(cx - 24.0, cy - 24.0, 48.0, 48.0),
        LIME,
        2.25,
    );
    p.g.text_in(
        Font::Heading,
        "You\u{2019}re all set!",
        Rect::new(dx, 240.0, SIZE.0, 48.0),
        38.0,
        INK,
        Weight::Semi,
        Align::Center,
    );
    let body = hex(0xF2F5EF).with_a(0.84);
    for (i, l) in ["Waqt is ready to keep you on time, in prayer", "and throughout your day."]
        .iter()
        .enumerate()
    {
        p.line(
            Font::Body,
            l,
            dx,
            306.0 + i as f32 * 33.0,
            SIZE.0,
            20.0,
            body,
            Weight::Regular,
            Align::Center,
        );
    }
    p.primary(Rect::new(SIZE.0 / 2.0 - 123.0 + dx, 410.0, 246.0, 64.0), "Open Waqt", false, 21.0, true, Cmd::Next);
}
