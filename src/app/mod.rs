//! The notch: one layered, always-on-top window that rests on the screen
//! edge and opens into panels.
//!
//!   mod.rs       the App, its creation, panel calls and the toast queue
//!   layout.rs    where the notch sits and what size it is heading for
//!   follow_up.rs following up on a prayer reminder until it is answered
//!   frame.rs     one frame: timers, toast lifecycle, the shape spring
//!   paint.rs     drawing the closed notch, the panel and reminders
//!   input.rs     pointer, wheel, keyboard, right-drag and window messages
//!   screen.rs    full-screen apps, making room, staying where it belongs
//!   settings.rs  the settings window and the settings actions
//!   selftest.rs  `waqt --selftest`

use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Instant;

use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{col, glyph, Gfx, Rect};
use crate::modules::{self, Ctx, Module, Toast};
use crate::store::Settings;
use crate::time::Now;
use crate::ui::Hit;
use crate::{log, sound, tray};

mod follow_up;
mod frame;
mod input;
mod layout;
mod onboarding;
mod paint;
mod screen;
mod selftest;
mod settings;

pub use frame::Pacing;
pub(crate) use follow_up::FOLLOW_UP_HINT;
pub(crate) use settings::open_privacy_policy;
pub(crate) use screen::is_fullscreen;
pub use selftest::{render_motion, render_onboarding, render_settings, selftest};

/// Posted by background threads (updates, media) to run a tick now.
pub const WM_APP_WAKE: u32 = WM_APP + 1;

/// The window is this big (DIPs); its clear pixels let clicks through.
const CANVAS: (f32, f32) = (780.0, 360.0);
const TAB_H: f32 = 30.0;
const TAB_GAP: f32 = 2.0;
const PAD: f32 = 16.0;

/// Owners of hits the app registers itself (panels use their index).
const OWNER_APP: usize = usize::MAX;
const OWNER_TOAST: usize = usize::MAX - 1;
/// App hit ids.
const ID_SHAPE: u32 = u32::MAX;
const ID_GEAR: u32 = 1000;
const ID_TOAST_BODY: u32 = 999;
/// A prayer reminder's "going to pray" button.
const ID_ACK: u32 = 998;

const TIMER_TICK: usize = 1;
const TIMER_FRAME: usize = 2;
const TIMER_POLL: usize = 3;

/// Settings key that switches an opt-in panel on.
pub(crate) fn opt_in_key(title: &str) -> String {
    format!("shown:{title}")
}

/// Every panel opens at least as large as the shared panel size.
pub(crate) fn expanded_module_size(natural: (f32, f32)) -> (f32, f32) {
    (natural.0.max(modules::PANEL.0), natural.1.max(modules::PANEL.1))
}

/// Work that must wait until the window procedure has returned (it runs
/// a modal loop or destroys the window).
pub enum After {
    TrayMenu,
    Quit,
}

/// A toast on screen and when it is due to leave (app seconds).
#[derive(Clone)]
struct Showing {
    toast: Toast,
    until: f64,
    /// Its "going to pray" button was pressed: it is on its way out.
    acked: bool,
}

impl Showing {
    fn started(&self) -> f64 {
        self.until - self.toast.secs as f64
    }

    /// Leave at `at` (app seconds), keeping the start where it was so the
    /// animation clock runs on smoothly.
    fn end_at(&mut self, at: f64) {
        self.toast.secs += (at - self.until) as f32;
        self.until = at;
    }

    /// Stays until its button is pressed (previews: for a while).
    fn held(&self, t: f64) -> bool {
        self.toast
            .presentation
            .as_ref()
            .is_some_and(|p| p.holds() && !self.acked && (!p.preview || t - self.started() < crate::notification::PREVIEW_HOLD_SECONDS))
    }

    /// Asks for its "going to pray" button.
    fn prompts(&self) -> bool {
        self.toast.presentation.as_ref().is_some_and(|p| p.prompts())
    }
}

/// The tab cross-slide: what showed before and when the switch began.
struct Switch {
    /// (tab, settings shown) drawn last frame.
    shown: usize,
    previous: usize,
    at: f64,
    /// +1 toward later tabs, -1 toward earlier ones.
    direction: f32,
}

