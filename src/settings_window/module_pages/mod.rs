//! The Modules part of the settings window: the Modules page, which only
//! says which modules are on, and one settings page per module, opened
//! from the list beneath Modules in the sidebar.
//!
//! Each module's page lives in its own file and draws below the page's
//! title and subtitle, from `y`, returning the y where it ends.

use super::*;

mod media;
mod performance;
mod prayer;
mod water;

/// Lit tile and row colours from the module pages' design.
const ACTIVE: Color = hex(0x1B221D);
const LINE: Color = WHITE.with_a(0.07);
const T2: Color = hex(0xB0B7B2);
const T3: Color = hex(0x858C87);

/// The module's panel as the app has it: (module index, icon, shown).
pub(super) fn panel(m: &Model, mp: ModulePage) -> Option<(usize, &'static str, bool)> {
    m.panels.iter().find(|(_, title, _, _)| *title == mp.title()).map(|&(i, _, icon, on)| (i, icon, on))
}

/// "Modules ›" above a module page's title; clicking it goes back.
pub(super) fn crumb(p: &mut Painter, r: Rect) {
    let w = p.g.measure_in(Font::Body, "Modules", 13.0, Weight::Regular);
    let hit = Rect::new(r.x - 4.0, r.y - 2.0, w + 28.0, r.h + 4.0);
    let c = if p.hovered(hit) { T2 } else { T3 };
    p.g.text_in(Font::Body, "Modules", Rect::new(r.x, r.y, w + 2.0, r.h), 13.0, c, Weight::Regular, Align::Left);
    p.g.icon("\u{E76C}", Rect::new(r.x + w + 6.0, r.cy() - 6.0, 12.0, 12.0), 9.0, c);
    p.hit(hit, Cmd::Page(Page::Modules));
}

/// A rounded group of rows, as the module pages draw them.
pub(super) fn group(p: &mut Painter, r: Rect) {
    p.card(r);
    p.g.stroke_rr(r.inset(0.5), 14.0, LINE, 1.0);
}

/// A 36 DIP icon tile; `lit` false dims the icon.
pub(super) fn tile(p: &mut Painter, r: Rect, icon: &str, lit: bool) {
    p.g.fill_rr(r, 10.0, ACTIVE);
    p.g.stroke_rr(r.inset(0.5), 10.0, LINE, 1.0);
    p.g.icon(icon, r, 15.0, if lit { col::TEXT } else { T3 });
}

/// A title over a quieter line, left-aligned in `r`, vertically centred.
pub(super) fn two_lines(p: &mut Painter, r: Rect, title: &str, hint: &str) {
    if hint.is_empty() {
        p.body(title, r, 14.0, col::TEXT, Weight::Regular);
        return;
    }
    let top = r.cy() - 19.0;
    p.body(title, Rect::new(r.x, top, r.w, 20.0), 14.0, col::TEXT, Weight::Regular);
    p.body(hint, Rect::new(r.x, top + 20.0, r.w, 18.0), 12.5, T3, Weight::Regular);
}

/// A row that opens another page: tile, title and hint, an optional value
/// and a chevron. Returns the row's bottom.
pub(super) fn link_row(p: &mut Painter, row: Rect, icon: &str, title: &str, hint: &str, value: &str, to: Page) -> f32 {
    let hov = p.hovered(row);
    if hov {
        p.g.fill_rr(row.inset_xy(4.0, 4.0), 10.0, WHITE.with_a(0.03));
    }
    let mut c = row.inset_xy(20.0, 0.0);
    let t = c.cut_left(36.0, 16.0).centered(36.0, 36.0);
    tile(p, t, icon, true);
    let chevron = c.cut_right(16.0, 12.0);
    p.g.icon("\u{E76C}", chevron.centered(16.0, 16.0), 10.0, if hov { col::TEXT } else { T3 });
    if !value.is_empty() {
        let vw = p.g.measure_in(Font::Body, value, 13.0, Weight::Regular).min(c.w * 0.45);
        let v = c.cut_right(vw + 2.0, 16.0);
        p.g.text_in(Font::Body, value, v, 13.0, T3, Weight::Regular, Align::Right);
    }
    two_lines(p, c, title, hint);
    p.hit(row, Cmd::Page(to));
    row.b()
}

/// The section heading over a group on a module page. Returns the y the
/// group starts at.
pub(super) fn heading(p: &mut Painter, x: f32, w: f32, y: f32, s: &str) -> f32 {
    p.g.text_in(Font::Heading, s, Rect::new(x, y, w, 22.0), 16.0, col::TEXT, Weight::Medium, Align::Left);
    y + 34.0
}

