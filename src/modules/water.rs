//! Water: log what you drink, see the day fill up toward your goal, and
//! get a nudge every so often (the interval is a setting) until the day's
//! goal is reached. Each nudge has its own droplet sound (never the prayer
//! chime) and two answers: Skip, or Drank, which logs a typical drink.
//! Unlike prayer reminders it never escalates, and it waits while a
//! full-screen app is in front. Drinks come out of the bottle; once it is
//! empty the nudge asks for a refill instead.
//!
//! Kept in water.txt: the settings as `key=value` lines and one line per
//! drink, `drink=<days since 1970> <minute of the day> <ml>`, for the last
//! week only.

use crate::gfx::*;
use crate::modules::{Ctx, Glance, Module, Rel, Toast};
use crate::store;
use crate::time::Now;
use crate::ui::Ui;

/// Choices the settings window offers.
pub const BOTTLES: [u32; 4] = [500, 750, 1000, 1500];
pub const GOALS: [u32; 4] = [1500, 2000, 2500, 3000];
/// What one "Drank" logs: an everyday estimate of a drink of water, a few
/// mouthfuls (a single gulp is roughly 20 to 30 ml).
pub const SIP_ML: u32 = 100;
/// The reminder interval's range and step, in minutes.
pub const EVERY_MIN: u32 = 15;
pub const EVERY_MAX: u32 = 120;
pub const EVERY_STEP: u32 = 5;

// Panel actions.
const A_DRINK: u32 = 1;
const A_BOTTLE_DRUNK: u32 = 2;
const A_UNDO: u32 = 3;
const A_LATER: u32 = 4;
const A_CONFIRM_RESET: u32 = 5;
const A_KEEP: u32 = 6;
const A_REFILL: u32 = 7;
const A_SKIP_REFILL: u32 = 8;
// Settings window actions (also panel actions).
pub const A_START_DOWN: u32 = 20;
pub const A_START_UP: u32 = 21;
pub const A_END_DOWN: u32 = 22;
pub const A_END_UP: u32 = 23;
pub const A_TOGGLE_REMIND: u32 = 24;
pub const A_RESET: u32 = 25;
pub const A_STOP_AT_GOAL: u32 = 26;
pub const A_BOTTLE: u32 = 30; // + index into BOTTLES
pub const A_GOAL: u32 = 40; // + index into GOALS
/// + steps of EVERY_STEP above EVERY_MIN: the reminder interval.
pub const A_EVERY: u32 = 100;
const DAYS_KEPT: i64 = 7;
const FILE: &str = "water.txt";

/// What the settings window shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterView {
    pub bottle: u32,
    pub goal: u32,
    /// Minutes between reminders.
    pub every: u32,
    pub start_h: u32,
    pub end_h: u32,
    pub reminders: bool,
    pub stop_at_goal: bool,
    pub confirm_reset: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Drink {
    day: i64,
    minute: u32,
    ml: u32,
}

/// Days since 1970-01-01 for a calendar date.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn today(now: &Now) -> i64 {
    days_from_civil(i64::from(now.year), u32::from(now.month), u32::from(now.day))
}

fn litres(ml: u32) -> String {
    if ml < 1000 {
        format!("{ml} ml")
    } else {
        let text = format!("{:.2}", ml as f32 / 1000.0);
        format!("{} L", text.trim_end_matches('0').trim_end_matches('.'))
    }
}

pub struct Water {
    bottle: u32,
    goal: u32,
    /// Minutes between reminders.
    every: u32,
    /// What is left in the bottle, in ml.
    in_bottle: u32,
    start_h: u32,
    end_h: u32,
    reminders: bool,
    /// No more reminders once the day's goal is met.
    stop_at_goal: bool,
    drinks: Vec<Drink>,
    /// No nudge before this minute of `quiet_day`.
    quiet_until: (i64, u32),
    confirm_reset: bool,
}

impl Default for Water {
    fn default() -> Water {
        Water { bottle: 750, goal: 2000, every: 45, in_bottle: 750, start_h: 8, end_h: 22, reminders: true, stop_at_goal: true, drinks: Vec::new(), quiet_until: (0, 0), confirm_reset: false }
    }
}

impl Water {
    pub fn load() -> Water {
        Water::from_text(&store::read(FILE))
    }

