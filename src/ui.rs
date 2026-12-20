//! Immediate-mode controls for the notch panels.
//!
//! Panels redraw from scratch each frame. A control draws itself and
//! records a `Hit` (its rectangle, the panel that drew it and an id). On a
//! click the app finds the topmost hit under the pointer and passes its id
//! to that panel's `Module::action`.

use std::ops::{Deref, DerefMut};

use crate::design::{self, brand, Interaction};
use crate::gfx::*;

/// Corner radius shared by buttons, chips and fields.
const CONTROL_RADIUS: f32 = 10.0;
const BLACK: Color = hex(brand::BLACK);
const WHITE: Color = hex(brand::WHITE);

/// A clickable area recorded while drawing: which control (`id`) of which
/// owner (`module`: a panel's index, or one the app reserves) sits where.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub id: u32,
    pub module: usize,
    pub rect: Rect,
    /// The tooltip; an empty one means "ask the owner".
    pub tip: &'static str,
}

/// What a panel draws with during one frame.
pub struct Ui<'a> {
    /// Seconds since Waqt started; animations run on it.
    pub t: f64,
    /// Where the pointer is, in DIPs. Far outside the canvas when the
    /// pointer is somewhere else.
    pub mouse: (f32, f32),
    /// The panel drawing now; every hit it records is tagged with it.
    pub module: usize,
    pub hits: &'a mut Vec<Hit>,
    pub g: &'a mut Gfx,
}

impl Deref for Ui<'_> {
    type Target = Gfx;
    fn deref(&self) -> &Gfx {
        self.g
    }
}

impl DerefMut for Ui<'_> {
    fn deref_mut(&mut self) -> &mut Gfx {
        self.g
    }
}