/// The module's own on/off switch, at the top of its page. Prayer Times
/// cannot be switched off, so it says so instead.
pub(super) fn show_row(p: &mut Painter, x: f32, w: f32, y: f32, m: &Model, mp: ModulePage, hint_on: &str, hint_off: &str) -> f32 {
    let Some((i, _, on)) = panel(m, mp) else {
        return y;
    };
    let card = Rect::new(x, y, w, 72.0);
    group(p, card);
    let mut c = card.inset_xy(20.0, 0.0);
    let title = format!("Show {} in the notch", mp.title());
    if mp == ModulePage::Prayer {
        let v = c.cut_right(80.0, 16.0);
        p.g.text_in(Font::Body, "Always on", v, 13.0, T3, Weight::Regular, Align::Right);
        two_lines(p, c, &title, hint_on);
    } else {
        let sw = c.cut_right(44.0, 16.0);
        two_lines(p, c, &title, if on { hint_on } else { hint_off });
        p.switch(card, sw, on, Cmd::App(m.ids.panel + i as u32));
    }
    card.b()
}

/// Module rows on the Modules page while one is carried to a new place in
/// the tab order, and while they settle afterwards.
#[derive(Default)]
pub(crate) struct Reorder {
    /// The carried row: (module index, pointer y when picked up, the
    /// row's y then).
    pub held: Option<(usize, f32, f32)>,
    /// Each row's drawn y, easing toward its place.
    ys: Vec<(usize, f32)>,
    at: Option<std::time::Instant>,
    /// Rows are still moving: keep painting.
    pub moving: bool,
    /// Where the carried row would land if let go now.
    drop: Option<Cmd>,
}

impl Reorder {
    fn y_of(&self, module: usize) -> Option<f32> {
        self.ys.iter().find(|(i, _)| *i == module).map(|(_, y)| *y)
    }

    pub fn pick_up(&mut self, module: usize, pointer_y: f32) {
        if let Some(y) = self.y_of(module) {
            self.held = Some((module, pointer_y, y));
            self.drop = None;
        }
    }

    /// Let go: the move to make, if the row changed place. The row glides
    /// from where it was let go into its new slot.
    pub fn put_down(&mut self) -> Option<Cmd> {
        self.held = None;
        self.moving = true;
        self.drop.take()
    }

    pub fn cancel(&mut self) {
        self.held = None;
        self.drop = None;
        self.moving = true;
    }
}

/// Six dots in two columns: the handle that picks a row up.
fn grip(p: &mut Painter, cx: f32, cy: f32, c: Color) {
    for (dx, dy) in [(-2.5, -5.0), (2.5, -5.0), (-2.5, 0.0), (2.5, 0.0), (-2.5, 5.0), (2.5, 5.0)] {
        p.g.circle(cx + dx, cy + dy, 1.4, c);
    }
}

