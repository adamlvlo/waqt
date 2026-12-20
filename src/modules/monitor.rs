//! Performance: how busy the processor is and how much memory is in use,
//! with the last few minutes of each as a small graph. Off until switched
//! on in Settings > Modules.
//!
//! Waqt measures only while the notch is open on this panel, so the graph
//! has gaps for the time it was closed. The one exception is the busy
//! processor alert: while it is on, the processor keeps being measured in
//! the background so a whole busy minute can be noticed.

use std::collections::VecDeque;
use std::time::Instant;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

use crate::gfx::*;
use crate::modules::{Ctx, Glance, Module, Rel, Toast};
use crate::store;
use crate::store::{PillModule, PillReading};
use crate::ui::Ui;

const FILE: &str = "performance.txt";
pub const CPU_GLYPH: &str = "\u{E9D9}";
pub const RAM_GLYPH: &str = "\u{E964}";
/// Seconds of history the Pill's line shows.
pub const GLANCE: usize = 16;

/// How much the graphs show, in seconds: 1, 5 or 15 minutes.
pub const HISTORIES: [u32; 3] = [60, 300, 900];
/// Busy processor alert limits, in percent.
pub const LIMITS: [u8; 3] = [80, 90, 95];
/// Seconds above the limit before the alert speaks.
const BUSY_FOR: u32 = 60;
/// Bars each graph draws, whatever the history length.
const BARS: usize = 60;
/// Samples kept: the longest history, one a second.
const KEEP: usize = 900;

// Settings actions (Cmd::Performance in the settings window).
pub const A_CPU: u32 = 1;
pub const A_RAM: u32 = 2;
pub const A_ALERT: u32 = 3;
/// + index into HISTORIES.
pub const A_HISTORY: u32 = 10;
/// + index into LIMITS.
pub const A_LIMIT: u32 = 20;

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// (idle, kernel, user) processor time since boot, all cores.
fn system_times() -> Option<(u64, u64, u64)> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    Some((ticks(idle), ticks(kernel), ticks(user)))
}

/// Share of time busy between two readings. Kernel time includes idle.
fn busy_between(before: (u64, u64, u64), after: (u64, u64, u64)) -> Option<f32> {
    let idle = after.0.checked_sub(before.0)?;
    let total = after.1.checked_sub(before.1)? + after.2.checked_sub(before.2)?;
    (total > 0).then(|| (1.0 - idle as f32 / total as f32).clamp(0.0, 1.0))
}

/// (bytes in use, bytes installed).
fn memory() -> Option<(u64, u64)> {
    let mut status = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some((status.ullTotalPhys - status.ullAvailPhys, status.ullTotalPhys))
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

/// What the Performance settings page shows and changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerfView {
    pub cpu: bool,
    pub ram: bool,
    /// Seconds of history, one of HISTORIES.
    pub history: u32,
    pub alert: bool,
    /// Percent, one of LIMITS.
    pub limit: u8,
}

impl Default for PerfView {
    fn default() -> PerfView {
        PerfView { cpu: true, ram: true, history: 60, alert: false, limit: 90 }
    }
}

impl PerfView {
    fn from_text(text: &str) -> PerfView {
        let map = store::parse_kv(text);
        let mut v = PerfView::default();
        let flag = |key: &str, default: bool| map.get(key).map_or(default, |s| s == "1");
        v.cpu = flag("cpu", v.cpu);
        v.ram = flag("memory", v.ram);
        v.alert = flag("alert", v.alert);
        if let Some(h) = map.get("history").and_then(|s| s.parse().ok()).filter(|h| HISTORIES.contains(h)) {
            v.history = h;
        }
        if let Some(l) = map.get("alert_limit").and_then(|s| s.parse().ok()).filter(|l| LIMITS.contains(l)) {
            v.limit = l;
        }
        // At least one graph stays.
        if !v.cpu && !v.ram {
            v.cpu = true;
        }
        v
    }

    fn to_text(self) -> String {
        format!(
            "cpu={}\nmemory={}\nhistory={}\nalert={}\nalert_limit={}\n",
            u8::from(self.cpu),
            u8::from(self.ram),
            self.history,
            u8::from(self.alert),
            self.limit
        )
    }

