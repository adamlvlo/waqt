//! Media: whatever is playing on this PC, in its own notch panel. How the
//! tab behaves, what happens to playback during the adhan, and
//! which apps it follows.
#![allow(clippy::too_many_arguments)]

use super::*;
use crate::modules::media::*;

const ROW: f32 = 56.0;
const ROW_HINT: f32 = 64.0;

fn row_h(hint: &str) -> f32 {
    if hint.is_empty() {
        ROW
    } else {
        ROW_HINT
    }
}

/// A group holding rows of the given heights, with hairlines between.
fn rows(p: &mut Painter, x: f32, w: f32, y: f32, heights: &[f32]) {
    group(p, Rect::new(x, y, w, heights.iter().sum()));
    let mut at = y;
    for h in &heights[..heights.len().saturating_sub(1)] {
        at += h;
        p.g.fill_rect(Rect::new(x, at, w, 1.0), LINE);
    }
}

/// One row: `lead` DIPs before the text (for a tile), the title and hint,
/// and a control `control_w` wide on the right. Returns (row, control).
fn row(p: &mut Painter, x: f32, w: f32, y: f32, title: &str, hint: &str, lead: f32, control_w: f32) -> (Rect, Rect) {
    let row = Rect::new(x, y, w, row_h(hint));
    let mut c = row.inset_xy(20.0, 0.0);
    let control = c.cut_right(control_w, 16.0);
    c.cut_left(lead, 0.0);
    two_lines(p, c, title, hint);
    (row, control)
}

fn hover(p: &mut Painter, r: Rect) {
    if p.hovered(r) {
        p.g.fill_rr(r.inset_xy(4.0, 4.0), 10.0, WHITE.with_a(0.03));
    }
}

fn switch(p: &mut Painter, x: f32, w: f32, y: f32, title: &str, hint: &str, on: bool, id: u32) -> f32 {
    let (r, control) = row(p, x, w, y, title, hint, 0.0, 44.0);
    hover(p, r);
    p.switch(r, control, on, Cmd::Media(id));
    r.b()
}

fn choice(p: &mut Painter, x: f32, w: f32, y: f32, title: &str, hint: &str, labels: &[&str], selected: usize, ids: &[u32], seg_w: f32) -> f32 {
    let (r, control) = row(p, x, w, y, title, hint, 0.0, seg_w);
    let cmds: Vec<Cmd> = ids.iter().map(|id| Cmd::Media(*id)).collect();
    p.segmented(control.centered(seg_w, 36.0), labels, Some(selected), &cmds);
    r.b()
}

/// A section heading with a quieter note beside it.
fn heading_with_note(p: &mut Painter, x: f32, w: f32, y: f32, title: &str, note: &str) -> f32 {
    let next = heading(p, x, w, y, title);
    let tw = p.g.measure_in(Font::Heading, title, 16.0, Weight::Medium);
    p.body(note, Rect::new(x + tw + 10.0, y + 1.0, w - tw - 10.0, 22.0), 13.0, T3, Weight::Regular);
    next
}

pub(super) fn page(p: &mut Painter, x: f32, w: f32, y: f32, m: &Model) -> f32 {
    let y = show_row(
        p,
        x,
        w,
        y,
        m,
        ModulePage::Media,
        "Cover, seek bar and playback controls in their own tab",
        "Off. Its tab is gone from the notch until you switch it on",
    );
    match &m.media {
        Some(v) => settings(p, x, w, y + 28.0, v),
        None => y,
    }
}

fn settings(p: &mut Painter, x: f32, w: f32, y: f32, v: &MediaView) -> f32 {
    // In the notch.
    let mut y = heading(p, x, w, y, "In the notch");
    let tab_hint = "Hide it when nothing has played for a while";
    let switch_hint = "Only while the notch is open on another panel";
    rows(p, x, w, y, &[ROW_HINT, ROW, ROW_HINT]);
    y = choice(p, x, w, y, "Show the Media tab", tab_hint, &["While playing", "Always"], usize::from(v.tab_always), &[A_TAB_WHILE_PLAYING, A_TAB_ALWAYS], 200.0);
    y = choice(p, x, w, y, "Seek bar shows", "", &["Time left", "Length"], usize::from(!v.seek_left), &[A_SEEK_LEFT, A_SEEK_LENGTH], 176.0);
    y = switch(p, x, w, y, "Switch to Media when a song starts", switch_hint, v.switch_on_start, A_SWITCH_ON_START);

    // During prayer.
    y = heading(p, x, w, y + 28.0, "During prayer");
    rows(p, x, w, y, &[ROW_HINT, ROW_HINT]);
    y = switch(p, x, w, y, "Pause for the adhan", "Playback stops the moment the adhan begins", v.adhan_pause, A_ADHAN_PAUSE);
    let resume_hint = if v.adhan_pause { "Picks up where it left off once the adhan ends" } else { "Turn on Pause for the adhan to use this" };
    y = switch(p, x, w, y, "Resume afterwards", resume_hint, v.adhan_resume && v.adhan_pause, A_ADHAN_RESUME);

    // Sources: the apps Windows has reported playing.
    y = heading_with_note(p, x, w, y + 28.0, "Sources", "Apps that have played on this PC");
    if v.sources.is_empty() {
        rows(p, x, w, y, &[ROW_HINT]);
        let (r, _) = row(p, x, w, y, "Nothing has played yet", "Apps appear here the first time Windows reports them playing", 0.0, 0.0);
        return r.b();
    }
    let heights: Vec<f32> = v.sources.iter().map(|s| row_h(s.hint)).collect();
    rows(p, x, w, y, &heights);
    for (i, source) in v.sources.iter().enumerate() {
        let (r, control) = row(p, x, w, y, &source.name, source.hint, 44.0, 44.0);
        hover(p, r);
        let t = Rect::new(r.x + 20.0, r.cy() - 14.0, 28.0, 28.0);
        let fill = hex(source.tile);
        p.g.fill_rr(t, 7.0, if source.on { fill } else { fill.lerp(ACTIVE, 0.55) });
        // Dark letters on light tiles, light ones on dark tiles.
        let light = 0.299 * fill.r + 0.587 * fill.g + 0.114 * fill.b > 0.6;
        let ink = if light { BLACK.with_a(0.85) } else { WHITE };
        p.g.text_in(Font::Body, &source.letter.to_string(), t, 13.0, ink, Weight::Semi, Align::Center);
        p.switch(r, control, source.on, Cmd::Media(A_SOURCE + i as u32));
        y = r.b();
    }
    y
}
