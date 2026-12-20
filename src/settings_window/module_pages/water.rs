//! Water: the bottle, the daily goal and the drink reminders.

use super::*;
use crate::modules::water::*;

pub(super) fn page(p: &mut Painter, x: f32, w: f32, y: f32, m: &Model) -> f32 {
    let y = show_row(
        p,
        x,
        w,
        y,
        m,
        ModulePage::Water,
        "Log a drink from the notch and see your week",
        "Off. Its tab and its reminders stay away until you switch it on",
    );
    match m.water {
        Some(wv) => settings(p, x, w, y + 28.0, &wv),
        None => y,
    }
}

fn litres(ml: u32) -> String {
    let l = ml as f32 / 1000.0;
    if (l * 10.0).fract().abs() < 0.01 {
        format!("{l:.1} L")
    } else {
        format!("{l:.2} L")
    }
}

/// The water panel's settings (they used to sit behind a gear in the
/// panel itself, then on Modules).
fn settings(p: &mut Painter, x: f32, w: f32, y: f32, wv: &WaterView) -> f32 {
    let y = heading(p, x, w, y, "Drinks");
    let card = Rect::new(x, y, w, 12.0 + 56.0 * 2.0 + 20.0);
    group(p, card);
    let c = card.inset_xy(20.0, 6.0);
    let seg_w = 340.0f32.min(c.w - 160.0);
    let mut ry = c.y;
    let seg_row = |p: &mut Painter, ry: &mut f32, label: &str, labels: Vec<String>, sel: Option<usize>, cmds: Vec<Cmd>, last: bool| {
        let row = Rect::new(c.x, *ry, c.w, 56.0);
        p.body(label, row, 14.0, col::TEXT, Weight::Regular);
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        p.segmented(Rect::new(row.r() - seg_w, row.cy() - 18.0, seg_w, 36.0), &labels, sel, &cmds);
        if !last {
            p.divider(c.x, c.r(), row.b());
        }
        *ry = row.b();
    };
    seg_row(
        p,
        &mut ry,
        "Bottle",
        BOTTLES.iter().map(|b| if *b >= 1000 { litres(*b) } else { format!("{b} ml") }).collect(),
        BOTTLES.iter().position(|b| *b == wv.bottle),
        (0..BOTTLES.len()).map(|i| Cmd::Water(A_BOTTLE + i as u32)).collect(),
        false,
    );
    seg_row(
        p,
        &mut ry,
        "Daily goal",
        GOALS.iter().map(|g| litres(*g)).collect(),
        GOALS.iter().position(|g| *g == wv.goal),
        (0..GOALS.len()).map(|i| Cmd::Water(A_GOAL + i as u32)).collect(),
        true,
    );
    p.body(
        &format!("Each drink logs about {SIP_ML} ml from your bottle. Refill it once it runs dry."),
        Rect::new(c.x, ry - 4.0, c.w, 18.0),
        12.5,
        T3,
        Weight::Regular,
    );

    let y = heading(p, x, w, card.b() + 28.0, "Reminders");
    let card = Rect::new(x, y, w, 12.0 + 58.0 * 2.0 + 56.0 + 72.0);
    group(p, card);
    let c = card.inset_xy(20.0, 6.0);
    let mut ry = p.switch_row(c.x, c.w, c.y, "Drink reminders", "A nudge with Skip and Drank every so often", wv.reminders, Cmd::Water(A_TOGGLE_REMIND));
    p.divider(c.x, c.r(), ry);
    ry = p.switch_row(c.x, c.w, ry, "Stop reminders after goal is met", "No more nudges once you reach today's goal", wv.stop_at_goal, Cmd::Water(A_STOP_AT_GOAL));
    p.divider(c.x, c.r(), ry);

    // How often: a slider in steps of five minutes.
    let row = Rect::new(c.x, ry, c.w, 72.0);
    p.body("Remind every", Rect::new(row.x, row.y + 10.0, 200.0, 20.0), 14.0, col::TEXT, Weight::Regular);
    let value = if wv.every % 60 == 0 { format!("{} h", wv.every / 60) } else if wv.every > 60 { format!("{} h {} min", wv.every / 60, wv.every % 60) } else { format!("{} min", wv.every) };
    p.g.text_in(Font::Body, &value, Rect::new(row.r() - 120.0, row.y + 10.0, 120.0, 20.0), 14.0, col::TEXT, Weight::Semi, Align::Right);
    let track = Rect::new(row.x + 9.0, row.y + 44.0, row.w - 18.0, 8.0);
    let steps = (EVERY_MAX - EVERY_MIN) / EVERY_STEP;
    let frac = (wv.every - EVERY_MIN) as f32 / (EVERY_MAX - EVERY_MIN) as f32;
    p.slider(track, frac, A_EVERY, steps);
    p.g.text_in(Font::Body, &format!("{EVERY_MIN} min"), Rect::new(row.x, row.b() - 14.0, 80.0, 14.0), 11.5, T3, Weight::Regular, Align::Left);
    p.g.text_in(Font::Body, &format!("{} h", EVERY_MAX / 60), Rect::new(row.r() - 80.0, row.b() - 14.0, 80.0, 14.0), 11.5, T3, Weight::Regular, Align::Right);
    ry = row.b() + 6.0;
    p.divider(c.x, c.r(), ry);

    // Reminder hours: two steppers.
    let row = Rect::new(c.x, ry, c.w, 56.0);
    p.body("Remind between", row, 14.0, col::TEXT, Weight::Regular);
    let mut rest = Rect::new(row.r() - seg_w, row.cy() - 15.0, seg_w, 30.0);
    for (value, down, up) in [(wv.end_h, A_END_DOWN, A_END_UP), (wv.start_h, A_START_DOWN, A_START_UP)] {
        let plus = rest.cut_right(30.0, 6.0);
        let text = rest.cut_right(56.0, 6.0);
        let minus = rest.cut_right(30.0, 18.0);
        for (b, glyph_s, cmd) in [(minus, "\u{E738}", Cmd::Water(down)), (plus, "\u{E710}", Cmd::Water(up))] {
            let hov = p.hovered(b);
            p.g.fill_rr(b, 8.0, WHITE.with_a(if hov { 0.14 } else { 0.08 }));
            p.g.icon(glyph_s, b, 10.0, col::TEXT);
            p.hit(b, cmd);
        }
        p.g.text_in(Font::Body, &format!("{value:02}:00"), text, 14.0, col::TEXT, Weight::Semi, Align::Center);
    }
    card.b()
}