/// Where the pointer is and what it is doing over the notch.
#[derive(Default)]
struct Pointer {
    /// Canvas DIPs; far away when outside.
    at: (f32, f32),
    inside: bool,
    entered: f64,
    left: f64,
    /// The hit under a left press and where it went down.
    press: Option<(Hit, (f32, f32))>,
    /// A leave notification is armed.
    tracking: bool,
    /// Hovering must not open the panel until the pointer has left once
    /// (just after clicking a toast).
    blocked: bool,
    /// Hit with a tooltip under the pointer: (owner, id, since, hidden by a click).
    tip: Option<(usize, u32, f64, bool)>,
    /// A slider being dragged: its hit, while the mouse is captured.
    scrub: Option<Hit>,
}

pub struct App {
    pub hwnd: HWND,
    /// False for the self-test and renders, which never show a window.
    interactive: bool,
    started: Instant,
    pub settings: Settings,
    /// The panels, in their default order (see `modules::all`).
    pub modules: Vec<Box<dyn Module>>,
    /// The clickable areas of the last frame drawn.
    hits: Vec<Hit>,
    gfx: Gfx,

    // --- placement
    scale: f32,
    origin: (i32, i32),
    /// Centre of the notch along its edge, in canvas DIPs.
    anchor: f32,
    /// The taskbar's edge on the notch's monitor, if it is top or bottom.
    taskbar_edge: Option<crate::store::Edge>,

    // --- shape
    /// (along the edge, away from it, corner radius) now, and its velocity.
    size: (f32, f32, f32),
    velocity: (f32, f32, f32),
    /// Gap between the notch and the screen edge (the floating Pill and the
    /// dropped Time capsule), eased toward `float_target()`.
    float_gap: f32,
    /// The mode drawn last, the one before it, and when it changed: content
    /// cross-fades on that clock, so it never dims and brightens again as
    /// the shape settles.
    shown_mode: layout::Mode,
    previous_mode: layout::Mode,
    mode_at: f64,
    /// Where the resting content was last drawn, to fade it out from there.
    resting_goal: Rect,
    /// Seconds to use instead of the real clock (motion renders).
    clock: Option<f64>,

    // --- panel
    open: bool,
    tab: usize,
    switch: Switch,
    /// The tab highlight's x offset in the bar and when it last moved.
    tab_glide: (f32, f64),
    tab_bar: Rect,
    close_at: Option<f64>,
    keyboard: Option<usize>,
    /// Accumulated wheel delta, last switch time, last wheel time.
    wheel: (f32, f64, f64),

    // --- pointer and right-drag
    pointer: Pointer,
    right_press: Option<POINT>,
    dragging: bool,

    // --- toasts
    queue: VecDeque<Toast>,
    showing: Option<Showing>,
    /// The last prayer reminder, followed up on until answered.
    follow_up: Option<follow_up::FollowUp>,
    /// Ctrl+Alt+W answers it (registered only while one is pending).
    hotkey_registered: bool,
    /// The showing toast's picture as a bitmap: (picture address, gfx generation).
    toast_picture: Option<(usize, u32, windows::Win32::Graphics::Direct2D::ID2D1Bitmap)>,

    // --- screen state
    /// A full-screen app has the notch's monitor.
    hidden: bool,
    /// That app owns the display exclusively (a game, presentation mode).
    exclusive: bool,
    maximized_under: bool,
    /// Clicks pass through while making room; a cursor poll opens it.
    passthrough: bool,
    poll_since: Option<f64>,
    visible: bool,

    // --- pacing
    frame_ms: u32,
    last_frame: f64,
    /// The Pill's right-hand glance, 0 hidden .. 1 shown, and when last
    /// stepped.
    glance_fade: (f32, f64),
    /// The glance last shown, kept so it can fade out after it ends.
    glance_last: Option<crate::modules::Glance>,
    /// An acknowledged adhan is still playing out its minimum or fading.
    adhan_finishing: bool,

    overlay: Option<crate::overlay::NotificationOverlay>,
    settings_window: Option<crate::settings_window::SettingsWindow>,
    pub after: Vec<After>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Run `f` on the app, unless it does not exist or is already in use.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(f)))
}

/// Leak the app on exit: releasing Direct2D and WinRT objects from a
/// thread-local destructor while the process tears down is not safe.
pub fn shutdown() {
    APP.with(|cell| {
        if let Ok(mut app) = cell.try_borrow_mut() {
            std::mem::forget(app.take());
        }
    });
}

