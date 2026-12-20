//! First-run onboarding: a small window of its own that walks a new user
//! through Waqt and the few choices it needs before the first prayer
//! reminder: where they are, when Asr begins, how reminders look and which
//! panels the notch shows.
//!
//! Like the settings window it is an ordinary top-level window with custom
//! chrome, drawn with the shared `Gfx` into an opaque frame. Unlike it, the
//! window keeps its own state in its own thread-local, so it can draw
//! (and animate between steps) without borrowing the app. It only reaches
//! the app at the end, to save the choices in one transaction, and for
//! reminder previews.
//!
//! Nothing is written until the last step. Closing the window early hands
//! the setup back to the notch, as before this window existed.

mod art;
mod steps;

use std::cell::RefCell;
use std::time::Instant;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::with_app;
use crate::gfx::*;
use crate::modules::prayer::Prayer;
use crate::notification::{NotificationStyle, ReducedMotion};
use crate::prayer::cities::{self, City};
use crate::prayer::locate::{self, Located};
use crate::prayer::onboarding::{Draft, DraftLocation};
use crate::store::{NotchStyle, PillModule, Sound};

/// Client size in DIPs. The window does not resize: every step is laid
/// out for this one size.
pub const SIZE: (f32, f32) = (880.0, 580.0);
/// The draggable strip along the top.
const CAPTION_H: f32 = 48.0;
/// Posted by the location worker when Windows has answered.
const WM_APP_LOCATED: u32 = WM_APP + 0x40;
const WM_MOUSELEAVE_: u32 = 0x02A3;
/// How long Waqt waits for Windows to find the PC before giving up.
const LOCATE_TIMEOUT: f32 = 20.0;
/// Step transition length in seconds, with and without motion.
const SLIDE: f32 = 0.36;
const FADE: f32 = 0.2;
/// Search results shown under the field.
const RESULTS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Welcome,
    Intro,
    Location,
    Asr,
    Reminders,
    Modules,
    Done,
}

impl Step {
    pub const ALL: [Step; 7] = [
        Step::Welcome,
        Step::Intro,
        Step::Location,
        Step::Asr,
        Step::Reminders,
        Step::Modules,
        Step::Done,
    ];

    fn index(self) -> usize {
        Step::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    fn next(self) -> Step {
        Step::ALL[(self.index() + 1).min(Step::ALL.len() - 1)]
    }

    fn prev(self) -> Step {
        Step::ALL[self.index().saturating_sub(1)]
    }

    /// The step's place among the progress dots (the welcome and the
    /// final step have none of their own).
    fn dot(self) -> Option<usize> {
        match self {
            Step::Welcome | Step::Done => None,
            s => Some(s.index() - 1),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Step::Welcome => "welcome",
            Step::Intro => "intro",
            Step::Location => "location",
            Step::Asr => "asr",
            Step::Reminders => "reminders",
            Step::Modules => "modules",
            Step::Done => "done",
        }
    }
}

/// Number of progress dots.
const DOTS: usize = 5;

/// The styles offered, in the order of the Reminders settings page.
pub const STYLES: [NotificationStyle; 5] = NotificationStyle::ALL;

/// What a click asks for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cmd {
    Close,
    Minimize,
    Next,
    Back,
    Locate,
    Search,
    Result(usize),
    LocationSettings,
    Asr(bool),
    Style(usize),
    Toggle(usize),
    PrivacyPolicy,
}

/// A switch on the Modules step.
#[derive(Clone, Debug)]
pub struct Toggle {
    /// The panel's module index, or None for the adhan.
    pub module: Option<usize>,
    pub label: &'static str,
    pub icon: &'static str,
    pub on: bool,
}

/// What the app gives the window to start from.
#[derive(Clone, Debug)]
pub struct Seed {
    pub sound: Sound,
    pub style: NotificationStyle,
    pub adhan: bool,
    pub reduced_motion: ReducedMotion,
    /// Panels the notch can show, other than Prayer Times.
    pub panels: Vec<(usize, &'static str, &'static str, bool)>,
    /// Remind again until the reminder is answered.
    pub follow_ups: bool,
    pub notch: NotchStyle,
    pub pill: PillModule,
}