    fn from_text(text: &str) -> Water {
        let mut water = Water::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let number = value.trim().parse::<u32>().ok();
            match (key.trim(), number) {
                ("bottle", Some(v)) if BOTTLES.contains(&v) => water.bottle = v,
                ("goal", Some(v)) if GOALS.contains(&v) => water.goal = v,
                ("every", Some(v)) if (EVERY_MIN..=EVERY_MAX).contains(&v) => water.every = v - v % EVERY_STEP,
                ("in_bottle", Some(v)) => water.in_bottle = v,
                ("start", Some(v)) if v < 24 => water.start_h = v,
                ("end", Some(v)) if v <= 24 => water.end_h = v,
                ("reminders", Some(v)) => water.reminders = v != 0,
                ("stop_at_goal", Some(v)) => water.stop_at_goal = v != 0,
                ("drink", _) => {
                    let parts: Vec<i64> = value.split_whitespace().filter_map(|p| p.parse().ok()).collect();
                    if let [day, minute, ml] = parts[..] {
                        if (0..1440).contains(&minute) && (1..=5000).contains(&ml) {
                            water.drinks.push(Drink { day, minute: minute as u32, ml: ml as u32 });
                        }
                    }
                }
                _ => {}
            }
        }
        if water.end_h <= water.start_h {
            water.end_h = (water.start_h + 1).min(24);
        }
        if !text.contains("in_bottle=") {
            water.in_bottle = water.bottle;
        }
        water.in_bottle = water.in_bottle.min(water.bottle);
        water
    }

    fn to_text(&self) -> String {
        let mut text = format!(
            "bottle={}\ngoal={}\nevery={}\nin_bottle={}\nstart={}\nend={}\nreminders={}\nstop_at_goal={}\n",
            self.bottle,
            self.goal,
            self.every,
            self.in_bottle,
            self.start_h,
            self.end_h,
            u8::from(self.reminders),
            u8::from(self.stop_at_goal)
        );
        for d in &self.drinks {
            text += &format!("drink={} {} {}\n", d.day, d.minute, d.ml);
        }
        text
    }

    fn save(&self) {
        store::write(FILE, &self.to_text());
    }

    pub fn view(&self) -> WaterView {
        WaterView {
            bottle: self.bottle,
            goal: self.goal,
            every: self.every,
            start_h: self.start_h,
            end_h: self.end_h,
            reminders: self.reminders,
            stop_at_goal: self.stop_at_goal,
            confirm_reset: self.confirm_reset,
        }
    }

    /// How much of today's goal has been drunk, 0..1.
    pub fn share_today(&self, now: &Now) -> f32 {
        (self.total_on(today(now)) as f32 / self.goal.max(1) as f32).clamp(0.0, 1.0)
    }

    fn total_on(&self, day: i64) -> u32 {
        self.drinks.iter().filter(|d| d.day == day).map(|d| d.ml).sum()
    }

    fn drink(&mut self, ml: u32, now: &Now) {
        let day = today(now);
        self.drinks.retain(|d| day - d.day < DAYS_KEPT);
        self.drinks.push(Drink { day, minute: now.minutes_into_day(), ml });
        self.in_bottle = self.in_bottle.saturating_sub(ml);
        self.quiet_until = (day, now.minutes_into_day() + self.every);
    }

    fn undo(&mut self, now: &Now) {
        let day = today(now);
        if let Some(at) = self.drinks.iter().rposition(|d| d.day == day) {
            let ml = self.drinks.remove(at).ml;
            self.in_bottle = (self.in_bottle + ml).min(self.bottle);
        }
    }

    /// Too little left in the bottle for another drink.
    fn bottle_empty(&self) -> bool {
        self.in_bottle < SIP_ML
    }

    /// How much should be drunk by `minute`: the goal spread evenly over
    /// the waking hours.
    fn due_by(&self, minute: u32) -> u32 {
        let (start, end) = (self.start_h * 60, self.end_h * 60);
        if minute <= start {
            return 0;
        }
        let part = (minute.min(end) - start) as f32 / (end - start).max(1) as f32;
        (self.goal as f32 * part) as u32
    }

    /// Time for a nudge: reminders on, inside the waking hours, the goal
    /// not reached yet (unless they should carry on past it), and the
    /// interval passed since the last drink or nudge.
    fn wants_nudge(&self, now: &Now) -> bool {
        let (day, minute) = (today(now), now.minutes_into_day());
        let awake = (self.start_h * 60..self.end_h * 60).contains(&minute);
        let quiet = self.quiet_until.0 == day && minute < self.quiet_until.1;
        let reached = self.stop_at_goal && self.total_on(day) >= self.goal;
        self.reminders && awake && !quiet && !reached
    }

    /// The nudge: Skip on the left, the answer in blue on the right. With
    /// the bottle empty it asks for a refill instead.
    fn nudge(&self, now: &Now) -> Toast {
        let (day, minute) = (today(now), now.minutes_into_day());
        let drunk = self.total_on(day);
        let toast = if self.bottle_empty() {
            Toast::new("water", glyph::DROP, col::BLUE, "Time to refill your bottle", format!("Your {} bottle is empty", litres(self.bottle)))
                .action("Skip", A_SKIP_REFILL)
                .action("Refilled", A_REFILL)
        } else {
            let behind = self.due_by(minute).saturating_sub(drunk);
            let sub = if drunk >= self.goal {
                format!("Goal met, {} so far today", litres(drunk))
            } else if behind >= SIP_ML {
                format!("{} behind your pace", litres(behind))
            } else {
                format!("{} to go today", litres(self.goal - drunk))
            };
            Toast::new("water", glyph::DROP, col::BLUE, "Time for some water", sub).action("Skip", A_LATER).action("Drank", A_DRINK)
        };
        toast.primary(1).secs(12.0).water_cue()
    }

    fn adjust_hours(&mut self, id: u32) {
        match id {
            A_START_DOWN => self.start_h = self.start_h.saturating_sub(1),
            A_START_UP if self.start_h + 1 < self.end_h => self.start_h += 1,
            A_END_DOWN if self.end_h > self.start_h + 1 => self.end_h -= 1,
            A_END_UP => self.end_h = (self.end_h + 1).min(24),
            _ => {}
        }
    }

    /// Where today stands against the goal and the pace, for the line
    /// under the big figure and for the bottle's pace mark.
    fn standing(&self, day: i64, minute: u32) -> Standing {
        let mut drinks: Vec<&Drink> = self.drinks.iter().filter(|d| d.day == day).collect();
        drinks.sort_by_key(|d| d.minute);
        let total: u32 = drinks.iter().map(|d| d.ml).sum();
        if total >= self.goal {
            let mut running = 0;
            let reached = drinks.iter().find(|d| {
                running += d.ml;
                running >= self.goal
            });
            return Standing::Reached { at: reached.map_or(minute, |d| d.minute), drinks: drinks.len() };
        }
        let due = self.due_by(minute);
        if due > 0 && total + SIP_ML <= due {
            return Standing::Behind { by: due - total, last: drinks.last().map(|d| d.minute) };
        }
        Standing::OnPace { ahead: total.saturating_sub(due), left: self.goal - total }
    }

    /// Totals for the seven days ending `day`, oldest first.
    fn week(&self, day: i64) -> [u32; 7] {
        let mut totals = [0; 7];
        for (k, total) in totals.iter_mut().enumerate() {
            *total = self.total_on(day - 6 + k as i64);
        }
        totals
    }

    /// The average of the days in the week that have anything logged.
    fn week_average(&self, day: i64) -> Option<u32> {
        let logged: Vec<u32> = self.week(day).into_iter().filter(|&t| t > 0).collect();
        (!logged.is_empty()).then(|| logged.iter().sum::<u32>() / logged.len() as u32)
    }

    /// A bottle filled to `drunk` of the goal, with quarter marks and, while
    /// the day is still running, a dashed line where the pace says it
    /// should be by now.
    fn draw_bottle(&self, ui: &mut Ui, r: Rect, drunk: u32, pace: Option<u32>) {
        // Drawn in a 68 x 148 box, scaled to fit `r`.
        let k = (r.w / 68.0).min(r.h / 148.0);
        let ox = r.x + (r.w - 68.0 * k) / 2.0;
        let oy = r.y + (r.h - 148.0 * k) / 2.0;
        let p = |x: f32, y: f32| (ox + x * k, oy + y * k);
        let (top, bottom) = (30.0, 144.0);
        let level = |ml: u32| bottom - (ml as f32 / self.goal.max(1) as f32).min(1.0) * (bottom - top);

        // Cap and neck.
        let cap = Rect::new(p(24.0, 2.0).0, p(24.0, 2.0).1, 20.0 * k, 12.0 * k);
        ui.fill_rr(cap, 3.5 * k, hex(0x2E3531));
        ui.fill_rect(Rect::new(cap.x, oy + 11.0 * k, cap.w, 2.0 * k), hex(0x000000).with_a(0.35));
        ui.fill_rect(Rect::new(p(26.0, 14.0).0, p(26.0, 14.0).1, 16.0 * k, 9.0 * k), hex(0x141A17));

        // The body: straight sides, rounded shoulders and base.
        let mid = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let line = |a: (f32, f32), b: (f32, f32)| (mid(a, b), b);
        let body = ui.quad_path(
            p(26.0, 22.0),
            &[
                line(p(26.0, 22.0), p(42.0, 22.0)),
                (p(42.0, 27.5), p(52.0, 29.75)),
                (p(62.0, 31.0), p(62.0, 42.0)),
                line(p(62.0, 42.0), p(62.0, 132.0)),
                (p(62.0, 144.0), p(50.0, 144.0)),
                line(p(50.0, 144.0), p(18.0, 144.0)),
                (p(6.0, 144.0), p(6.0, 132.0)),
                line(p(6.0, 132.0), p(6.0, 42.0)),
                (p(6.0, 31.0), p(16.0, 29.75)),
                (p(26.0, 27.5), p(26.0, 22.0)),
            ],
            true,
        );
        let Some(body) = body else { return };
        ui.fill_geometry(&body, hex(0x0C1210));
        ui.push_layer(Some(&body), 1.0);
        let y = level(drunk);
        if drunk > 0 {
            let water = Rect::new(ox, oy + y * k, 68.0 * k, (150.0 - y) * k);
            ui.fill_rr_gradient(water, 0.0, (water.x, water.y), (water.x, water.b()), hex(0x4DB3F7), hex(0x1D6FB3));
            // The bright surface.
            ui.fill_rect(Rect::new(ox, oy + y * k, 68.0 * k, 1.5 * k), hex(0x9BE0F7).with_a(0.9));
        }
        // Glass: a soft sheen down the left side.
        ui.fill_rr(Rect::new(p(11.0, 44.0).0, p(11.0, 44.0).1, 3.0 * k, 80.0 * k), 1.5 * k, col::TEXT.with_a(0.10));
        for q in 1..4 {
            let ty = oy + level(self.goal * q / 4) * k;
            ui.line(ox + 52.0 * k, ty, ox + 58.0 * k, ty, col::TEXT.with_a(0.22), 1.0);
        }
        if let Some(pace) = pace {
            let py = oy + level(pace) * k;
            let (mut x, end) = (ox + 6.0 * k, ox + 62.0 * k);
            while x < end {
                ui.line(x, py, (x + 3.0 * k).min(end), py, col::TEXT.with_a(0.75), 1.25);
                x += 6.0 * k;
            }
        }
        ui.pop_layer();
        ui.stroke_geometry(&body, col::TEXT.with_a(0.16), 1.0);
    }

    /// The last seven days as bars, today in blue, with the goal dashed.
    fn draw_week(&self, ui: &mut Ui, r: Rect, day: i64) {
        const LETTERS: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
        let mut area = r;
        let head = area.cut_top(16.0, 0.0);
        ui.text("This week", head, 12.0, col::FAINT, Weight::Regular, Align::Left);
        if let Some(avg) = self.week_average(day) {
            ui.text(&format!("avg {:.1} L", avg as f32 / 1000.0), head, 12.0, col::DIM, Weight::Medium, Align::Right);
        }
        let labels = area.cut_bottom(14.0, 6.0);
        let bars = Rect::new(area.x, area.b() - 84.0_f32.min(area.h), area.w, 84.0_f32.min(area.h));
        let totals = self.week(day);
        let top = (self.goal as f32 * 1.25).max(totals.iter().copied().max().unwrap_or(0) as f32);
        let height = |ml: u32| bars.h * (ml as f32 / top).min(1.0);
        let label_slots = labels.columns(7, 0.0);
        // Spread the bars edge to edge, like the letters beneath them.
        let step = (bars.w - 10.0) / 6.0;
        for (i, &total) in totals.iter().enumerate() {
            let x = bars.x + step * i as f32;
            let today = i == 6;
            let fill = if today {
                col::BLUE
            } else if total >= self.goal {
                hex(0x5E6A62)
            } else {
                hex(0x323A35)
            };
            let h = height(total).max(4.0);
            ui.fill_rr(Rect::new(x, bars.b() - h, 10.0, h), 3.0, fill);
            // 1970-01-01 was a Thursday.
            let weekday = (day - 6 + i as i64 + 3).rem_euclid(7) as usize;
            let (ink, weight) = if today { (col::TEXT, Weight::Medium) } else { (col::FAINT, Weight::Regular) };
            let cell = Rect::new(x - 4.0, label_slots[i].y, 18.0, label_slots[i].h);
            ui.text(LETTERS[weekday], cell, 11.0, ink, weight, Align::Center);
        }
        // The goal, dashed across the bars.
        let gy = bars.b() - height(self.goal);
        let mut x = bars.x;
        while x < bars.r() {
            ui.line(x, gy, (x + 3.0).min(bars.r()), gy, col::TEXT.with_a(0.22), 1.0);
            x += 6.0;
        }
    }

    /// A button with an icon, a label and an optional quieter suffix.
    fn add_button(ui: &mut Ui, r: Rect, icon: &str, label: &str, suffix: &str, id: u32, primary: bool) {
        let hover = ui.hovered(r);
        let (fill, ink) = if primary {
            (if hover { col::BLUE.lerp(col::TEXT, 0.15) } else { col::BLUE }, hex(0x03121D))
        } else {
            (if hover { col::BTN_HOVER } else { col::TEXT.with_a(0.07) }, col::TEXT)
        };
        ui.fill_rr(r, 10.0, fill);
        if !primary {
            ui.stroke_rr(r.inset(0.5), 10.0, col::HAIRLINE, 1.0);
        }
        let lw = ui.measure(label, 13.5, Weight::Medium);
        let sw = if suffix.is_empty() { 0.0 } else { ui.measure(suffix, 13.5, Weight::Regular) + 5.0 };
        let content = 16.0 + 6.0 + lw + sw;
        let mut x = r.x + (r.w - content) / 2.0;
        ui.icon(icon, Rect::new(x, r.y, 16.0, r.h), 12.0, ink);
        x += 22.0;
        ui.text(label, Rect::new(x, r.y, lw + 2.0, r.h), 13.5, ink, Weight::Medium, Align::Left);
        if !suffix.is_empty() {
            let quiet = if primary { ink.with_a(0.7) } else { col::FAINT };
            ui.text(suffix, Rect::new(x + lw + 5.0, r.y, sw + 2.0, r.h), 13.5, quiet, Weight::Regular, Align::Left);
        }
        ui.hit(r, id);
    }

    /// Width `add_button` wants for its content.
    fn add_button_w(ui: &mut Ui, label: &str, suffix: &str) -> f32 {
        let sw = if suffix.is_empty() { 0.0 } else { ui.measure(suffix, 13.5, Weight::Regular) + 5.0 };
        14.0 + 16.0 + 6.0 + ui.measure(label, 13.5, Weight::Medium) + sw + 14.0
    }
}