    /// Apply a settings action. False if it changed nothing.
    fn apply(&mut self, id: u32) -> bool {
        let before = *self;
        match id {
            // The last graph left cannot be switched off.
            A_CPU if !(self.cpu && !self.ram) => self.cpu = !self.cpu,
            A_RAM if !(self.ram && !self.cpu) => self.ram = !self.ram,
            A_ALERT => self.alert = !self.alert,
            _ => {
                if let Some(&h) = id.checked_sub(A_HISTORY).and_then(|i| HISTORIES.get(i as usize)) {
                    self.history = h;
                } else if let Some(&l) = id.checked_sub(A_LIMIT).and_then(|i| LIMITS.get(i as usize)) {
                    self.limit = l;
                }
            }
        }
        *self != before
    }
}

pub struct Monitor {
    settings: PerfView,
    last_times: Option<(u64, u64, u64)>,
    last_sample: Option<Instant>,
    /// One entry a second, newest last; None where nothing was measured.
    cpu: VecDeque<Option<f32>>,
    ram: VecDeque<Option<f32>>,
    ram_bytes: (u64, u64),
    /// Which reading the Pill follows, from settings on each tick.
    pill: PillReading,
    /// Seconds in a row the processor has been above the alert limit.
    busy_run: u32,
    /// The alert has spoken for this busy spell.
    alerted: bool,
}

impl Monitor {
    pub fn new() -> Monitor {
        Monitor {
            settings: PerfView::from_text(&store::read(FILE)),
            last_times: None,
            last_sample: None,
            cpu: VecDeque::new(),
            ram: VecDeque::new(),
            ram_bytes: (0, 0),
            pill: PillReading::Processor,
            busy_run: 0,
            alerted: false,
        }
    }

    pub fn view(&self) -> PerfView {
        self.settings
    }

    fn forget(&mut self) {
        self.cpu.clear();
        self.ram.clear();
        self.last_times = None;
        self.last_sample = None;
        self.busy_run = 0;
        self.alerted = false;
    }

    /// Take one reading a second. `memory_too` is false while only the
    /// alert needs the processor.
    fn sample(&mut self, memory_too: bool) -> Option<f32> {
        let now = Instant::now();
        let elapsed = self.last_sample.map(|t| now.duration_since(t).as_secs_f32());
        if elapsed.is_some_and(|e| e < 0.9) {
            return None;
        }
        self.last_sample = Some(now);
        // After a pause the graph shows a gap, and the processor reading
        // starts afresh rather than averaging over the whole pause.
        if let Some(e) = elapsed.filter(|e| *e > 2.5) {
            let missed = (e.round() as usize - 1).min(KEEP);
            for _ in 0..missed {
                push(&mut self.cpu, None);
                push(&mut self.ram, None);
            }
            self.last_times = None;
            self.busy_run = 0;
        }
        let times = system_times();
        let busy = match (self.last_times, times) {
            (Some(before), Some(after)) => busy_between(before, after),
            _ => None,
        };
        self.last_times = times;
        push(&mut self.cpu, busy);
        let ram = if memory_too { memory() } else { None };
        if let Some((used, total)) = ram {
            self.ram_bytes = (used, total);
        }
        push(&mut self.ram, ram.map(|(used, total)| used as f32 / total.max(1) as f32));
        busy
    }