/// Everything chosen, handed to the app on the last step.
#[derive(Clone, Debug)]
pub struct Choices {
    pub draft: Draft,
    pub style: NotificationStyle,
    pub adhan: bool,
    /// (module index, shown)
    pub panels: Vec<(usize, bool)>,
    pub follow_ups: bool,
    pub notch: NotchStyle,
    pub pill: PillModule,
}

/// The location lookup in progress or its outcome.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Locating {
    Idle,
    Asking {
        request: u64,
        since: Instant,
    },
    Denied,
    Failed,
    /// Found a position but no city near it.
    Remote,
}

/// A step change in progress.
#[derive(Clone, Copy)]
struct Turn {
    from: Step,
    at: Instant,
    /// +1 moving forward, -1 back.
    direction: f32,
}

struct State {
    step: Step,
    turn: Option<Turn>,
    draft: Draft,
    searching: bool,
    query: String,
    results: Vec<City>,
    cursor: usize,
    locating: Locating,
    requests: u64,
    style: NotificationStyle,
    toggles: Vec<Toggle>,
    follow_ups: bool,
    notch: NotchStyle,
    pill: PillModule,
    error: Option<String>,
    /// Where the globe faces (latitude, longitude) and the Asr shadow's
    /// length in object heights (0 before a choice), eased toward their
    /// targets.
    globe: (f32, f32),
    shadow: f32,
    /// The location came from Windows rather than the search.
    located_here: bool,
    /// Each module switch's knob, 0 off to 1 on, eased toward its state.
    switches: Vec<f32>,
    /// The Asr school has been picked on this run; until then neither
    /// card is chosen.
    asr_picked: bool,
    last: Instant,
    finished: bool,
}

impl State {
    fn new(seed: &Seed) -> State {
        let mut toggles = vec![Toggle {
            module: None,
            label: "Adhan",
            icon: glyph::VOLUME,
            on: seed.adhan,
        }];
        for &(module, title, icon, on) in &seed.panels {
            toggles.push(Toggle {
                module: Some(module),
                label: title,
                icon,
                on,
            });
        }
        let draft = Prayer::onboarding_draft(seed.sound);
        let switches = toggles.iter().map(|t| if t.on { 1.0 } else { 0.0 }).collect();
        State {
            step: Step::Welcome,
            turn: None,
            draft,
            searching: false,
            query: String::new(),
            results: Vec::new(),
            cursor: 0,
            locating: Locating::Idle,
            requests: 0,
            style: seed.style,
            toggles,
            follow_ups: seed.follow_ups,
            notch: seed.notch,
            pill: seed.pill,
            error: None,
            globe: art::globe_facing(None),
            shadow: 0.0,
            located_here: false,
            switches,
            asr_picked: false,
            last: Instant::now(),
            finished: false,
        }
    }

    fn location(&self) -> Option<(String, f64, f64, String)> {
        self.draft.location.as_ref().and_then(DraftLocation::details)
    }

    fn globe_target(&self) -> (f32, f32) {
        art::globe_facing(self.location().map(|(_, lat, lon, _)| (lat as f32, lon as f32)))
    }

    fn shadow_target(&self) -> f32 {
        if !self.asr_picked {
            0.0
        } else if self.draft.hanafi {
            2.0
        } else {
            1.0
        }
    }

    /// The primary button may be used on this step.
    fn can_continue(&self) -> bool {
        match self.step {
            Step::Location => self.draft.location_valid(),
            Step::Asr => self.asr_picked,
            _ => true,
        }
    }

    fn choices(&self) -> Choices {
        Choices {
            draft: self.draft.clone(),
            style: self.style,
            adhan: self.toggles.iter().find(|t| t.module.is_none()).is_some_and(|t| t.on),
            panels: self.toggles.iter().filter_map(|t| t.module.map(|m| (m, t.on))).collect(),
            follow_ups: self.follow_ups,
            notch: self.notch,
            pill: self.pill,
        }
    }