impl Ui<'_> {
    pub fn hit(&mut self, r: Rect, id: u32) {
        self.hit_tip(r, id, "");
    }

    pub fn hit_tip(&mut self, rect: Rect, id: u32, tip: &'static str) {
        let module = self.module;
        self.hits.push(Hit { rect, module, id, tip });
    }

    pub fn hovered(&self, r: Rect) -> bool {
        r.contains(self.mouse.0, self.mouse.1)
    }

    fn state(&self, r: Rect) -> Interaction {
        if self.hovered(r) {
            Interaction::Hovered
        } else {
            Interaction::Normal
        }
    }

    /// A ring just outside a control that has keyboard focus.
    pub fn focus_ring(&mut self, r: Rect, radius: f32) {
        let gap = design::focus::OUTSET;
        self.stroke_rr(r.inset(-gap), radius + gap, col::FOCUS, design::focus::WIDTH);
    }

    /// The fill a control shows in each interaction state.
    pub fn control_surface(&mut self, r: Rect, radius: f32, base: Color, state: Interaction) {
        let fill = match state {
            Interaction::Normal => base,
            Interaction::Hovered | Interaction::Focused => base.lerp(col::TEXT, 0.08),
            Interaction::Pressed => base.lerp(col::TEXT, 0.14),
            Interaction::Selected => base.lerp(col::ACCENT, design::state::SELECTED_ALPHA),
            Interaction::Disabled => base.mul_a(design::state::DISABLED_CONTENT_ALPHA),
        };
        self.fill_rr(r, radius, fill);
        if state == Interaction::Focused {
            self.focus_ring(r, radius);
        }
    }

    /// A quiet button: translucent white with light text.
    pub fn button(&mut self, r: Rect, label: &str, id: u32) {
        self.button_c(r, label, id, col::BTN, col::TEXT);
    }

    /// The lime primary button.
    pub fn button_primary(&mut self, r: Rect, label: &str, id: u32) {
        self.button_accent(r, label, id, col::ACCENT);
    }

    /// A filled button in `accent` with black text.
    pub fn button_accent(&mut self, r: Rect, label: &str, id: u32, accent: Color) {
        let fill = if self.hovered(r) { accent.lerp(WHITE, 0.15) } else { accent };
        self.fill_rr(r, CONTROL_RADIUS, fill);
        self.text(label, r, design::type_size::META + 0.5, BLACK, Weight::Semi, Align::Center);
        self.hit(r, id);
    }

    pub fn button_c(&mut self, r: Rect, label: &str, id: u32, fill: Color, ink: Color) {
        let state = self.state(r);
        self.control_surface(r, CONTROL_RADIUS, fill, state);
        self.text(label, r, design::type_size::META + 0.5, ink, Weight::Semi, Align::Center);
        self.hit(r, id);
    }

    /// One option of a segmented choice; the chosen one is filled.
    pub fn chip(&mut self, r: Rect, label: &str, id: u32, selected: bool, accent: Color) {
        let hover = self.hovered(r);
        let (fill, ink, weight) = match (selected, hover) {
            (true, false) => (accent, BLACK, Weight::Semi),
            (true, true) => (accent.lerp(WHITE, 0.12), BLACK, Weight::Semi),
            (false, false) => (col::BTN, col::DIM, Weight::Medium),
            (false, true) => (col::BTN_HOVER, col::DIM, Weight::Medium),
        };
        self.fill_rr(r, CONTROL_RADIUS - 2.0, fill);
        self.text(label, r, design::type_size::META, ink, weight, Align::Center);
        self.hit(r, id);
    }

    /// A small sentence-case label ("Next prayer") starting at (x, y).
    /// Returns the x just past it.
    pub fn eyebrow(&mut self, s: &str, x: f32, y: f32, size: f32, c: Color) -> f32 {
        let w = self.g.measure_in(Font::Body, s, size, Weight::Medium);
        self.g.text_in(Font::Body, s, Rect::new(x, y, w + 4.0, size + 6.0), size, c, Weight::Medium, Align::Left);
        x + w
    }

    /// A line in the heading face.
    pub fn heading(&mut self, s: &str, r: Rect, size: f32, c: Color, align: Align) {
        self.g.text_in(Font::Heading, s, r, size, c, Weight::Semi, align);
    }

    pub fn measure_heading(&mut self, s: &str, size: f32) -> f32 {
        self.g.measure_in(Font::Heading, s, size, Weight::Semi)
    }

    /// A large time such as "6:15 AM": the figures in the heading face and
    /// the AM/PM smaller, sitting on the same baseline area. Returns the
    /// right edge of what was drawn.
    pub fn clock_big(&mut self, clock: &str, x: f32, y: f32, size: f32, c: Color) -> f32 {
        let (figures, suffix) = clock.split_once(' ').unwrap_or((clock, ""));
        let line = size * 1.25;
        let fw = self.measure_heading(figures, size);
        self.heading(figures, Rect::new(x - 1.0, y, fw + 4.0, line), size, c, Align::Left);
        if suffix.is_empty() {
            return x + fw;
        }
        let small = (size * 0.36).max(10.0);
        let sw = self.measure_heading(suffix, small);
        let sx = x + fw + small * 0.3;
        self.heading(suffix, Rect::new(sx, y + line - small * 1.6, sw + 4.0, small * 1.3), small, c, Align::Left);
        sx + sw
    }

    /// A small diamond bullet; with `fill` None it is an outline drawn on
    /// background `bg`.
    pub fn diamond(&mut self, cx: f32, cy: f32, r: f32, fill: Option<Color>, outline: Color, bg: Color) {
        let corners = |k: f32| [(cx, cy - k), (cx + k, cy), (cx, cy + k), (cx - k, cy)];
        match fill {
            Some(c) => self.polygon(&corners(r), c),
            None => {
                self.polygon(&corners(r), outline);
                self.polygon(&corners(r - 1.4), bg);
            }
        }
    }

    /// A raised card with a hairline edge.
    pub fn card(&mut self, r: Rect) {
        self.fill_rr(r, design::radius::CARD, col::CARD);
        self.stroke_rr(r.inset(0.5), design::radius::CARD, col::HAIRLINE.mul_a(0.6), 1.0);
    }

    /// The deep green hero card behind the one figure that matters most.
    pub fn hero(&mut self, r: Rect) {
        let radius = design::radius::PANEL;
        self.fill_rr_gradient(r, radius, (r.x, r.b()), (r.r(), r.y), hex(0x101A12), hex(0x34491C));
        self.stroke_rr(r.inset(0.5), radius, hex(0x6E8750).with_a(0.45), 1.0);
    }

    /// A centred title with a quieter hint under it.
    pub fn empty_state(&mut self, r: Rect, title: &str, hint: &str) {
        let block = r.centered(r.w, 44.0);
        self.heading(title, Rect::new(block.x, block.y, block.w, 22.0), 15.0, col::TEXT, Align::Center);
        self.text(hint, Rect::new(block.x, block.y + 24.0, block.w, 18.0), 12.0, col::FAINT, Weight::Regular, Align::Center);
    }

    /// A one-line text field. The owning panel keeps the text and handles
    /// keys; this draws it (with a blinking caret while `editing`).
    pub fn text_field(&mut self, r: Rect, value: &str, placeholder: &str, editing: bool, id: u32, _accent: Color) {
        let border = if editing {
            col::ACCENT.with_a(0.7)
        } else if self.hovered(r) {
            col::TEXT.with_a(0.16)
        } else {
            col::TEXT.with_a(0.09)
        };
        self.fill_rr(r, CONTROL_RADIUS - 2.0, col::WELL);
        self.stroke_rr(r.inset(0.5), CONTROL_RADIUS - 2.0, border, 1.0);
        let caret_on = editing && (self.t * 2.0).floor() as i64 % 2 == 0;
        let (shown, ink) = if value.is_empty() && !editing {
            (placeholder.to_owned(), col::FAINT)
        } else {
            (format!("{value}{}", if caret_on { "|" } else { "" }), col::TEXT)
        };
        self.text(&shown, r.inset_xy(9.0, 0.0), design::type_size::META, ink, Weight::Regular, Align::Left);
        self.hit(r, id);
    }

    /// A round icon button. With `fill` None only a hover disc shows.
    /// Icon-only buttons always carry a tooltip.
    pub fn icon_btn(&mut self, r: Rect, glyph: &str, id: u32, size: f32, ink: Color, fill: Option<Color>, tip: &'static str) {
        let hover = self.hovered(r);
        let radius = r.w.min(r.h) * 0.5;
        match (fill, hover) {
            (Some(f), true) => self.fill_rr(r, radius, f.lerp(col::TEXT, 0.15)),
            (Some(f), false) => self.fill_rr(r, radius, f),
            (None, true) => self.fill_rr(r, radius, col::BTN_HOVER),
            (None, false) => {}
        }
        self.icon(glyph, r, size, ink);
        self.hit_tip(r, id, tip);
    }

    /// A slim bar filled to `frac`. With an id it is a seek bar: it thickens
    /// under the pointer and the click's relative x reaches the panel.
    pub fn progress(&mut self, r: Rect, frac: f32, ink: Color, id: Option<u32>) {
        let grab = r.inset_xy(0.0, -6.0);
        let thick = if id.is_some() && self.hovered(grab) { r.h + 2.0 } else { r.h };
        let track = Rect::new(r.x, r.cy() - thick * 0.5, r.w, thick);
        self.fill_rr(track, thick * 0.5, col::TEXT.with_a(0.09));
        let frac = frac.clamp(0.0, 1.0);
        if frac > 0.0 {
            self.fill_rr(Rect::new(track.x, track.y, (track.w * frac).max(thick), thick), thick * 0.5, ink);
        }
        if let Some(id) = id {
            self.hit(grab, id);
        }
    }

    /// A row with a label and an on/off switch; the whole row clicks.
    pub fn toggle(&mut self, r: Rect, label: &str, on: bool, id: u32, _accent: Color) {
        let hover = self.hovered(r);
        if hover {
            self.fill_rr(r, 8.0, col::TEXT.with_a(0.04));
        }
        let mut row = r.inset_xy(8.0, 0.0);
        let switch = row.cut_right(34.0, 8.0).centered(34.0, 18.0);
        self.text(label, row, design::type_size::CAPTION, col::TEXT, Weight::Regular, Align::Left);
        let track = match (on, hover) {
            (true, _) => col::GREEN,
            (false, true) => col::TEXT.with_a(0.2),
            (false, false) => col::TEXT.with_a(0.14),
        };
        self.fill_rr(switch, 9.0, track);
        let knob = if on { switch.r() - 9.0 } else { switch.x + 9.0 };
        self.circle(knob, switch.cy(), 6.5, WHITE);
        self.hit(r, id);
    }

    /// A round check mark (drawn only; the caller registers the hit).
    pub fn check(&mut self, cx: f32, cy: f32, on: bool, accent: Color) {
        if on {
            self.circle(cx, cy, 8.0, accent);
            self.icon(glyph::CHECK, Rect::new(cx - 8.0, cy - 8.0, 16.0, 16.0), 9.0, BLACK);
        } else {
            self.stroke_circle(cx, cy, 7.5, col::DIM, 1.4);
        }
    }
}