    /// Count a busy second towards the alert; true when it should speak.
    fn busy_second(&mut self, busy: Option<f32>) -> bool {
        match busy {
            Some(b) if b * 100.0 >= f32::from(self.settings.limit) => {
                self.busy_run += 1;
                if self.busy_run >= BUSY_FOR && !self.alerted {
                    self.alerted = true;
                    return true;
                }
            }
            Some(_) => {
                self.busy_run = 0;
                self.alerted = false;
            }
            None => {}
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card(ui: &mut Ui, r: Rect, icon: &str, label: &str, value: Option<f32>, detail: &str, history: &[Option<f32>], ink: Color) {
        ui.card(r);
        let mut c = r.inset_xy(16.0, 12.0);
        let mut head = c.cut_top(18.0, 6.0);
        let icon_box = head.cut_left(18.0, 6.0);
        ui.icon(icon, icon_box, 12.0, ink);
        ui.text(label, head, 12.0, col::DIM, Weight::Medium, Align::Left);
        let figure = value.map_or("–".to_owned(), |v| format!("{:.0}%", v * 100.0));
        let fw = ui.measure_heading(&figure, 26.0);
        let figures = c.cut_top(34.0, 2.0);
        ui.heading(&figure, Rect::new(figures.x, figures.y, fw + 4.0, figures.h), 26.0, col::TEXT, Align::Left);
        ui.text(detail, Rect::new(figures.x + fw + 10.0, figures.y + 8.0, figures.w - fw - 10.0, 22.0), 11.5, col::FAINT, Weight::Regular, Align::Left);
        // Newest on the right; a missing bar is time the panel was closed.
        let graph = c.inset_xy(0.0, 2.0);
        ui.fill_rr(graph, 6.0, col::TEXT.with_a(0.04));
        let step = graph.w / history.len().max(1) as f32;
        for (k, level) in history.iter().enumerate() {
            let Some(level) = level else { continue };
            let h = (graph.h * level.clamp(0.0, 1.0)).max(1.0);
            let x = graph.x + k as f32 * step;
            ui.fill_rect(Rect::new(x, graph.b() - h, (step - 1.0).max(1.0), h), ink.with_a(0.35 + 0.65 * (k + 1) as f32 / history.len() as f32));
        }
    }
}

fn push(history: &mut VecDeque<Option<f32>>, value: Option<f32>) {
    if history.len() == KEEP {
        history.pop_front();
    }
    history.push_back(value);
}

/// The last `secs` seconds of `history` as `BARS` bars, oldest first: each
/// bar is the average of what was measured in its stretch of time.
fn bars(history: &VecDeque<Option<f32>>, secs: u32) -> Vec<Option<f32>> {
    let per = (secs as usize / BARS).max(1);
    let span = per * BARS;
    // Seconds before the oldest sample count as unmeasured.
    let pad = span.saturating_sub(history.len());
    let recent = history.iter().skip(history.len().saturating_sub(span));
    let mut seconds = std::iter::repeat_n(None, pad).chain(recent.copied());
    (0..BARS)
        .map(|_| {
            let (sum, n) = seconds.by_ref().take(per).flatten().fold((0.0, 0), |(s, n), v| (s + v, n + 1));
            (n > 0).then(|| sum / n as f32)
        })
        .collect()
}

fn latest(history: &VecDeque<Option<f32>>) -> Option<f32> {
    history.iter().rev().take(3).find_map(|v| *v)
}

impl Module for Monitor {
    fn title(&self) -> &'static str {
        "Performance"
    }

    fn icon(&self) -> &'static str {
        CPU_GLYPH
    }

    fn accent(&self) -> Color {
        col::CYAN
    }

    fn opt_in(&self) -> bool {
        true
    }

    fn as_monitor(&mut self) -> Option<&mut Monitor> {
        Some(self)
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        self.pill = ctx.settings.pill_reading;
        let shown = ctx.settings.extra.get(&crate::app::opt_in_key(self.title())).is_some_and(|v| v == "1");
        if !shown {
            if !self.cpu.is_empty() || self.last_sample.is_some() {
                self.forget();
            }
            return;
        }
        // Measure while the panel is open, the Pill's reading while the
        // Pill shows it, and the processor alone while the alert needs it.
        let in_pill = ctx.settings.pill_module == PillModule::Performance;
        if !ctx.open && !self.settings.alert && !in_pill {
            return;
        }
        let busy = self.sample(ctx.open || (in_pill && self.pill == PillReading::Memory));
        if self.settings.alert && self.busy_second(busy) {
            let limit = self.settings.limit;
            ctx.toast(
                Toast::new("performance:busy", CPU_GLYPH, col::CYAN, "Processor is busy", format!("Above {limit}% for a whole minute"))
                    .right(busy.map_or(String::new(), |b| format!("{:.0}%", b * 100.0)))
                    .secs(6.0),
            );
        }
    }

    fn action(&mut self, id: u32, _rel: Rel, _ctx: &mut Ctx) {
        if self.settings.apply(id) {
            store::write(FILE, &self.settings.to_text());
            if id == A_ALERT || (A_LIMIT..A_LIMIT + LIMITS.len() as u32).contains(&id) {
                self.busy_run = 0;
                self.alerted = false;
            }
        }
    }

    /// The last few seconds of the chosen reading, once there are two to
    /// join, its dot in the colour that reading has in the panel.
    fn glance(&self) -> Option<Glance> {
        let (history, ink) = match self.pill {
            PillReading::Processor => (&self.cpu, col::CYAN),
            PillReading::Memory => (&self.ram, col::ACCENT),
        };
        let levels: Vec<f32> = history.iter().skip(history.len().saturating_sub(GLANCE)).copied().flatten().collect();
        (levels.len() >= 2).then_some(Glance::Trace { levels, ink })
    }