    /// A panel is switched on (Prayer Times always is).
    fn panel_on(&self, title: &str) -> bool {
        self.toggles
            .iter()
            .find(|t| t.module.is_some() && t.label == title)
            .map_or(true, |t| t.on)
    }

    fn set_query(&mut self, query: String) {
        self.query = query;
        self.results = cities::search(&self.query, RESULTS);
        self.cursor = 0;
    }

    fn pick_city(&mut self, city: City) {
        self.draft.location = Some(DraftLocation::City(city.id));
        self.searching = false;
        self.error = None;
    }
}

/// What a message leaves for after the window's state is released.
enum After {
    Finish(Choices),
    Locate(u64),
    PrivacyPolicy,
    /// Close the window; true when the setup was saved.
    Close(bool),
}

pub struct OnboardingWindow {
    hwnd: HWND,
    gfx: Gfx,
    scale: f32,
    hits: Vec<(Rect, Cmd)>,
    mouse: (f32, f32),
    pressed: Option<Cmd>,
    tracking: bool,
    motion: bool,
    state: State,
    art: art::Cache,
}

thread_local! {
    static WINDOW: RefCell<Option<OnboardingWindow>> = const { RefCell::new(None) };
}

fn with_window<R>(f: impl FnOnce(&mut OnboardingWindow) -> R) -> Option<R> {
    WINDOW.with(|cell| cell.try_borrow_mut().ok().and_then(|mut w| w.as_mut().map(f)))
}

/// The onboarding window is open.
pub fn is_open() -> bool {
    WINDOW.with(|cell| cell.try_borrow().map_or(true, |w| w.is_some()))
}

/// True while something on the window moves: the main loop then calls
/// `frame` once per display refresh.
pub fn wants_frames() -> bool {
    with_window(|w| w.moving()).unwrap_or(false)
}

/// One refresh-paced step: advance the motion and draw.
pub fn frame() {
    with_window(|w| {
        w.step_motion();
        w.present();
    });
}

/// Open the window (or bring it forward). False when it could not be made.
pub fn open(seed: Seed) -> bool {
    if let Some(hwnd) = with_window(|w| w.hwnd) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
        return true;
    }
    match OnboardingWindow::create(&seed) {
        Ok(window) => {
            let hwnd = window.hwnd;
            WINDOW.with(|cell| *cell.borrow_mut() = Some(window));
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
            with_window(|w| w.present());
            true
        }
        Err(e) => {
            crate::log::debug(&format!("onboarding window failed: {e}"));
            false
        }
    }
}

/// Offscreen renders of every step for review: (name, BGRA, width, height).
/// The location is London, so the times and the globe have something to show.
pub fn renders(seed: &Seed, scale: f32) -> Vec<(String, Vec<u8>, i32, i32)> {
    let mut out = Vec::new();
    let Ok(mut window) = OnboardingWindow::offscreen(seed, scale) else {
        return out;
    };
    for step in Step::ALL {
        window.state.step = step;
        window.state.searching = false;
        if step == Step::Location || step == Step::Asr {
            window.state.draft.location = Some(DraftLocation::City(2_643_743));
        }
        window.state.globe = window.state.globe_target();
        window.render();
        window.gfx.end_offscreen();
        out.push((
            format!("onboarding_{}_{}", step.index() + 1, step.key()),
            window.gfx.pixels(),
            window.gfx.pw,
            window.gfx.ph,
        ));
        if step == Step::Asr {
            // After a choice: Standard, the shadow at one height.
            window.state.asr_picked = true;
            window.state.draft.hanafi = false;
            window.state.shadow = 1.0;
            window.render();
            window.gfx.end_offscreen();
            out.push(("onboarding_4_asr_standard".into(), window.gfx.pixels(), window.gfx.pw, window.gfx.ph));
            // Hanafi, the shadow at two heights.
            window.state.draft.hanafi = true;
            window.state.shadow = 2.0;
            window.render();
            window.gfx.end_offscreen();
            out.push(("onboarding_4_asr_hanafi".into(), window.gfx.pixels(), window.gfx.pw, window.gfx.ph));
        }
        if step == Step::Location {
            // Before a choice, and while searching.
            window.state.draft.location = None;
            window.state.globe = art::globe_facing(None);
            window.render();
            window.gfx.end_offscreen();
            out.push((
                "onboarding_3_location_empty".into(),
                window.gfx.pixels(),
                window.gfx.pw,
                window.gfx.ph,
            ));
            window.state.searching = true;
            window.state.set_query("Lon".into());
            window.render();
            window.gfx.end_offscreen();
            out.push((
                "onboarding_3_location_search".into(),
                window.gfx.pixels(),
                window.gfx.pw,
                window.gfx.ph,
            ));
            window.state.searching = false;
        }
    }
    out
}

