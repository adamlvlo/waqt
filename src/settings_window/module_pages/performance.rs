//! Performance: whether the panel shows, which graphs it draws and how far
//! back, and the busy processor alert.

use super::*;
use crate::modules::monitor::{PerfView, A_ALERT, A_CPU, A_HISTORY, A_LIMIT, A_RAM, CPU_GLYPH, HISTORIES, LIMITS, RAM_GLYPH};

const ROW_PAD: f32 = 20.0;
/// Width of a three-choice segmented control (three 84 DIP cells).
const SEG_W: f32 = 264.0;

pub(super) fn page(p: &mut Painter, x: f32, w: f32, y: f32, m: &Model) -> f32 {
    let y = show_row(
        p,
        x,
        w,
        y,
        m,
        ModulePage::Performance,
        "On. Waqt measures only while the panel is open",
        "Off. When on, Waqt measures only while the panel is open",
    );
    let Some(v) = m.performance else { return y };
    let y = graphs(p, x, w, y + 32.0, &v);
    alerts(p, x, w, y + 32.0, &v)
}

fn graphs(p: &mut Painter, x: f32, w: f32, y: f32, v: &PerfView) -> f32 {
    let y = heading(p, x, w, y, "Graphs");
    let rows = [(CPU_GLYPH, "Processor", v.cpu, A_CPU), (RAM_GLYPH, "Memory", v.ram, A_RAM)];
    let card = Rect::new(x, y, w, 60.0 * rows.len() as f32 + 64.0);
    group(p, card);
    let mut ry = card.y;
    for (glyph, name, on, id) in rows {
        let row = Rect::new(card.x, ry, card.w, 60.0);
        // The last graph left stays on: its switch is shown but locked.
        let locked = on && rows.iter().filter(|r| r.2).count() == 1;
        let mut c = row.inset_xy(ROW_PAD, 0.0);
        tile(p, c.cut_left(36.0, 16.0).centered(36.0, 36.0), glyph, on);
        let sw = c.cut_right(44.0, 16.0);
        p.body(name, c, 14.0, col::TEXT, Weight::Regular);
        if locked {
            locked_switch(p, sw);
        } else {
            p.switch(row, sw, on, Cmd::Performance(id));
        }
        p.g.fill_rect(Rect::new(card.x, row.b(), card.w, 1.0), LINE);
        ry = row.b();
    }
    let row = Rect::new(card.x, ry, card.w, 64.0);
    let c = row.inset_xy(ROW_PAD, 0.0);
    p.body("History", c, 14.0, col::TEXT, Weight::Regular);
    let labels: Vec<String> = HISTORIES.iter().map(|s| format!("{} min", s / 60)).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let cmds: Vec<Cmd> = (0..HISTORIES.len()).map(|k| Cmd::Performance(A_HISTORY + k as u32)).collect();
    let seg = Rect::new(c.r() - SEG_W, row.cy() - 18.0, SEG_W, 36.0);
    p.segmented(seg, &labels, HISTORIES.iter().position(|h| *h == v.history), &cmds);
    card.b()
}

fn alerts(p: &mut Painter, x: f32, w: f32, y: f32, v: &PerfView) -> f32 {
    const HINT: &str = "A quiet nudge after a whole minute above the limit. Keeps measuring while the panel is closed";
    let y = heading(p, x, w, y, "Alerts");
    let text_w = w - ROW_PAD * 2.0 - (SEG_W + 16.0 + 44.0 + 24.0);
    let lines = hint_lines(p, HINT, text_w);
    let card = Rect::new(x, y, w, (22.0 + 18.0 * lines + 32.0).max(80.0));
    group(p, card);
    // Title over a hint that may wrap, centred in the card.
    let top = card.cy() - (22.0 + 18.0 * lines) / 2.0;
    let tx = card.x + ROW_PAD;
    p.body("Processor stays busy", Rect::new(tx, top, text_w, 20.0), 14.0, col::TEXT, Weight::Regular);
    p.g.text_wrap_in(Font::Body, HINT, Rect::new(tx, top + 22.0, text_w, 18.0 * lines + 2.0), 12.5, T3, Weight::Regular, Align::Left);
    let sw = Rect::new(card.r() - ROW_PAD - 44.0, card.y, 44.0, card.h);
    let seg = Rect::new(sw.x - 16.0 - SEG_W, card.cy() - 18.0, SEG_W, 36.0);
    let labels: Vec<String> = LIMITS.iter().map(|l| format!("{l}%")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let cmds: Vec<Cmd> = (0..LIMITS.len()).map(|k| Cmd::Performance(A_LIMIT + k as u32)).collect();
    p.segmented(seg, &labels, LIMITS.iter().position(|l| *l == v.limit), &cmds);
    // Only the switch's own area toggles, so the limits stay clickable.
    p.switch(sw.inset_xy(-8.0, 12.0), sw, v.alert, Cmd::Performance(A_ALERT));
    card.b()
}

/// Roughly how many lines `hint` wraps to in `w` (a little generous, as
/// wrapping breaks at words).
fn hint_lines(p: &mut Painter, hint: &str, w: f32) -> f32 {
    let one = p.g.measure_in(Font::Body, hint, 12.5, Weight::Regular);
    (one * 1.1 / w.max(1.0)).ceil().max(1.0)
}

/// An "on" switch that cannot be turned off, drawn faded and taking no
/// clicks.
fn locked_switch(p: &mut Painter, r: Rect) {
    let sw = r.centered(40.0, 22.0);
    p.g.fill_rr(sw, 11.0, GREEN.with_a(0.45));
    p.g.circle(sw.r() - 11.0, sw.cy(), 8.0, WHITE.with_a(0.6));
}