    fn draw(&mut self, ui: &mut Ui, r: Rect) {
        let secs = self.settings.history;
        let span = match secs {
            60 => "1 min".to_owned(),
            s => format!("{} min", s / 60),
        };
        let mut cards = Vec::new();
        if self.settings.cpu {
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
            cards.push((CPU_GLYPH, "Processor", latest(&self.cpu), format!("{cores} threads · {span}"), bars(&self.cpu, secs), col::CYAN));
        }
        if self.settings.ram {
            let (used, total) = self.ram_bytes;
            let detail = if total > 0 { format!("{} of {}", gigabytes(used), gigabytes(total)) } else { span.clone() };
            cards.push((RAM_GLYPH, "Memory", latest(&self.ram), detail, bars(&self.ram, secs), col::ACCENT));
        }
        let cols = r.columns(cards.len().max(1), 12.0);
        for ((icon, label, value, detail, history, ink), cell) in cards.into_iter().zip(cols) {
            Self::draw_card(ui, cell, icon, label, value, &detail, &history, ink);
        }
    }

    fn debug_state(&self) -> String {
        format!(
            "{} samples, memory {} of {}, history {} s, alert {}",
            self.cpu.len(),
            gigabytes(self.ram_bytes.0),
            gigabytes(self.ram_bytes.1),
            self.settings.history,
            if self.settings.alert { format!("at {}%", self.settings.limit) } else { "off".to_owned() }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_share_comes_from_idle_against_total_time() {
        // Kernel time counts idle time too: 100 total, 25 idle = 75% busy.
        assert_eq!(busy_between((0, 0, 0), (25, 60, 40)), Some(0.75));
        assert_eq!(busy_between((10, 10, 10), (10, 10, 10)), None);
        assert_eq!(busy_between((10, 0, 0), (5, 10, 10)), None);
    }

    #[test]
    fn history_keeps_only_the_longest_span() {
        let mut h = VecDeque::new();
        for k in 0..1000 {
            push(&mut h, Some(k as f32));
        }
        assert_eq!(h.len(), KEEP);
        assert_eq!(h.front(), Some(&Some(100.0)));
    }

    #[test]
    fn bars_average_their_stretch_and_leave_gaps() {
        let mut h = VecDeque::new();
        for k in 0..300 {
            push(&mut h, if k < 150 { None } else { Some(0.5) });
        }
        // Five minutes: five seconds a bar, the first half unmeasured.
        let five = bars(&h, 300);
        assert_eq!(five.len(), BARS);
        assert!(five[..30].iter().all(Option::is_none));
        assert!(five[30..].iter().all(|b| *b == Some(0.5)));
        // One minute: the newest 60 seconds, one a bar.
        assert!(bars(&h, 60).iter().all(|b| *b == Some(0.5)));
        // Fifteen minutes with only five recorded: the start is empty.
        let fifteen = bars(&h, 900);
        assert!(fifteen[..40].iter().all(Option::is_none));
        assert!(fifteen[55..].iter().all(Option::is_some));
    }

    #[test]
    fn settings_survive_a_round_trip_and_refuse_bad_values() {
        let v = PerfView { cpu: false, ram: true, history: 900, alert: true, limit: 95 };
        assert_eq!(PerfView::from_text(&v.to_text()), v);
        let odd = PerfView::from_text("cpu=0\nmemory=0\nhistory=42\nalert_limit=50\n");
        assert_eq!(odd, PerfView { cpu: true, ram: false, ..PerfView::default() });
    }

    #[test]
    fn the_last_graph_cannot_be_switched_off() {
        let mut v = PerfView::default();
        assert!(v.apply(A_RAM));
        assert!(!v.apply(A_CPU));
        assert!(v.cpu && !v.ram);
        assert!(v.apply(A_HISTORY + 2));
        assert_eq!(v.history, 900);
        assert!(v.apply(A_LIMIT));
        assert_eq!(v.limit, 80);
        assert!(!v.apply(A_LIMIT + 9));
    }

    #[test]
    fn the_alert_speaks_once_per_busy_minute() {
        let mut m = Monitor::new();
        m.settings.limit = 90;
        let spoke: Vec<bool> = (0..70).map(|_| m.busy_second(Some(0.95))).collect();
        assert_eq!(spoke.iter().filter(|s| **s).count(), 1);
        assert!(spoke[BUSY_FOR as usize - 1]);
        // A calm second re-arms it.
        assert!(!m.busy_second(Some(0.2)));
        assert!(!(0..59).any(|_| m.busy_second(Some(0.95))));
        assert!(m.busy_second(Some(0.95)));
    }

    #[test]
    fn the_machine_reports_memory() {
        let (used, total) = memory().expect("memory status");
        assert!(total > 0 && used <= total);
    }
}