fn class_name() -> PCWSTR {
    w!("WaqtOnboardingWindow")
}

fn dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

/// How far the globe is from facing `b`, in degrees.
fn globe_gap(a: (f32, f32), b: (f32, f32)) -> f32 {
    let lon = (b.1 - a.1 + 540.0).rem_euclid(360.0) - 180.0;
    (b.0 - a.0).abs().max(lon.abs())
}

fn ease_out(t: f32) -> f32 {
    // Cubic ease-out: quick to respond, settles without overshoot.
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl OnboardingWindow {
    fn create(seed: &Seed) -> Result<OnboardingWindow> {
        unsafe {
            let hinst = GetModuleHandleW(None)?;
            let wc = WNDCLASSEXW {
                lpszClassName: class_name(),
                hIcon: crate::tray::app_icon(32),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hInstance: hinst.into(),
                lpfnWndProc: Some(wndproc),
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                // No background brush: every pixel is drawn by Waqt, so
                // Windows never flashes a fill before the first frame.
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let scale = dx as f32 / 96.0;
            let work = info.rcWork;
            let w = ((SIZE.0 * scale) as i32).min(work.right - work.left);
            let h = ((SIZE.1 * scale) as i32).min(work.bottom - work.top);
            let x = work.left + (work.right - work.left - w) / 2;
            let y = work.top + (work.bottom - work.top - h) / 2;

            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                class_name(),
                w!("Welcome to Waqt"),
                WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                None,
                None,
                hinst,
                None,
            )?;
            // Keep the DWM shadow and Windows 11's rounded corners on a
            // window whose frame Waqt draws.
            let margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 1,
                cyBottomHeight: 0,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &round as *const _ as *const _,
                std::mem::size_of_val(&round) as u32,
            );
            let dark = BOOL(1);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                std::mem::size_of_val(&dark) as u32,
            );
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);

            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let gfx = Gfx::new((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1))?;
            Ok(OnboardingWindow {
                hwnd,
                gfx,
                scale: dpi_scale(hwnd),
                hits: Vec::new(),
                mouse: (-1e4, -1e4),
                pressed: None,
                tracking: false,
                motion: crate::notification::motion_allowed(seed.reduced_motion),
                state: State::new(seed),
                art: art::Cache::new(),
            })
        }
    }

    fn offscreen(seed: &Seed, scale: f32) -> Result<OnboardingWindow> {
        Ok(OnboardingWindow {
            hwnd: HWND::default(),
            gfx: Gfx::new((SIZE.0 * scale) as i32, (SIZE.1 * scale) as i32)?,
            scale,
            hits: Vec::new(),
            mouse: (-1e4, -1e4),
            pressed: None,
            tracking: false,
            motion: true,
            state: State::new(seed),
            art: art::Cache::new(),
        })
    }

    fn moving(&self) -> bool {
        let s = &self.state;
        s.turn.is_some()
            || globe_gap(s.globe, s.globe_target()) > 0.05
            || s.toggles.iter().zip(&s.switches).any(|(t, &k)| (k - if t.on { 1.0 } else { 0.0 }).abs() > 0.002)
            || (s.shadow - s.shadow_target()).abs() > 0.002
            || matches!(s.locating, Locating::Asking { .. })
    }

    /// Ease the globe and the shadow toward their targets, end a finished
    /// step change and give up on a location request that took too long.
    fn step_motion(&mut self) {
        let now = Instant::now();
        let dt = (now - self.state.last).as_secs_f32().min(0.1);
        self.state.last = now;
        let s = &mut self.state;
        // Critically damped approach with a ~0.35 s response.
        let k = if self.motion { 1.0 - (-dt * 9.0).exp() } else { 1.0 };
        let target = s.globe_target();
        let lat = target.0 - s.globe.0;
        // The short way round the globe.
        let lon = (target.1 - s.globe.1 + 540.0).rem_euclid(360.0) - 180.0;
        s.globe = if globe_gap(s.globe, target) < 0.05 {
            target
        } else {
            (s.globe.0 + lat * k, s.globe.1 + lon * k)
        };
        for (t, k) in s.toggles.iter().zip(s.switches.iter_mut()) {
            let target = if t.on { 1.0 } else { 0.0 };
            // A quicker ease than the scenery: a switch answers a click.
            let quick = if self.motion { 1.0 - (-dt * 16.0).exp() } else { 1.0 };
            *k = if (target - *k).abs() < 0.002 { target } else { *k + (target - *k) * quick };
        }
        let shadow = s.shadow_target();
        s.shadow = if (shadow - s.shadow).abs() < 0.002 {
            shadow
        } else {
            s.shadow + (shadow - s.shadow) * k
        };
        if let Some(turn) = s.turn {
            let length = if self.motion { SLIDE } else { FADE };
            if (now - turn.at).as_secs_f32() >= length {
                s.turn = None;
            }
        }
        if let Locating::Asking { since, .. } = s.locating {
            if (now - since).as_secs_f32() > LOCATE_TIMEOUT {
                s.locating = Locating::Failed;
            }
        }
    }

    fn go(&mut self, step: Step) {
        if step == self.state.step {
            return;
        }
        let direction = if step.index() > self.state.step.index() { 1.0 } else { -1.0 };
        // Interrupting a change starts the next one from the step now
        // showing; it does not wait for the old one to finish.
        self.state.turn = Some(Turn {
            from: self.state.step,
            at: Instant::now(),
            direction,
        });
        self.state.step = step;
        self.state.searching = false;
        self.state.error = None;
        self.state.last = Instant::now();
    }

    fn present(&mut self) {
        if self.hwnd.is_invalid() {
            return;
        }
        self.render();
        unsafe {
            let hdc = GetDC(self.hwnd);
            self.gfx.end_and_blit(hdc);
            ReleaseDC(self.hwnd, hdc);
            let _ = ValidateRect(self.hwnd, None);
        }
    }

    fn invalidate(&self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    fn hit_at(&self, x: f32, y: f32) -> Option<Cmd> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, c)| *c)
    }

    /// Draw the current frame into the buffer.
    fn render(&mut self) {
        self.hits.clear();
        let now = Instant::now();
        let (turn, length) = (self.state.turn, if self.motion { SLIDE } else { FADE });
        let g = &mut self.gfx;
        g.begin(self.scale);
        steps::background(g);
        let mut p = steps::Painter {
            g,
            art: &mut self.art,
            hits: &mut self.hits,
            mouse: self.mouse,
            pressed: self.pressed,
            live: true,
        };
        match turn {
            Some(turn) => {
                let t = ease_out((now - turn.at).as_secs_f32() / length);
                let travel = if self.motion { 28.0 } else { 0.0 };
                // The old step leaves a little faster than the new one
                // arrives, so the two never read as one muddle.
                p.live = false;
                p.g.alpha = (1.0 - t * 1.6).max(0.0);
                steps::draw(&mut p, &self.state, turn.from, -turn.direction * travel * t);
                p.live = true;
                p.g.alpha = t;
                steps::draw(&mut p, &self.state, self.state.step, turn.direction * travel * (1.0 - t));
            }
            None => steps::draw(&mut p, &self.state, self.state.step, 0.0),
        }
        p.g.alpha = 1.0;
        steps::chrome(
            &mut p,
            &self.state,
            turn.map(|t| (t.from, ease_out((now - t.at).as_secs_f32() / length))),
        );
        steps::edge(p.g);
    }

    /// Carry out a click. Returns work for after the state is released.
    fn command(&mut self, cmd: Cmd) -> Option<After> {
        let s = &mut self.state;
        match cmd {
            Cmd::Close => return Some(After::Close(s.finished)),
            Cmd::Minimize => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            Cmd::Next => return self.primary(),
            Cmd::Back => {
                if s.searching {
                    s.searching = false;
                } else if !matches!(s.step, Step::Welcome | Step::Done) {
                    let prev = s.step.prev();
                    self.go(prev);
                }
            }
            Cmd::Locate => {
                if matches!(s.locating, Locating::Asking { .. }) {
                    return None;
                }
                s.requests += 1;
                s.locating = Locating::Asking {
                    request: s.requests,
                    since: Instant::now(),
                };
                s.searching = false;
                s.last = Instant::now();
                return Some(After::Locate(s.requests));
            }
            Cmd::Search => {
                s.searching = true;
                s.results = cities::search(&s.query, RESULTS);
            }
            Cmd::Result(i) => {
                if let Some(city) = s.results.get(i).copied() {
                    s.pick_city(city);
                    s.located_here = false;
                }
            }
            Cmd::LocationSettings => unsafe {
                let _ = windows::Win32::UI::Shell::ShellExecuteW(
                    None,
                    w!("open"),
                    w!("ms-settings:privacy-location"),
                    None,
                    None,
                    SW_SHOWNORMAL,
                );
            },
            Cmd::Asr(hanafi) => {
                s.draft.hanafi = hanafi;
                s.asr_picked = true;
                s.error = None;
            }
            Cmd::Style(i) => s.style = STYLES[i],
            Cmd::Toggle(i) => {
                if let Some(t) = s.toggles.get_mut(i) {
                    t.on = !t.on;
                }
            }
            Cmd::PrivacyPolicy => return Some(After::PrivacyPolicy),
        }
        None
    }

    /// The primary action of the step: next, save, or open Waqt.
    fn primary(&mut self) -> Option<After> {
        let s = &mut self.state;
        if s.step == Step::Location && s.searching {
            if let Some(city) = s.results.get(s.cursor).copied() {
                s.pick_city(city);
                s.located_here = false;
            }
            return None;
        }
        if !s.can_continue() {
            if s.step == Step::Location {
                s.error = Some("Choose a location to continue".into());
            } else if s.step == Step::Asr {
                s.error = Some("Choose when Asr begins to continue".into());
            }
            return None;
        }
        match s.step {
            Step::Modules => Some(After::Finish(s.choices())),
            Step::Done => Some(After::Close(true)),
            step => {
                self.go(step.next());
                None
            }
        }
    }

    /// The answer from the location worker.
    fn located(&mut self, request: u64) {
        let s = &mut self.state;
        if !matches!(s.locating, Locating::Asking { request: r, .. } if r == request) {
            return;
        }
        s.locating = match locate::take(request) {
            Some(Located::At { latitude, longitude }) => match cities::nearest(latitude, longitude) {
                Some(city) => {
                    s.pick_city(city);
                    s.located_here = true;
                    Locating::Idle
                }
                None => Locating::Remote,
            },
            Some(Located::Denied) => Locating::Denied,
            Some(Located::Unavailable) | None => Locating::Failed,
        };
    }

    fn key(&mut self, vk: u16) -> Option<After> {
        let s = &mut self.state;
        match VIRTUAL_KEY(vk) {
            VK_RETURN => return self.command(Cmd::Next),
            VK_ESCAPE => {
                if s.searching {
                    s.searching = false;
                } else if !matches!(s.step, Step::Welcome | Step::Done) {
                    return self.command(Cmd::Back);
                }
            }
            VK_DOWN if s.searching && !s.results.is_empty() => s.cursor = (s.cursor + 1).min(s.results.len() - 1),
            VK_UP if s.searching => s.cursor = s.cursor.saturating_sub(1),
            VK_BACK if s.searching => {
                let mut q = s.query.clone();
                q.pop();
                s.set_query(q);
            }
            _ => {}
        }
        None
    }

    fn typed(&mut self, ch: char) {
        let s = &mut self.state;
        if s.step != Step::Location || ch.is_control() {
            return;
        }
        // Typing on the location step goes straight into the search.
        s.searching = true;
        if s.query.chars().count() < 48 {
            let mut q = s.query.clone();
            q.push(ch);
            s.set_query(q);
        }
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> (Option<LRESULT>, Option<After>) {
        let pos = |lp: LPARAM, s: f32| {
            let x = (lp.0 & 0xFFFF) as i16 as f32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
            (x / s, y / s)
        };
        unsafe {
            match msg {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(self.hwnd, &mut ps);
                    self.render();
                    self.gfx.end_and_blit(hdc);
                    let _ = EndPaint(self.hwnd, &ps);
                    (Some(LRESULT(0)), None)
                }
                WM_SIZE => {
                    let mut rc = RECT::default();
                    let _ = GetClientRect(self.hwnd, &mut rc);
                    let _ = self.gfx.resize((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
                    self.scale = dpi_scale(self.hwnd);
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_MOUSEMOVE => {
                    self.mouse = pos(lp, self.scale);
                    if !self.tracking {
                        crate::win::track_mouse_leave(self.hwnd);
                        self.tracking = true;
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_MOUSELEAVE_ => {
                    self.tracking = false;
                    self.mouse = (-1e4, -1e4);
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_LBUTTONDOWN => {
                    // Feedback on press, the action on release.
                    self.mouse = pos(lp, self.scale);
                    self.pressed = self.hit_at(self.mouse.0, self.mouse.1);
                    if self.pressed.is_some() {
                        SetCapture(self.hwnd);
                    } else if self.state.searching && self.mouse.1 > CAPTION_H {
                        // A click elsewhere ends the search.
                        self.state.searching = false;
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_LBUTTONUP => {
                    self.mouse = pos(lp, self.scale);
                    let _ = ReleaseCapture();
                    let pressed = self.pressed.take();
                    let here = self.hit_at(self.mouse.0, self.mouse.1);
                    self.invalidate();
                    match (pressed, here) {
                        (Some(a), Some(b)) if a == b => (Some(LRESULT(0)), self.command(a)),
                        _ => (Some(LRESULT(0)), None),
                    }
                }
                WM_KEYDOWN => {
                    let after = self.key(wp.0 as u16);
                    self.invalidate();
                    (Some(LRESULT(0)), after)
                }
                WM_CHAR => {
                    if let Some(ch) = char::from_u32(wp.0 as u32) {
                        self.typed(ch);
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_APP_LOCATED => {
                    self.located(wp.0 as u64);
                    self.state.last = Instant::now();
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_DPICHANGED => {
                    let r = &*(lp.0 as *const RECT);
                    let _ = SetWindowPos(
                        self.hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    self.scale = dpi_scale(self.hwnd);
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                _ => (None, None),
            }
        }
    }
}

/// Run what a message left for later, with the window's state released.
fn run_after(hwnd: HWND, after: After) {
    match after {
        After::Locate(request) => locate::request(request, hwnd, WM_APP_LOCATED),
        After::PrivacyPolicy => crate::app::open_privacy_policy(),
        After::Finish(choices) => {
            let saved = with_app(|a| a.finish_onboarding(choices)).unwrap_or_else(|| Err("Waqt is busy. Try again".into()));
            with_window(|w| match saved {
                Ok(()) => {
                    w.state.finished = true;
                    w.go(Step::Done);
                }
                Err(e) => w.state.error = Some(e),
            });
            with_window(|w| w.invalidate());
        }
        After::Close(saved) => {
            let window = WINDOW.with(|cell| cell.try_borrow_mut().ok().and_then(|mut w| w.take()));
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            drop(window);
            with_app(|a| a.onboarding_closed(saved));
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // The whole window is client area; Waqt draws the frame.
            WM_NCCALCSIZE if wp.0 != 0 => return LRESULT(0),
            WM_NCHITTEST => {
                let mut p = POINT {
                    x: (lp.0 & 0xFFFF) as i16 as i32,
                    y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                let _ = ScreenToClient(hwnd, &mut p);
                let s = dpi_scale(hwnd);
                let (x, y) = (p.x as f32 / s, p.y as f32 / s);
                let control = with_window(|w| w.hit_at(x, y).is_some()).unwrap_or(x < 90.0 && y < CAPTION_H);
                return LRESULT(if !control && y < CAPTION_H { HTCAPTION } else { HTCLIENT } as isize);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_CLOSE => {
                // Alt+F4 or the taskbar: the same as the close light.
                let saved = with_window(|w| w.state.finished).unwrap_or(false);
                run_after(hwnd, After::Close(saved));
                return LRESULT(0);
            }
            _ => {}
        }
        let answer = with_window(|w| w.handle(msg, wp, lp));
        match answer {
            Some((reply, after)) => {
                if let Some(after) = after {
                    run_after(hwnd, after);
                }
                reply.unwrap_or_else(|| DefWindowProcW(hwnd, msg, wp, lp))
            }
            None => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed() -> Seed {
        Seed {
            sound: Sound::Chime,
            style: NotificationStyle::PrayerCard,
            adhan: true,
            reduced_motion: ReducedMotion::Never,
            panels: vec![(1, "Media", glyph::MEDIA, true), (3, "Performance", glyph::SETTINGS, false)],
            follow_ups: true,
            notch: NotchStyle::Minimal,
            pill: PillModule::Off,
        }
    }

    #[test]
    fn steps_run_in_order_with_dots_for_the_middle_five() {
        assert_eq!(Step::Welcome.next(), Step::Intro);
        assert_eq!(Step::Done.next(), Step::Done);
        assert_eq!(Step::Welcome.prev(), Step::Welcome);
        let dots: Vec<_> = Step::ALL.iter().filter_map(|s| s.dot()).collect();
        assert_eq!(dots, (0..DOTS).collect::<Vec<_>>());
    }

    #[test]
    fn location_is_required_before_continuing() {
        let mut s = State::new(&seed());
        s.step = Step::Location;
        assert!(!s.can_continue());
        s.pick_city(cities::by_id(2_643_743).unwrap());
        assert!(s.can_continue());
    }

    #[test]
    fn choices_carry_every_switch_and_remind_all_five_salah() {
        let mut s = State::new(&seed());
        s.toggles[0].on = false;
        s.toggles[2].on = true;
        let c = s.choices();
        assert!(!c.adhan);
        assert_eq!(c.panels, vec![(1, true), (3, true)]);
        assert_eq!(c.draft.reminders, [true, false, true, true, true, true]);
    }

    #[test]
    fn search_typing_finds_cities() {
        let mut s = State::new(&seed());
        s.set_query("Dhaka".into());
        assert!(!s.results.is_empty());
        assert!(s.results.len() <= RESULTS);
    }

    #[test]
    fn notch_and_follow_ups_from_the_seed_reach_the_choices() {
        let c = State::new(&seed()).choices();
        assert_eq!(c.notch, NotchStyle::Minimal);
        assert_eq!(c.pill, PillModule::Off);
        assert!(c.follow_ups);
    }

    #[test]
    fn the_shadow_waits_for_a_choice() {
        let mut s = State::new(&seed());
        assert_eq!(s.shadow_target(), 0.0);
        s.asr_picked = true;
        s.draft.hanafi = false;
        assert_eq!(s.shadow_target(), 1.0);
        s.draft.hanafi = true;
        assert_eq!(s.shadow_target(), 2.0);
    }

    #[test]
    fn icon_paths_parse() {
        let g = Gfx::new(8, 8).unwrap();
        for d in [
            "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z",
            "M11 4.7a.7.7 0 0 0-1.2-.5L6.4 7.6",
            "M5 12h14M13 6l6 6-6 6",
            "M3 18a3 3 0 1 0 6 0a3 3 0 1 0-6 0Z",
        ] {
            assert!(g.svg_path(d, 0.0, 0.0, 1.0).is_some(), "{d}");
        }
    }
}