/// Modules: one row per module with its switch, in tab order. A row's grip
/// picks it up; it follows the pointer and the others slide aside to show
/// where it will land. Each module's settings open from the sidebar.
pub(super) fn modules(p: &mut Painter, x: f32, w: f32, y: f32, m: &Model) -> f32 {
    const ROW: f32 = 72.0;
    let rows: Vec<(usize, ModulePage, &'static str, bool)> = m
        .panels
        .iter()
        .filter_map(|&(i, title, icon, on)| ModulePage::from_title(title).map(|mp| (i, mp, icon, on)))
        .collect();
    if rows.is_empty() {
        return y;
    }
    let n = rows.len();
    let card = Rect::new(x, y, w, ROW * n as f32);
    group(p, card);
    for k in 1..n {
        p.g.fill_rect(Rect::new(x, y + ROW * k as f32, w, 1.0), LINE);
    }

    // Where each row belongs now: its own slot, or, while one is carried,
    // the slots left after taking it out and putting it in under the pointer.
    let now = std::time::Instant::now();
    let dt = p.reorder.at.map_or(0.0, |at| now.duration_since(at).as_secs_f32().min(0.1));
    p.reorder.at = Some(now);
    let held = p.reorder.held.filter(|(i, ..)| rows.iter().any(|r| r.0 == *i));
    let original: Vec<usize> = rows.iter().map(|r| r.0).collect();
    let mut order = original.clone();
    let mut carried_y = None;
    if let Some((module, pointer0, y0)) = held {
        let top = (y0 + p.mouse.1 - pointer0).clamp(y, y + ROW * (n - 1) as f32);
        carried_y = Some(top);
        let to = (((top - y) / ROW).round() as usize).min(n - 1);
        order.retain(|&i| i != module);
        order.insert(to, module);
        p.reorder.drop = (order != original).then(|| match to {
            0 => Cmd::MoveTab { module, target: order[1], after: false },
            _ => Cmd::MoveTab { module, target: order[to - 1], after: true },
        });
    }
    let k = 1.0 - (-dt * 18.0).exp();
    let mut moving = false;
    for (slot, &module) in order.iter().enumerate() {
        let goal = y + ROW * slot as f32;
        let shown = match (carried_y, held) {
            (Some(top), Some((h, ..))) if h == module => top,
            _ => match p.reorder.y_of(module) {
                Some(was) => was + (goal - was) * k,
                None => goal,
            },
        };
        let settled = (goal - shown).abs() <= 0.3;
        moving |= !settled;
        let value = if settled { goal } else { shown };
        match p.reorder.ys.iter_mut().find(|(i, _)| *i == module) {
            Some(entry) => entry.1 = value,
            None => p.reorder.ys.push((module, value)),
        }
    }
    p.reorder.moving = moving || held.is_some();

    // Resting rows first, the carried one last so it passes over them.
    let carried = held.map(|(i, ..)| i);
    for &(i, mp, icon, on) in rows.iter().filter(|r| Some(r.0) != carried) {
        let ry = p.reorder.y_of(i).unwrap_or(y);
        module_row(p, Rect::new(x, ry, w, ROW), i, mp, icon, on, m, held.is_none());
    }
    if let Some(&(i, mp, icon, on)) = rows.iter().find(|r| Some(r.0) == carried) {
        let row = Rect::new(x, p.reorder.y_of(i).unwrap_or(y), w, ROW);
        // Lifted: a raised surface with a soft shadow under it.
        p.g.fill_rr(Rect::new(row.x + 2.0, row.y + 6.0, row.w - 4.0, row.h), 14.0, hex(0x000000).with_a(0.35));
        p.g.fill_rr(row, 14.0, hex(0x202822));
        p.g.stroke_rr(row.inset(0.5), 14.0, WHITE.with_a(0.12), 1.0);
        module_row(p, row, i, mp, icon, on, m, false);
    }
    card.b()
}

/// One row on the Modules page. `live` false draws it without hover or
/// clicks (while a row is carried).
#[allow(clippy::too_many_arguments)]
fn module_row(p: &mut Painter, row: Rect, i: usize, mp: ModulePage, icon: &str, on: bool, m: &Model, live: bool) {
    let locked = mp == ModulePage::Prayer;
    let carried = p.reorder.held.is_some_and(|(h, ..)| h == i);
    if live && !locked && p.hovered(row) {
        p.g.fill_rr(row.inset_xy(4.0, 4.0), 10.0, WHITE.with_a(0.03));
    }
    let mut c = row.inset_xy(12.0, 0.0);
    let handle = c.cut_left(24.0, 8.0);
    let grip_zone = Rect::new(row.x, row.y, handle.r() + 4.0 - row.x, row.h);
    let grip_ink = if carried || (live && p.hovered(grip_zone)) { col::TEXT } else { T3 };
    grip(p, handle.cx(), handle.cy(), grip_ink);
    let t = c.cut_left(36.0, 16.0).centered(36.0, 36.0);
    tile(p, t, icon, on);
    if locked {
        let v = c.cut_right(80.0, 16.0);
        p.g.text_in(Font::Body, "Always on", v, 13.0, T3, Weight::Regular, Align::Right);
    } else {
        let sw = c.cut_right(44.0, 16.0);
        if live {
            // The rest of the row flips the switch.
            let rest = Rect::new(grip_zone.r(), row.y, row.r() - grip_zone.r(), row.h);
            p.switch(rest, sw, on, Cmd::App(m.ids.panel + i as u32));
        } else {
            draw_switch(p, sw, on);
        }
    }
    if live {
        p.hit(grip_zone, Cmd::Grip(i));
    }
    p.g.text_in(Font::Body, mp.title(), Rect::new(c.x, row.cy() - 19.0, c.w, 20.0), 14.5, col::TEXT, Weight::Regular, Align::Left);
    p.body(mp.blurb(), Rect::new(c.x, row.cy() + 1.0, c.w, 18.0), 12.5, T3, Weight::Regular);
}

/// The switch alone, for a row that takes no clicks.
fn draw_switch(p: &mut Painter, r: Rect, on: bool) {
    let sw = r.centered(40.0, 22.0);
    p.g.fill_rr(sw, 11.0, if on { GREEN } else { WHITE.with_a(0.14) });
    let kx = if on { sw.r() - 11.0 } else { sw.x + 11.0 };
    p.g.circle(kx, sw.cy(), 8.0, WHITE);
}

/// One module's settings page.
pub(super) fn module(p: &mut Painter, mp: ModulePage, x: f32, w: f32, y: f32, m: &Model) -> f32 {
    match mp {
        ModulePage::Prayer => prayer::page(p, x, w, y, m),
        ModulePage::Media => media::page(p, x, w, y, m),
        ModulePage::Water => water::page(p, x, w, y, m),
        ModulePage::Performance => performance::page(p, x, w, y, m),
    }
}