fn register_class(name: windows::core::PCWSTR) -> Result<HINSTANCE> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(input::wndproc),
            hInstance: instance,
            lpszClassName: name,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassExW(&class);
        Ok(instance)
    }
}

impl App {
    /// Create the notch. `interactive` false makes a hidden one for the
    /// self-test and renders, under its own window class so nothing (the
    /// uninstaller included) mistakes it for the running app.
    pub fn create(interactive: bool) -> Result<()> {
        let class_name = HSTRING::from(if interactive { crate::identity::NOTCH_CLASS.to_owned() } else { format!("{}.Test", crate::identity::NOTCH_CLASS) });
        let class = windows::core::PCWSTR(class_name.as_ptr());
        let instance = register_class(class)?;
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                w!("Waqt"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                instance,
                None,
            )?
        };
        let _ = crate::prayer::onboarding::recover_pending();
        let settings = Settings::load();
        crate::time::set_twelve_hour(settings.clock12);
        sound::set(settings.sound);
        let modules = modules::all(hwnd);
        let tab = modules.iter().position(|m| m.has_tab()).unwrap_or(0);
        let mut app = App {
            hwnd,
            interactive,
            gfx: Gfx::new(1, 1)?,
            modules,
            settings,
            hits: Vec::new(),
            started: Instant::now(),
            scale: 1.0,
            origin: (0, 0),
            anchor: CANVAS.0 / 2.0,
            taskbar_edge: None,
            size: (56.0, 24.0, 6.0),
            velocity: (0.0, 0.0, 0.0),
            float_gap: 0.0,
            shown_mode: layout::Mode::Resting,
            previous_mode: layout::Mode::Resting,
            mode_at: -10.0,
            resting_goal: Rect::default(),
            clock: None,
            open: false,
            tab,
            switch: Switch { shown: tab, previous: tab, at: -10.0, direction: 1.0 },
            tab_glide: (0.0, -10.0),
            tab_bar: Rect::default(),
            close_at: None,
            keyboard: None,
            wheel: (0.0, -10.0, -10.0),
            pointer: Pointer { at: (-1e4, -1e4), left: -10.0, ..Default::default() },
            right_press: None,
            dragging: false,
            queue: VecDeque::new(),
            showing: None,
            toast_picture: None,
            follow_up: None,
            hotkey_registered: false,
            hidden: false,
            exclusive: false,
            maximized_under: false,
            passthrough: false,
            poll_since: None,
            visible: false,
            frame_ms: 0,
            last_frame: 0.0,
            glance_fade: (0.0, 0.0),
            glance_last: None,
            adhan_finishing: false,
            overlay: crate::overlay::NotificationOverlay::create().ok(),
            settings_window: None,
            after: Vec::new(),
        };
        app.place();
        if interactive {
            screen::watch_foreground();
            unsafe { SetTimer(hwnd, TIMER_TICK, 1000, None) };
            tray::add(hwnd);
        }
        app.tick();
        app.sync_visibility();
        app.request_frame();
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        with_app(|a| a.frame());
        if interactive {
            with_app(|a| a.start_onboarding_if_needed());
        }
        Ok(())
    }

    /// Seconds since the app started.
    fn now(&self) -> f64 {
        self.clock.unwrap_or_else(|| self.started.elapsed().as_secs_f64())
    }

    // ----------------------------------------------------------- panels

    /// Call panel `i` with a fresh `Ctx`, then carry out what it asked for.
    pub fn call<R>(&mut self, i: usize, f: impl FnOnce(&mut dyn Module, &mut Ctx) -> R) -> R {
        let (mut toasts, mut open_tab, mut switch_tab, mut keyboard, mut close, mut tray_menu) = (Vec::new(), None, None, None, false, false);
        let open = self.open && self.tab == i;
        let result = {
            let mut ctx = Ctx {
                module: i,
                showing: self.tab,
                notch_open: self.open,
                open,
                hidden: self.hidden,
                now: Now::get(),
                settings: &mut self.settings,
                hwnd: self.hwnd,
                close: &mut close,
                keyboard: &mut keyboard,
                open_tab: &mut open_tab,
                switch_tab: &mut switch_tab,
                toasts: &mut toasts,
                tray_menu: &mut tray_menu,
            };
            f(self.modules[i].as_mut(), &mut ctx)
        };
        // A switched-off panel stays quiet, unless it is a background
        // service such as the prayer reminders.
        let shown = self.panel_on(i);
        let may_speak = crate::identity::accepts_background_output(shown, self.modules[i].background_service());
        if may_speak {
            for toast in toasts {
                self.push_toast(toast);
            }
            if let Some(tab) = open_tab {
                let title = self.modules[tab].title();
                self.settings.hidden_panels.retain(|t| t != title);
                self.tab = tab;
                self.open = true;
                self.close_at = Some(self.now() + 2.5);
            }
            // Never while the user types in another panel.
            if let Some(tab) = switch_tab.filter(|_| self.open && self.keyboard.is_none()) {
                if self.tab != tab {
                    self.modules[self.tab].blur();
                    self.tab = tab;
                }
            }
        }
        match keyboard {
            Some(true) => self.take_keyboard(i),
            Some(false) => self.drop_keyboard(),
            None => {}
        }
        if close {
            self.drop_keyboard();
            self.open = false;
            self.close_at = None;
            // The pointer is still over the button that closed it.
            self.pointer.blocked = true;
        }
        if tray_menu {
            self.after.push(After::TrayMenu);
        }
        self.request_frame();
        result
    }

    /// Panel `i` is switched on (Prayer Times always is; panels without a
    /// tab are services and always run).
    fn panel_on(&self, i: usize) -> bool {
        let m = &self.modules[i];
        if m.opt_in() {
            return self.settings.extra.get(&opt_in_key(m.title())).is_some_and(|v| v == "1");
        }
        !m.has_tab() || m.resting_notch() || !self.settings.panel_hidden(m.title())
    }

    /// Every panel with a tab, in the order the user arranged them.
    fn tab_order(&self) -> Vec<usize> {
        let order = &self.settings.tab_order;
        let mut panels: Vec<usize> = (0..self.modules.len()).filter(|&i| self.modules[i].has_tab()).collect();
        let rank = |i: usize| order.iter().position(|t| t == self.modules[i].title()).unwrap_or(order.len() + i);
        panels.sort_by_key(|&i| rank(i));
        panels
    }

    /// The tabs in the bar, in order.
    fn tabs(&self) -> Vec<usize> {
        self.tab_order().into_iter().filter(|&i| self.panel_on(i) && self.modules[i].tab_wanted()).collect()
    }

    fn prayer_index(&self) -> Option<usize> {
        self.modules.iter().position(|m| m.resting_notch())
    }

    /// What the Pill shows beside the time: the chosen module's glance,
    /// while that module is switched on and has something to show.
    fn pill_glance(&self) -> Option<crate::modules::Glance> {
        let title = self.settings.pill_module.title()?;
        let i = self.modules.iter().position(|m| m.title() == title)?;
        if self.panel_on(i) {
            self.modules[i].glance()
        } else {
            None
        }
    }

    fn take_keyboard(&mut self, i: usize) {
        self.keyboard = Some(i);
        self.open = true;
        screen::set_activatable(self.hwnd, true);
    }

    fn drop_keyboard(&mut self) {
        if self.keyboard.take().is_some() {
            screen::set_activatable(self.hwnd, false);
            if !self.pointer.inside {
                self.close_at = Some(self.now() + 0.4);
            }
        }
    }

    /// Once a second, and whenever a worker thread or Windows says time
    /// moved (resume, clock change).
    pub fn tick(&mut self) {
        for i in 0..self.modules.len() {
            self.call(i, |m, c| m.tick(c));
        }
        if !self.tabs().contains(&self.tab) {
            self.tab = self.tabs().first().copied().unwrap_or(0);
        }
        self.check_fullscreen();
        self.follow_up_tick();
        self.heal();
        // Lets the player go once the adhan has finished by itself.
        let _ = sound::adhan_playing();
        self.update_make_room();
        // The clock and countdowns move on. Hidden (a full-screen app, or
        // the notch switched off), nothing is drawn: a reminder or the
        // notch coming back asks for its own frame.
        if self.visible {
            self.request_frame();
        }
    }

    // ----------------------------------------------------------- toasts

    /// Queue a toast. Its sound plays when it appears, never while a
    /// full-screen app keeps it off screen.
    fn push_toast(&mut self, toast: Toast) {
        let now = self.now();
        let kept_off = self.hidden && !self.shows_over_fullscreen(&toast);
        if let Some(showing) = self.showing.as_mut().filter(|s| s.toast.key == toast.key && !kept_off) {
            // A durable reminder is offered again every tick until its frame
            // is acknowledged: the one already on screen is that frame.
            if showing.toast.delivery_token.is_some() && showing.toast.delivery_token == toast.delivery_token {
                return;
            }
            if toast.chime {
                frame::play_toast_sound(&toast);
            }
            showing.until = now + toast.secs as f64;
            showing.toast = toast;
            return;
        }
        let deliver_now = self.hidden && frame::delivers_hidden(&toast) && !self.shows_over_fullscreen(&toast);
        match self.queue.iter_mut().find(|queued| queued.key == toast.key) {
            Some(queued) => *queued = toast,
            None => self.queue.push_back(toast),
        }
        self.sync_visibility();
        if deliver_now {
            self.request_frame();
        }
    }

    /// Whether a reminder may be drawn while a full-screen app hides the
    /// notch: screen-wide styles always; others when the user allows it.
    /// That includes games Windows reports as exclusive full screen: most
    /// of them are composed by Windows today (full-screen optimizations),
    /// so an always-on-top, never-activated window shows over them without
    /// taking focus. A game in true exclusive mode simply does not show it,
    /// and still gets the sound.
    fn shows_over_fullscreen(&self, toast: &Toast) -> bool {
        toast.presentation.as_ref().is_some_and(|p| !p.waiting && (p.style.uses_screen_overlay() || p.over_borderless))
    }

    /// A harmless preview of a reminder style: no schedule, no deadline,
    /// no sound. A newer preview replaces an older one.
    pub fn preview_notification(&mut self, style: crate::notification::NotificationStyle) {
        let preferences = crate::notification::NotificationPreferences::load();
        let presentation = crate::notification::Presentation::preview_with_preferences(style, &preferences);
        let time = crate::time::clock(16, 24);
        let toast = Toast::new("prayer-preview", crate::modules::prayer::MOON, col::ACCENT, "Asr", format!("Time to pray \u{00B7} {time} \u{00B7} Preview"))
            .presentation(presentation);
        self.push_toast(toast);
        self.sync_visibility();
        self.request_frame();
    }

    /// Open the notch on Prayer Times (tray click, settings shortcuts).
    pub fn open_prayer(&mut self) {
        self.acknowledge_reminder();
        let Some(i) = self.prayer_index() else { return };
        self.tab = i;
        self.open = true;
        self.close_at = Some(self.now() + 8.0);
        self.sync_visibility();
        self.request_frame();
    }

    /// Show what the tray menu picked.
    fn tray_choice(&mut self, choice: tray::Choice) {
        match choice {
            tray::Choice::OpenPrayer => self.open_prayer(),
            tray::Choice::Settings => self.open_settings_window(None),
            tray::Choice::StopAdhan => {
                sound::stop_adhan();
                self.acknowledge_reminder();
            }
            tray::Choice::Preview(style) => self.preview_notification(style),
            tray::Choice::CheckUpdates => self.check_updates_now(),
            tray::Choice::About => tray::about(),
            tray::Choice::Quit => self.after.push(After::Quit),
        }
    }

    fn check_updates_now(&mut self) {
        if let Some(i) = self.modules.iter_mut().position(|m| m.as_updates().is_some()) {
            self.call(i, |m, c| m.action(modules::update::A_CHECK_NOW, (0.0, 0.0), c));
        }
    }

    /// Toast for something the app itself wants to say.
    fn say(&mut self, title: &str, detail: &str) {
        self.push_toast(Toast::new("waqt", glyph::BELL, col::ACCENT, title, detail).secs(4.0));
    }
}

/// Run what the window procedure put off. Called with the app released.
fn run_after(list: Vec<After>) {
    for item in list {
        match item {
            After::TrayMenu => {
                let Some((hwnd, playing)) = with_app(|a| (a.hwnd, sound::adhan_active())) else {
                    continue;
                };
                if let Some(choice) = tray::menu(hwnd, playing) {
                    with_app(|a| a.tray_choice(choice));
                    // The choice may itself have put work off (Quit).
                    if let Some(more) = with_app(|a| std::mem::take(&mut a.after)) {
                        run_after(more);
                    }
                }
            }
            After::Quit => {
                if let Some(hwnd) = with_app(|a| a.hwnd) {
                    log::debug("quit");
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
        }
    }
}