/// Today against the goal and the pace.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Standing {
    /// Ahead of the pace by `ahead` (0: right on it), `left` still to go.
    OnPace { ahead: u32, left: u32 },
    /// Behind the pace by at least a drink; `last` is the latest drink's minute.
    Behind { by: u32, last: Option<u32> },
    /// The goal was crossed at minute `at`, after `drinks` drinks.
    Reached { at: u32, drinks: usize },
}

fn clock_at(minute: u32) -> String {
    crate::time::clock(minute / 60, minute % 60)
}

impl Module for Water {
    fn title(&self) -> &'static str {
        "Water"
    }

    fn icon(&self) -> &'static str {
        glyph::DROP
    }

    fn accent(&self) -> Color {
        col::BLUE
    }

    fn glance(&self) -> Option<Glance> {
        Some(Glance::Ring(self.share_today(&Now::get())))
    }

    fn as_water(&mut self) -> Option<&mut Water> {
        Some(self)
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        let (day, minute) = (today(&ctx.now), ctx.now.minutes_into_day());
        // Water is never worth interrupting a game or a film for.
        if ctx.hidden {
            return;
        }
        if !self.wants_nudge(&ctx.now) {
            return;
        }
        // Left unanswered, the next one simply comes an interval later.
        self.quiet_until = (day, minute + self.every);
        ctx.toast(self.nudge(&ctx.now));
    }

    fn size(&self) -> (f32, f32) {
        (560.0, 160.0)
    }

    fn draw(&mut self, ui: &mut Ui, r: Rect) {
        let now = Now::get();
        let (day, minute) = (today(&now), now.minutes_into_day());
        let drunk = self.total_on(day);
        let standing = self.standing(day, minute);
        let mut area = r.inset_xy(0.0, (r.h - 148.0).max(0.0) / 2.0);

        let pace = match standing {
            Standing::Reached { .. } => None,
            _ => Some(self.due_by(minute)).filter(|&due| due > 0),
        };
        let bottle = area.cut_left(68.0, 20.0);
        self.draw_bottle(ui, bottle, drunk, pace);
        let mut week = area.cut_right(156.0, 20.0);
        ui.line(week.x + 0.5, week.y, week.x + 0.5, week.b(), col::HAIRLINE, 1.0);
        week.cut_left(20.0, 0.0);
        self.draw_week(ui, week, day);

        if self.confirm_reset {
            ui.heading("Clear today's log?", Rect::new(area.x, area.y + 4.0, area.w, 26.0), 18.0, col::TEXT, Align::Left);
            ui.text("Your settings and earlier days stay.", Rect::new(area.x, area.y + 32.0, area.w, 18.0), 12.5, col::DIM, Weight::Regular, Align::Left);
            let row = Rect::new(area.x, area.b() - 36.0, area.w.min(240.0), 36.0).columns(2, 8.0);
            ui.button_accent(row[0], "Clear", A_CONFIRM_RESET, col::RED);
            ui.button(row[1], "Keep", A_KEEP);
            return;
        }

        // One clear figure, and the goal beside it on the same baseline.
        let big = litres(drunk);
        let big_w = ui.measure_in(Font::Heading, &big, 44.0, Weight::Medium);
        let line = Rect::new(area.x - 2.0, area.y, big_w + 6.0, 52.0);
        ui.text_in(Font::Heading, &big, line, 44.0, col::TEXT, Weight::Medium, Align::Left);
        // Both lines are centred, so lift the small one by the difference
        // in where their baselines fall.
        let goal = format!("of {}", litres(self.goal));
        let drop = 0.36 * (44.0 - 15.0);
        ui.text(&goal, Rect::new(line.r() + 4.0, line.y + drop, 120.0, line.h), 15.0, col::FAINT, Weight::Regular, Align::Left);

        // Where the day stands.
        let (dot, lead, rest) = match standing {
            Standing::Reached { at, drinks } => {
                (col::GREEN, format!("Goal reached at {}", clock_at(at)), format!("{drinks} {}", if drinks == 1 { "drink" } else { "drinks" }))
            }
            Standing::Behind { by, last } => {
                let rest = last.map_or("nothing yet today".to_owned(), |m| format!("last drink {}", clock_at(m)));
                (col::YELLOW, format!("{} behind pace", litres(by)), rest)
            }
            Standing::OnPace { ahead, left } if ahead >= 10 => (col::BLUE, format!("{} ahead of pace", litres(ahead)), format!("{} to go", litres(left))),
            Standing::OnPace { left, .. } => (col::BLUE, "On pace".to_owned(), format!("{} to go", litres(left))),
        };
        let stat = Rect::new(area.x, line.b() + 4.0, area.w, 18.0);
        ui.circle(stat.x + 3.0, stat.cy(), 3.0, dot);
        let mut x = stat.x + 12.0;
        let lead_w = ui.measure(&lead, 13.0, Weight::Regular);
        ui.text(&lead, Rect::new(x, stat.y, lead_w + 2.0, stat.h), 13.0, col::DIM, Weight::Regular, Align::Left);
        x += lead_w + 7.0;
        ui.text("·", Rect::new(x, stat.y, 6.0, stat.h), 13.0, col::FAINT, Weight::Regular, Align::Center);
        x += 13.0;
        ui.text(&rest, Rect::new(x, stat.y, (stat.r() - x).max(0.0), stat.h), 13.0, col::FAINT, Weight::Regular, Align::Left);

        // Log a drink; what is left in the bottle beside it, or a refill
        // once it is empty.
        let mut row = Rect::new(area.x, area.b() - 36.0, area.w, 36.0);
        let sip = litres(SIP_ML);
        let sip_w = Self::add_button_w(ui, &sip, "");
        Self::add_button(ui, row.cut_left(sip_w, 8.0), glyph::ADD, &sip, "", A_DRINK, true);
        if self.bottle_empty() {
            let size = litres(self.bottle);
            let w = Self::add_button_w(ui, "Refill", &size);
            Self::add_button(ui, row.cut_left(w, 8.0), glyph::REFILL, "Refill", &size, A_REFILL, false);
        } else {
            let left = litres(self.in_bottle);
            let w = Self::add_button_w(ui, "Bottle", &left);
            Self::add_button(ui, row.cut_left(w, 8.0), glyph::ADD, "Bottle", &left, A_BOTTLE_DRUNK, false);
        }
        let undo = row.cut_left(36.0, 0.0);
        let hover = ui.hovered(undo);
        ui.fill_rr(undo, 10.0, if hover { col::BTN_HOVER } else { col::TEXT.with_a(0.04) });
        ui.stroke_rr(undo.inset(0.5), 10.0, col::HAIRLINE, 1.0);
        ui.icon(glyph::UNDO, undo, 13.0, col::DIM);
        ui.hit_tip(undo, A_UNDO, "Undo the last drink");
    }

    fn action(&mut self, id: u32, _rel: Rel, ctx: &mut Ctx) {
        let now = &ctx.now;
        match id {
            A_DRINK => self.drink(SIP_ML, now),
            // The rest of the bottle in one go.
            A_BOTTLE_DRUNK => self.drink(self.in_bottle.max(1), now),
            A_UNDO => self.undo(now),
            // Skip: wait a whole interval again.
            A_LATER | A_SKIP_REFILL => self.quiet_until = (today(now), now.minutes_into_day() + self.every),
            A_REFILL => {
                self.in_bottle = self.bottle;
                self.save();
            }
            A_RESET => self.confirm_reset = true,
            A_KEEP => self.confirm_reset = false,
            A_CONFIRM_RESET => {
                let day = today(now);
                self.drinks.retain(|d| d.day != day);
                self.confirm_reset = false;
                self.save();
            }
            A_TOGGLE_REMIND => {
                self.reminders = !self.reminders;
                self.save();
            }
            A_STOP_AT_GOAL => {
                self.stop_at_goal = !self.stop_at_goal;
                self.save();
            }
            A_START_DOWN..=A_END_UP => {
                self.adjust_hours(id);
                self.save();
            }
            _ => {
                let pick = |first: u32, options: &[u32]| options.get(id.checked_sub(first)? as usize).copied();
                if let Some(v) = pick(A_BOTTLE, &BOTTLES).filter(|_| id < A_GOAL) {
                    // A new bottle starts full.
                    self.bottle = v;
                    self.in_bottle = v;
                } else if let Some(v) = pick(A_GOAL, &GOALS).filter(|_| id < A_EVERY) {
                    self.goal = v;
                } else if let Some(step) = id.checked_sub(A_EVERY).filter(|s| EVERY_MIN + s * EVERY_STEP <= EVERY_MAX) {
                    self.every = EVERY_MIN + step * EVERY_STEP;
                } else {
                    return;
                }
                self.save();
            }
        }
        if matches!(id, A_DRINK | A_BOTTLE_DRUNK | A_UNDO | A_LATER | A_SKIP_REFILL) {
            self.save();
        }
    }

    fn debug_state(&self) -> String {
        format!("goal {} ml, every {} min, {} ml in the bottle, {} drinks logged, reminders {}", self.goal, self.every, self.in_bottle, self.drinks.len(), if self.reminders { "on" } else { "off" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: u16, min: u16) -> Now {
        Now { year: 2026, month: 12, day: 15, weekday: 2, hour, min, sec: 0, unix: 0.0 }
    }

    #[test]
    fn nudges_come_every_interval_until_the_goal() {
        let mut water = Water::default(); // every 45 min
        assert!(water.wants_nudge(&at(12, 0)));
        water.quiet_until = (today(&at(12, 0)), 12 * 60 + water.every);
        assert!(!water.wants_nudge(&at(12, 44)));
        assert!(water.wants_nudge(&at(12, 45)));
        water.drinks.push(Drink { day: today(&at(12, 0)), minute: 600, ml: 2000 });
        assert!(!water.wants_nudge(&at(14, 0)), "goal reached");
        water.stop_at_goal = false;
        assert!(water.wants_nudge(&at(14, 0)), "carries on past the goal when asked");
        let back = Water::from_text(&water.to_text());
        assert!(!back.stop_at_goal);
        assert!(Water::default().stop_at_goal);
    }

    #[test]
    fn the_nudge_offers_skip_then_drank_in_blue() {
        let toast = Water::default().nudge(&at(15, 0));
        assert!(toast.chime && toast.water_cue);
        let labels: Vec<&str> = toast.actions.iter().map(|a| a.0.as_str()).collect();
        assert_eq!(labels, ["Skip", "Drank"]);
        assert_eq!(toast.primary, 1);
    }

    #[test]
    fn drinks_empty_the_bottle_and_a_refill_fills_it() {
        let mut water = Water::default(); // a 750 ml bottle
        let noon = at(12, 0);
        for _ in 0..7 {
            water.drink(SIP_ML, &noon);
        }
        assert_eq!(water.in_bottle, 50);
        assert!(water.bottle_empty());
        let toast = water.nudge(&noon);
        assert_eq!(toast.title, "Time to refill your bottle");
        assert_eq!(toast.actions[1].0, "Refilled");
        water.undo(&noon);
        assert_eq!(water.in_bottle, 150);
        water.in_bottle = water.bottle;
        assert!(!water.bottle_empty());
    }

    #[test]
    fn civil_days_match_known_dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(2026, 12, 15) - days_from_civil(2026, 12, 14), 1);
    }

    #[test]
    fn settings_and_log_round_trip() {
        let mut water = Water::default();
        water.goal = 2500;
        water.every = 30;
        water.in_bottle = 400;
        water.reminders = false;
        water.drinks.push(Drink { day: 20_000, minute: 600, ml: 250 });
        let back = Water::from_text(&water.to_text());
        assert_eq!(back.goal, 2500);
        assert_eq!(back.every, 30);
        assert_eq!(back.in_bottle, 400);
        assert!(!back.reminders);
        assert_eq!(back.drinks, water.drinks);
    }

    #[test]
    fn bad_values_fall_back_to_defaults() {
        let water = Water::from_text("goal=17\nevery=3\nstart=12\nend=9\ndrink=1 2\ndrink=1 9999 250\n");
        assert_eq!(water.goal, 2000);
        assert_eq!(water.every, 45);
        assert_eq!(water.in_bottle, water.bottle, "a bottle starts full");
        assert!(water.end_h > water.start_h);
        assert!(water.drinks.is_empty());
    }

    #[test]
    fn pace_spreads_the_goal_over_waking_hours() {
        let water = Water::default(); // 2000 ml, 08:00 to 22:00
        assert_eq!(water.due_by(7 * 60), 0);
        assert_eq!(water.due_by(15 * 60), 1000);
        assert_eq!(water.due_by(23 * 60), 2000);
    }

    #[test]
    fn nudges_only_while_awake_and_not_just_after_a_drink() {
        let mut water = Water::default();
        assert!(!water.wants_nudge(&at(7, 30)));
        assert!(water.wants_nudge(&at(12, 0)));
        let noon = at(12, 0);
        water.drink(900, &noon);
        // Just drank: quiet for a while, and no longer behind anyway.
        assert!(!water.wants_nudge(&at(12, 10)));
        water.reminders = false;
        assert!(!water.wants_nudge(&at(20, 0)));
    }

    #[test]
    fn standing_reads_ahead_behind_and_reached() {
        let day = today(&at(14, 32));
        let mut water = Water::default(); // 2000 ml, 08:00 to 22:00
        water.drinks.push(Drink { day, minute: 9 * 60, ml: 750 });
        water.drinks.push(Drink { day, minute: 13 * 60, ml: 500 });
        // 14:32: the pace asks for 933 ml, 1250 ml drunk.
        assert_eq!(water.standing(day, 14 * 60 + 32), Standing::OnPace { ahead: 317, left: 750 });

        let mut behind = Water::default();
        behind.drinks.push(Drink { day, minute: 12 * 60 + 40, ml: 900 });
        // 18:10: the pace asks for 1452 ml.
        assert_eq!(behind.standing(day, 18 * 60 + 10), Standing::Behind { by: 552, last: Some(12 * 60 + 40) });
        assert_eq!(Water::default().standing(day, 12 * 60), Standing::Behind { by: 571, last: None });

        behind.drinks.push(Drink { day, minute: 19 * 60 + 40, ml: 1200 });
        behind.drinks.push(Drink { day, minute: 20 * 60, ml: 250 });
        assert_eq!(behind.standing(day, 21 * 60 + 5), Standing::Reached { at: 19 * 60 + 40, drinks: 3 });
    }

    #[test]
    fn before_the_day_starts_nothing_is_behind() {
        let day = today(&at(7, 0));
        assert_eq!(Water::default().standing(day, 7 * 60), Standing::OnPace { ahead: 0, left: 2000 });
    }

    #[test]
    fn the_week_runs_oldest_to_today_and_averages_logged_days() {
        let day = today(&at(12, 0));
        let mut water = Water::default();
        water.drinks.push(Drink { day: day - 6, minute: 600, ml: 1800 });
        water.drinks.push(Drink { day: day - 1, minute: 600, ml: 2200 });
        water.drinks.push(Drink { day, minute: 600, ml: 500 });
        water.drinks.push(Drink { day, minute: 700, ml: 500 });
        assert_eq!(water.week(day), [1800, 0, 0, 0, 0, 2200, 1000]);
        assert_eq!(water.week_average(day), Some(1666));
        assert_eq!(Water::default().week_average(day), None);
    }

    #[test]
    fn litres_read_naturally() {
        assert_eq!(litres(250), "250 ml");
        assert_eq!(litres(1000), "1 L");
        assert_eq!(litres(1250), "1.25 L");
        assert_eq!(litres(1500), "1.5 L");
    }
}
