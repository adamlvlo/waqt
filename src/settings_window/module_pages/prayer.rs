//! Settings > Modules > Prayer Times: only how the notch's home panel looks.
//! Times, reminders and the adhan keep their own pages; this page links to
//! them instead of repeating their settings.

use super::*;
use crate::modules::prayer::{A_HIJRI, A_NEXT_SHOWS, A_SUNRISE};

/// Height of a row with a label only, and of one with a hint below it.
const ROW: f32 = 56.0;
const ROW_HINT: f32 = 62.0;
const LINK_ROW: f32 = 66.0;

/// Draw the page from `y`; returns where it ends.
pub(super) fn page(p: &mut Painter, x: f32, w: f32, y: f32, m: &Model) -> f32 {
    let Some(pv) = &m.prayer else { return no_prayer(p, x, w, y) };

    // In the notch: what the home panel shows.
    let mut y = section_label(p, x, w, y, "In the notch");
    let card = Rect::new(x, y, w, ROW * 3.0 + ROW_HINT * 2.0);
    p.card(card);
    let c = card.inset_xy(20.0, 0.0);
    let mut ry = c.y;

    let next = [Cmd::Prayer(A_NEXT_SHOWS), Cmd::Prayer(A_NEXT_SHOWS + 1)];
    ry = choice_row(p, c, ry, "Next prayer shows", &["Its time", "Countdown"], usize::from(pv.countdown), &next, 200.0);
    p.divider(c.x, c.r(), ry);

    let clock = [Cmd::App(m.ids.clock_format), Cmd::App(m.ids.clock_format + 1)];
    ry = choice_row(p, c, ry, "Clock", &["12-hour", "24-hour"], usize::from(!m.clock12), &clock, 180.0);
    p.divider(c.x, c.r(), ry);

    ry = p.switch_row(c.x, c.w, ry + 2.0, "Sunrise", "A row between Fajr and Dhuhr", pv.sunrise_row, Cmd::Prayer(A_SUNRISE)) + 2.0;
    p.divider(c.x, c.r(), ry);

    ry = p.switch_row(
        c.x,
        c.w,
        ry + 2.0,
        "Hijri date",
        "In place of today\u{2019}s date, with your moon sighting adjustment",
        pv.hijri_on,
        Cmd::Prayer(A_HIJRI),
    ) + 2.0;
    p.divider(c.x, c.r(), ry);

    let open = [Cmd::App(m.ids.open_on), Cmd::App(m.ids.open_on + 1)];
    choice_row(p, c, ry, "Open the notch on", &["Prayer Times", "Last panel"], usize::from(!m.open_on_prayer), &open, 210.0);
    y = card.b() + 34.0;

    // More for prayers: the pages that hold the rest.
    y = section_label(p, x, w, y, "More for prayers");
    let card = Rect::new(x, y, w, LINK_ROW * 3.0);
    p.card(card);
    let method = crate::modules::prayer::METHODS[pv.method].1;
    // The city alone: the region and country would crowd the row.
    let place = pv.place.split(',').next().unwrap_or(&pv.place).trim();
    let links = [
        (Page::Prayer, "Location and calculation method", format!("{place} \u{00B7} {method}")),
        (Page::Reminders, "When and how each prayer reminds you", String::new()),
        (Page::Audio, "Voice, volume and the Fajr adhan", String::new()),
    ];
    for (k, (target, caption, value)) in links.iter().enumerate() {
        let row = Rect::new(card.x, card.y + k as f32 * LINK_ROW, card.w, LINK_ROW);
        link_row(p, card, row, *target, caption, value);
        if k + 1 < links.len() {
            p.divider(card.x + 20.0, card.r() - 20.0, row.b());
        }
    }
    card.b()
}

/// A label on the left and a segmented control on the right; returns the
/// row's bottom.
fn choice_row(p: &mut Painter, c: Rect, y: f32, label: &str, options: &[&str], selected: usize, cmds: &[Cmd], seg_w: f32) -> f32 {
    let row = Rect::new(c.x, y, c.w, ROW);
    p.body(label, row, 14.0, col::TEXT, Weight::Regular);
    let seg = Rect::new(row.r() - seg_w, row.cy() - 18.0, seg_w, 36.0);
    p.segmented(seg, options, Some(selected), cmds);
    row.b()
}

/// One way into another settings page: an icon tile, its name and what it
/// holds, an optional current value, and a chevron. The whole row clicks.
fn link_row(p: &mut Painter, card: Rect, row: Rect, target: Page, caption: &str, value: &str) {
    let hov = p.hovered(row);
    let down = p.down(Cmd::Page(target));
    if hov || down {
        // Clipped to the card, so the first and last rows keep its corners.
        p.g.push_clip_rr(card, 14.0);
        p.g.fill_rect(row, WHITE.with_a(if down { 0.05 } else { 0.03 }));
        p.g.pop_layer();
    }
    let mut c = row.inset_xy(20.0, 0.0);
    let tile = c.cut_left(36.0, 16.0).centered(36.0, 36.0);
    p.g.fill_rr(tile, 10.0, WHITE.with_a(0.05));
    p.g.stroke_rr(tile.inset(0.5), 9.5, WHITE.with_a(0.06), 1.0);
    p.g.icon(target.icon(), tile, 15.0, col::TEXT);
    let chevron = c.cut_right(14.0, 12.0);
    p.g.icon(glyph::CHEVRON_RIGHT, chevron.centered(14.0, 14.0), 11.0, if hov { col::TEXT } else { col::DIM });
    if !value.is_empty() {
        let vw = p.g.measure_in(Font::Body, value, 13.5, Weight::Regular).min(c.w * 0.5);
        let v = c.cut_right(vw + 2.0, 16.0);
        p.g.text_in(Font::Body, value, v, 13.5, col::DIM, Weight::Regular, Align::Right);
    }
    p.body(target.label(), Rect::new(c.x, c.y + 13.0, c.w, 20.0), 14.0, col::TEXT, Weight::Regular);
    p.body(caption, Rect::new(c.x, c.y + 34.0, c.w, 18.0), 12.5, col::FAINT, Weight::Regular);
    p.hit(row, Cmd::Page(target));
}
