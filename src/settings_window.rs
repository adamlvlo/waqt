//! Waqt's dedicated settings window.
//!
//! A normal top-level window (not the layered notch) with custom chrome:
//! three green window controls, a left sidebar and one page per area. It
//! draws with the same `Gfx` as the notch, into an opaque frame that is
//! copied to the window in WM_PAINT, so it looks the same on Windows 10
//! (no Mica) and 11.
//!
//! The window owns no settings. It draws a `Model` snapshot that the app
//! builds, and every click becomes a `Cmd` that the app applies through the
//! same code paths as the notch and tray, so `settings.txt`, `prayer.txt`
//! and `notification-presentation.txt` each keep a single writer.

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
use crate::design::brand;
use crate::gfx::*;
use crate::modules::prayer::{PrayerView, BEFORE, METHODS, NAMES};
use crate::notification::{NotificationPreferences, NotificationStyle, ReducedMotion};
use crate::store::{Edge, NotchStyle, PillModule, PillReading, Sound};

mod anchor;
mod anim;
mod dock;
mod geom;
mod module_pages;

use anchor::{anchor_zone, Anchor, MOVE_GRAB};
use dock::Dock;
use geom::Side;

/// Default and minimum client size, in DIPs.
pub const SIZE: (f32, f32) = (1040.0, 700.0);
pub const MIN: (f32, f32) = (880.0, 600.0);
const SIDEBAR_W: f32 = 248.0;
/// Where the sidebar's navigation starts, below the logo.
const NAV_TOP: f32 = 132.0;
/// Height of the draggable strip along the top of the window.
const CAPTION_H: f32 = 52.0;
const PAD_X: f32 = 40.0;
const TIMER_REFRESH: usize = 1;
const WM_MOUSELEAVE_: u32 = 0x02A3;
/// Posted after a DPI change so the Anchor follows the new scale.
const WM_APP_DPI: u32 = WM_APP + 0x30;
/// While docked: fold into the Dock shortly after the pointer leaves.
const T_AUTOHIDE: usize = 6;
/// Paints while a module row is carried or still settling into place.
const T_REORDER: usize = 7;
/// Posted when a title-strip drag ends, to undo a Windows Snap resize.
const WM_APP_MOVED: u32 = WM_APP + 0x32;
/// Sent by `--dock-capture` to fold the window into the Dock or open it.
pub const WM_APP_CAPTURE: u32 = WM_APP + 0x33;
pub const CAPTURE_COLLAPSE: usize = 1;
pub const CAPTURE_RESTORE: usize = 2;
/// Folded with a picture of the wrong size: draw a fresh one (the app
/// builds the model for this message).
pub const WM_APP_SNAP: u32 = WM_APP + 0x34;
/// How long a notification may stay on screen (seconds), as in the tray.
pub const DURATIONS: [u32; 4] = [3, 8, 20, 30];
/// Reminder visual strength steps, as in the tray.
pub const INTENSITIES: [u8; 3] = [30, 50, 80];

// The locked palette: three greens from the icon, black and white.
const LIME: Color = hex(brand::LIME);
const MID: Color = hex(brand::MID_GREEN);
const GREEN: Color = hex(brand::LEAF_GREEN);
const BLACK: Color = hex(brand::BLACK);
const WHITE: Color = hex(brand::WHITE);
const BG: Color = hex(0x111412);
const SIDEBAR: Color = hex(0x151916);
const CARD: Color = hex(crate::design::color::SURFACE_RAISED);
const WELL: Color = hex(0x070A08);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Overview,
    Prayer,
    Reminders,
    Audio,
    Appearance,
    Notch,
    /// Which modules are on, and nothing else.
    Modules,
    /// One module's own settings, under Modules in the sidebar.
    Module(ModulePage),
    General,
    Privacy,
}

impl Page {
    pub const ALL: [Page; 13] = [
        Page::Overview,
        Page::Prayer,
        Page::Reminders,
        Page::Audio,
        Page::Appearance,
        Page::Notch,
        Page::Modules,
        Page::Module(ModulePage::Prayer),
        Page::Module(ModulePage::Media),
        Page::Module(ModulePage::Water),
        Page::Module(ModulePage::Performance),
        Page::General,
        Page::Privacy,
    ];

    /// Sidebar groups: (heading, pages). Modules carries its own list of
    /// module pages beneath it.
    const GROUPS: [(&'static str, &'static [Page]); 3] = [
        ("", &[Page::Overview, Page::Prayer, Page::Reminders, Page::Audio]),
        ("Personalisation", &[Page::Appearance, Page::Notch, Page::Modules]),
        ("Application", &[Page::General, Page::Privacy]),
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Prayer => "Prayer times",
            Page::Reminders => "Reminders",
            Page::Audio => "Adhan & audio",
            Page::Appearance => "Appearance",
            Page::Notch => "Notch & layout",
            Page::Modules => "Modules",
            Page::Module(m) => m.title(),
            Page::General => "General",
            Page::Privacy => "Privacy",
        }
    }

    /// A file-name-safe name, unique per page (the Prayer times page and
    /// the Prayer Times module share a label).
    pub fn slug(self) -> String {
        match self {
            Page::Module(m) => format!("module_{}", m.title().to_lowercase().replace(' ', "_")),
            p => p.label().to_lowercase().replace([' ', '&'], "_"),
        }
    }

    /// Modules or one of the module pages beneath it.
    pub fn in_modules(self) -> bool {
        matches!(self, Page::Modules | Page::Module(_))
    }

    fn icon(self) -> &'static str {
        match self {
            Page::Overview => "\u{E80F}",
            Page::Prayer => "\u{E708}",
            Page::Reminders => glyph::BELL,
            Page::Audio => "\u{E767}",
            Page::Appearance => "\u{E790}",
            Page::Notch => "\u{E7F4}",
            Page::Modules | Page::Module(_) => "\u{E8A9}",
            Page::General => glyph::SETTINGS,
            Page::Privacy => "\u{E72E}",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Page::Overview => "Your day, centred around salah.",
            Page::Prayer => "Where you are, when Asr starts and which calendar Waqt shows.",
            Page::Reminders => "Which prayers remind you, how early, and how the reminder looks.",
            Page::Audio => "The adhan at prayer time and the chime for early reminders.",
            Page::Appearance => "Clock, motion and how strongly reminders show.",
            Page::Notch => "How Waqt rests on the edge of your screen.",
            Page::Modules => "Choose which panels the notch shows and arrange their tabs. Pick one in the sidebar for its settings.",
            Page::Module(m) => m.subtitle(),
            Page::General => "Startup, data and the app itself.",
            Page::Privacy => "What Waqt may show and keep. Everything stays on this PC.",
        }
    }
}

/// The notch's modules that have a settings page, in tab order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModulePage {
    Prayer,
    Media,
    Water,
    Performance,
}

impl ModulePage {
    pub const ALL: [ModulePage; 4] = [ModulePage::Prayer, ModulePage::Media, ModulePage::Water, ModulePage::Performance];

    /// The module's title, as its notch tab and `Module::title` name it.
    pub fn title(self) -> &'static str {
        match self {
            ModulePage::Prayer => "Prayer Times",
            ModulePage::Media => "Media",
            ModulePage::Water => "Water",
            ModulePage::Performance => "Performance",
        }
    }

    pub fn from_title(title: &str) -> Option<ModulePage> {
        ModulePage::ALL.into_iter().find(|m| m.title() == title)
    }

    /// One line on what the module shows, for its row on Modules.
    fn blurb(self) -> &'static str {
        match self {
            ModulePage::Prayer => "Today\u{2019}s prayers, the next one and its reminder",
            ModulePage::Media => "Whatever is playing on this PC, with its controls",
            ModulePage::Water => "Log what you drink and get a nudge when you fall behind",
            ModulePage::Performance => "Processor and memory at a glance",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            ModulePage::Prayer => "The notch\u{2019}s home panel, always on so reminders reach you.",
            ModulePage::Media => "What is playing on this PC, with its cover and controls.",
            ModulePage::Water => "How much you drink, your bottle and when Waqt nudges you.",
            ModulePage::Performance => "How busy this PC is, with the last minute as a graph.",
        }
    }
}

/// What a click asks the app to do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    Page(Page),
    /// A notch settings action id (`S_*` in app.rs).
    App(u32),
    /// A prayer module action id (`A_*` in modules/prayer.rs).
    Prayer(u32),
    NotifStyle(NotificationStyle),
    NotifSound,
    NotifAnimations,
    NotifOverBorderless,
    NotifFollowUps,
    NotifDuration(u32),
    NotifIntensity(u8),
    NotifMotion(ReducedMotion),
    Preview(NotificationStyle),
    /// Adhan at prayer time on or off.
    NotifAdhan,
    AdhanVolume(u8),
    /// Play the adhan now, or stop it.
    AdhanPreview,
    /// A water panel action id (`A_*` in modules/water.rs).
    Water(u32),
    /// A Media module action id (`A_*` in modules/media.rs).
    Media(u32),
    /// A Performance setting (`A_*` in modules/monitor.rs).
    Performance(u32),
    ChangeLocation,
    /// Show or hide the exact coordinates on the Prayer times page.
    RevealLocation,
    Close,
    Minimize,
    Maximize,
    /// Fold the docked window into the Dock (handled by the window).
    Collapse,
    /// Press on a module row's grip: pick the row up (handled by the window).
    Grip(usize),
    /// Press on a water slider: drag it (handled by the window), sending
    /// `Water(base + step)` for steps 0..=`steps` as it moves.
    Slide { base: u32, steps: u32 },
    /// A carried module row was dropped: put `module`'s tab just before,
    /// or after, `target`'s.
    MoveTab { module: usize, target: usize, after: bool },
}

/// The two resting notch modes, in the order the picker shows them, with
/// the stored style each one maps to.
pub const MODES: [(NotchStyle, &str, &str); 2] = [
    (NotchStyle::Minimal, "Triangle", "A small rounded point with a progress ring"),
    (
        NotchStyle::Pill,
        "Pill",
        "Countdown ring, the time in bold, and one module beside it",
    ),
];

/// Ids of the app's settings actions the window uses (see app.rs).
#[derive(Clone, Copy)]
pub struct AppIds {
    pub style: u32,
    pub edge: u32,
    pub center: u32,
    pub startup: u32,
    pub data: u32,
    pub quit: u32,
    /// Opens the open-source licences.
    pub licences: u32,
    /// Opens the privacy policy.
    pub privacy_policy: u32,
    pub sound: u32,
    pub panel: u32,
    pub clock12: u32,
    pub make_room: u32,
    pub notch_enabled: u32,
    /// First of `PillModule::ALL.len()` ids, one per choice.
    pub pill_module: u32,
    /// First of `PillReading::ALL.len()` ids.
    pub pill_reading: u32,
    pub update_check: u32,
    pub check_now: u32,
    /// + 0 the 12-hour clock, + 1 the 24-hour clock.
    pub clock_format: u32,
    /// + 0 open the notch on Prayer Times, + 1 on the panel picked last.
    pub open_on: u32,
}

/// Everything a frame shows, built fresh by the app for each paint.
pub struct Model {
    pub ids: AppIds,
    pub style: NotchStyle,
    pub edge: Edge,
    /// The taskbar decides the edge, so it is shown rather than offered.
    pub edge_auto: bool,
    pub make_room: bool,
    /// What the Pill shows to the right of the time.
    pub pill_module: PillModule,
    /// What the Pill's Performance line follows.
    pub pill_reading: PillReading,
    pub notch_enabled: bool,
    pub startup: bool,
    pub clock12: bool,
    /// The notch opens on Prayer Times rather than the panel picked last.
    pub open_on_prayer: bool,
    pub sound: Sound,
    /// Check GitHub for a newer Waqt once a day.
    pub update_check: bool,
    /// Result of the last update check, for General.
    pub update_status: String,
    /// (module index, short name, icon, shown)
    pub panels: Vec<(usize, &'static str, &'static str, bool)>,
    pub prayer: Option<PrayerView>,
    pub notif: NotificationPreferences,
    /// The adhan is playing now (the preview button turns into Stop).
    pub adhan_playing: bool,
    /// The water panel's settings, when it exists.
    pub water: Option<crate::modules::water::WaterView>,
    /// The Media module's settings, when it exists.
    pub media: Option<crate::modules::media::MediaView>,
    /// The Performance panel's settings, when it exists.
    pub performance: Option<crate::modules::monitor::PerfView>,
    pub version: &'static str,
}

pub struct SettingsWindow {
    pub hwnd: HWND,
    gfx: Gfx,
    hits: Vec<(Rect, Cmd)>,
    pub page: Page,
    mouse: (f32, f32),
    pressed: Option<Cmd>,
    scroll: f32,
    max_scroll: f32,
    /// Modules is open in the sidebar, listing the module pages.
    modules_open: bool,
    /// The sidebar's navigation, scrolled when the window is too short.
    side_scroll: f32,
    side_max: f32,
    /// Exact coordinates shown on the Prayer times page until the page
    /// changes; hidden by default for privacy.
    reveal_location: bool,
    scale: f32,
    tracking: bool,
    /// The side screen edge the window is docked to, if any.
    attach: Side,
    /// A native (title strip) drag or resize is in progress.
    native_drag: bool,
    /// Size before the current title-strip drag, while Windows Snap must
    /// not resize the window (it docks at its own size instead).
    keep_size: Option<(i32, i32)>,
    /// Where the current title-strip drag last put the window.
    drag_rect: Option<RECT>,
    /// Docked and the pointer has been over the window since: leaving it
    /// folds the window into the Dock.
    autohide_armed: bool,
    /// Offscreen demo render: draw the Anchor's resting mark.
    demo: bool,
    anchor: Anchor,
    dock: Dock,
    reorder: module_pages::Reorder,
    /// A slider being dragged: its track, the command it sends, the last
    /// step sent.
    slide: Option<(Rect, u32, u32, u32)>,
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        self.anchor.destroy();
        self.dock.destroy();
    }
}

/// The step (0..=steps) under x on a slider's hit rect (the track with
/// 10 DIPs of slack each side).
fn slider_step(hit: Rect, steps: u32, x: f32) -> u32 {
    let frac = ((x - hit.x - 10.0) / (hit.w - 20.0).max(1.0)).clamp(0.0, 1.0);
    (frac * steps as f32).round() as u32
}

fn window_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    r
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

fn set_cursor(id: PCWSTR) {
    unsafe {
        if let Ok(c) = LoadCursorW(None, id) {
            SetCursor(c);
        }
    }
}

/// The collapse control, shown top-right while the window is docked.
fn collapse_btn(w: f32) -> Rect {
    Rect::new(w - 46.0, 8.0, 30.0, 30.0)
}

fn class_name() -> PCWSTR {
    w!("WaqtSettingsWindow")
}

fn dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

impl SettingsWindow {
    /// Create and show the window, centred on the monitor under the cursor.
    /// Messages sent during creation reach `wndproc` while the app may be
    /// busy; it answers those without the app.
    pub fn create(page: Page) -> Result<SettingsWindow> {
        unsafe {
            let hinst = GetModuleHandleW(None)?;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wndproc),
                hInstance: hinst.into(),
                lpszClassName: class_name(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: crate::tray::app_icon(32),
                // The page colour, so a part Windows shows before the first
                // paint (or while a resize outruns it) is never a black flash.
                hbrBackground: CreateSolidBrush(COLORREF(0x0012_1411)),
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
                w!("Waqt Settings"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                None,
                None,
                hinst,
                None,
            )?;

            // Keep the DWM shadow (and Windows 11's rounded corners) on a
            // window whose frame we draw ourselves.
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
            let mut window = SettingsWindow {
                hwnd,
                gfx,
                hits: Vec::new(),
                page,
                mouse: (-1e4, -1e4),
                pressed: None,
                scroll: 0.0,
                max_scroll: 0.0,
                modules_open: page.in_modules(),
                side_scroll: 0.0,
                side_max: 0.0,
                reveal_location: false,
                scale: dpi_scale(hwnd),
                tracking: false,
                attach: Side::None,
                native_drag: false,
                keep_size: None,
                drag_rect: None,
                autohide_armed: false,
                demo: false,
                anchor: Anchor::create(hwnd),
                dock: Dock::create(),
                reorder: Default::default(),
                slide: None,
            };
            window.refresh_attach();
            SetTimer(hwnd, TIMER_REFRESH, 1000, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            Ok(window)
        }
    }

    /// An offscreen window model for renders and self-tests (no HWND).
    pub fn offscreen(page: Page, scale: f32) -> Result<SettingsWindow> {
        let gfx = Gfx::new((SIZE.0 * scale) as i32, (SIZE.1 * scale) as i32)?;
        Ok(SettingsWindow {
            hwnd: HWND::default(),
            gfx,
            hits: Vec::new(),
            page,
            mouse: (-1e4, -1e4),
            pressed: None,
            scroll: 0.0,
            max_scroll: 0.0,
            modules_open: page.in_modules(),
            side_scroll: 0.0,
            side_max: 0.0,
            reveal_location: false,
            scale,
            tracking: false,
            attach: Side::None,
            native_drag: false,
            keep_size: None,
            drag_rect: None,
            autohide_armed: false,
            demo: false,
            anchor: Anchor::new(HWND::default()),
            dock: Dock::new(HWND::default()),
            reorder: Default::default(),
            slide: None,
        })
    }

    pub fn show_page(&mut self, page: Page) {
        self.dock_restore();
        if self.page != page {
            self.go(page);
        }
        self.invalidate();
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn invalidate(&self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    /// The control under a client-area point in DIPs, if any.
    fn hit_at(&self, x: f32, y: f32) -> Option<Cmd> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, c)| *c)
    }

    /// Whether a point (DIPs) is on a control; used to tell the draggable
    /// title strip from buttons drawn inside it.
    pub fn is_control_at(&self, x: f32, y: f32) -> bool {
        self.hit_at(x, y).is_some()
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    fn zoomed(&self) -> bool {
        unsafe { IsZoomed(self.hwnd).as_bool() }
    }

    /// Re-read which side edge the window sits flush against.
    /// Fold a docked window into the Dock once the pointer has left it
    /// (checked after a short delay, so brushing the edge doesn't hide it).
    pub(crate) fn arm_autohide(&mut self) {
        self.refresh_attach();
        if self.attach.docked() && !self.demo && !self.dock.collapsed {
            self.autohide_armed = true;
            unsafe {
                SetTimer(self.hwnd, T_AUTOHIDE, 450, None);
            }
        }
    }

    fn autohide_check(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, T_AUTOHIDE);
        }
        self.refresh_attach();
        if !self.autohide_armed || !self.attach.docked() || self.dock.collapsed || self.demo {
            self.autohide_armed = self.autohide_armed && self.attach.docked();
            return;
        }
        let c = cursor();
        let over =
            geom::contains(&window_rect(self.hwnd), c) || (self.anchor_visible() && geom::contains(&window_rect(self.anchor.hwnd), c));
        if over {
            return; // the next WM_MOUSELEAVE re-arms the timer
        }
        let busy = self.native_drag
            || self.anchor_moving()
            || self.zoomed()
            || unsafe { IsIconic(self.hwnd).as_bool() || !IsWindowVisible(self.hwnd).as_bool() }
            || unsafe { GetCapture() == self.hwnd }
            || unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 };
        if busy {
            unsafe {
                SetTimer(self.hwnd, T_AUTOHIDE, 300, None);
            }
            return;
        }
        self.autohide_armed = false;
        self.collapse();
    }

    fn refresh_attach(&mut self) {
        let side = if self.hwnd.is_invalid() || self.zoomed() || self.dock.collapsed {
            Side::None
        } else {
            let r = window_rect(self.hwnd);
            geom::attach_of(&r, &geom::nearest_monitor(&r).work)
        };
        if side != self.attach {
            self.attach = side;
            self.invalidate();
        }
    }

    /// True while the Anchor or Dock animates, or the Anchor carries the
    /// window: the main loop then draws once per display refresh.
    pub fn wants_frames(&self) -> bool {
        self.anchor.wants_frames() || self.dock.wants_frames()
    }

    /// One refresh-paced step of the Anchor and Dock.
    pub fn frame(&mut self) {
        let now = std::time::Instant::now();
        self.anchor_frame(now);
        self.dock_frame(now);
    }

    /// Folded into the Dock: the window itself is hidden.
    pub fn collapsed(&self) -> bool {
        self.dock.collapsed
    }

    /// Whether the Dock's compact card is open (it shows prayer times).
    pub fn dock_card_open(&self) -> bool {
        self.dock.expanded()
    }

    /// Give the Dock card fresh prayer times; redraw it if it is open.
    pub fn set_dock_prayer(&mut self, view: Option<PrayerView>) {
        self.dock.prayer = view;
        if self.dock.expanded() {
            self.dock_redraw();
        }
    }

    /// Offscreen renders of the Anchor and Dock for docs and review: the
    /// window docked to the right edge, the handle revealed and carried,
    /// the folded indicator and the open card. (name, BGRA, width, height)
    pub fn dock_demos(model: &Model, scale: f32) -> Vec<(&'static str, Vec<u8>, i32, i32)> {
        let mut out = Vec::new();
        if let Ok(mut w) = SettingsWindow::offscreen(Page::Overview, scale) {
            w.demo = true;
            w.attach = Side::Right;
            w.render(model);
            w.finish_offscreen();
            let (pw, ph) = w.size_px();
            out.push(("settings_docked_right", w.pixels(), pw, ph));
        }
        for (name, carrying) in [("anchor_revealed", false), ("anchor_carrying", true)] {
            if let Some((px, pw, ph)) = anchor::demo(scale, carrying) {
                out.push((name, px, pw, ph));
            }
        }
        for (name, card) in [("dock_indicator", false), ("dock_card", true)] {
            if let Some((px, pw, ph)) = dock::demo(scale, card, model.prayer.as_ref()) {
                out.push((name, px, pw, ph));
            }
        }
        out
    }

    /// Whether `hwnd` is this window's Anchor or Dock surface.
    pub fn owns_surface(&self, hwnd: HWND) -> bool {
        !hwnd.is_invalid() && (hwnd == self.anchor.hwnd || hwnd == self.dock.hwnd)
    }

    /// A message for the Anchor or Dock surface.
    pub fn surface_message(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        if hwnd == self.anchor.hwnd {
            self.anchor_msg(msg, wp, lp)
        } else if hwnd == self.dock.hwnd {
            self.dock_msg(msg, wp, lp)
        } else {
            None
        }
    }

    /// Open `page`. Modules opens its list of module pages in the sidebar;
    /// clicking Modules again while on it folds the list away, and leaving
    /// the module pages folds it too.
    fn go(&mut self, page: Page) {
        if page == Page::Modules && self.page == Page::Modules {
            self.modules_open = !self.modules_open;
        } else {
            self.modules_open = page.in_modules();
        }
        if self.page != page {
            self.page = page;
            self.scroll = 0.0;
            self.reveal_location = false;
        }
    }

    /// Render one frame of `model` into the window's buffer.
    pub fn render(&mut self, model: &Model) {
        let (w, h) = (self.gfx.pw as f32 / self.scale, self.gfx.ph as f32 / self.scale);
        let (attach, mark) = (self.attach, self.demo || (!self.hwnd.is_invalid() && !self.zoomed()));
        self.hits.clear();
        let g = &mut self.gfx;
        g.begin(self.scale);
        g.fill_rect(Rect::new(0.0, 0.0, w, h), BG);
        let mut p = Painter {
            g,
            hits: &mut self.hits,
            mouse: self.mouse,
            pressed: self.pressed,
            clip: Rect::new(0.0, 0.0, w, h),
            reveal_location: self.reveal_location,
            reorder: &mut self.reorder,
            sliding: self.slide.map(|(track, ..)| (track, self.mouse.0)),
        };
        let side = Rect::new(0.0, 0.0, SIDEBAR_W, h);
        let nav_h = sidebar(&mut p, side, self.page, model, self.modules_open, self.side_scroll);
        self.side_max = (nav_h - (h - NAV_TOP)).max(0.0);
        self.side_scroll = self.side_scroll.clamp(0.0, self.side_max);

        let content = Rect::new(SIDEBAR_W, 0.0, w - SIDEBAR_W, h);
        p.clip = content;
        p.g.push_clip(content);
        let top = 34.0 - self.scroll;
        let body = Rect::new(content.x + PAD_X, top, content.w - PAD_X * 2.0, 10_000.0);
        let end = page(&mut p, body, self.page, model);
        p.g.pop_clip();
        // Fade content scrolling under the title strip.
        let height = end - top + 36.0;
        self.max_scroll = (height - h).max(0.0);
        if self.scroll > 0.0 {
            for i in 0..12 {
                let k = i as f32 / 12.0;
                p.g.fill_rect(Rect::new(content.x, i as f32 * 2.0, content.w, 2.0), BG.with_a(1.0 - k));
            }
        }
        if self.max_scroll > 0.0 {
            let track = h - 24.0;
            let thumb = (h / (height)).clamp(0.1, 1.0) * track;
            let y = 12.0 + (track - thumb) * (self.scroll / self.max_scroll);
            p.g.fill_rr(Rect::new(w - 7.0, y, 3.0, thumb), 1.5, WHITE.with_a(0.16));
        }
        p.clip = Rect::new(0.0, 0.0, w, h);
        dock_chrome(&mut p, w, h, attach, mark);
        self.scroll = self.scroll.clamp(0.0, self.max_scroll);
    }

    pub fn pixels(&self) -> Vec<u8> {
        self.gfx.pixels()
    }

    pub fn size_px(&self) -> (i32, i32) {
        (self.gfx.pw, self.gfx.ph)
    }

    /// Scroll an offscreen page to its end (for `--render-settings`).
    /// False when the page fits without scrolling.
    pub fn scroll_to_end(&mut self) -> bool {
        self.scroll = self.max_scroll;
        self.max_scroll > 0.0
    }

    pub fn finish_offscreen(&mut self) {
        self.gfx.end_offscreen();
    }

    /// Draw straight to the window (outside WM_PAINT) and mark it painted.
    fn paint_now(&mut self, model: Option<&Model>) {
        let Some(m) = model else { return };
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let (pw, ph) = ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
            self.scale = dpi_scale(self.hwnd);
            let _ = self.gfx.resize(pw, ph);
            self.render(m);
            let hdc = GetDC(self.hwnd);
            self.gfx.end_and_blit(hdc);
            ReleaseDC(self.hwnd, hdc);
            let _ = ValidateRect(self.hwnd, None);
        }
        self.uncover();
    }

    /// Draw the hidden window offscreen at the size it will come back at,
    /// for the Dock to grow into.
    fn fresh_snapshot(&mut self, model: Option<&Model>) {
        let Some(m) = model else { return };
        if !self.dock.collapsed {
            return;
        }
        let r = window_rect(self.hwnd);
        let (pw, ph) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        self.scale = dpi_scale(self.hwnd);
        if self.gfx.resize(pw, ph).is_err() {
            return;
        }
        self.render(m);
        self.gfx.end_offscreen();
        self.dock.fresh = Some((pw as u32, ph as u32, self.gfx.pixels()));
        let _ = self.gfx.resize(1, 1);
    }

    /// The window has just painted: if the Dock grew into it and still
    /// covers it, let the compositor show the window's frame (two passes,
    /// so it is on screen and not just queued), then take the Dock away.
    /// Hiding it sooner leaves a frame with neither.
    fn uncover(&mut self) {
        if self.dock.lingering() && unsafe { IsWindowVisible(self.hwnd) }.as_bool() {
            unsafe {
                let _ = DwmFlush();
                let _ = DwmFlush();
            }
            self.dock.finish_linger();
        }
    }

    /// Handle a window message (the app has already built the model for
    /// WM_PAINT and WM_SIZE). Returns the reply, and a command to apply.
    pub fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, model: Option<&Model>) -> (Option<LRESULT>, Option<Cmd>) {
        let pos = |lp: LPARAM, s: f32| {
            let x = (lp.0 & 0xFFFF) as i16 as f32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
            (x / s, y / s)
        };
        unsafe {
            match msg {
                WM_APP_SNAP => {
                    self.fresh_snapshot(model);
                    (Some(LRESULT(0)), None)
                }
                WM_APP_CAPTURE => {
                    match wp.0 {
                        CAPTURE_COLLAPSE => self.collapse(),
                        CAPTURE_RESTORE => self.dock_restore(),
                        _ => {}
                    }
                    (Some(LRESULT(0)), None)
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(self.hwnd, &mut ps);
                    let mut rc = RECT::default();
                    let _ = GetClientRect(self.hwnd, &mut rc);
                    let (pw, ph) = ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
                    self.scale = dpi_scale(self.hwnd);
                    let _ = self.gfx.resize(pw, ph);
                    if let Some(m) = model {
                        self.render(m);
                        self.gfx.end_and_blit(hdc);
                    }
                    let _ = EndPaint(self.hwnd, &ps);
                    // The window is on screen now: the dock that grew into
                    // it can go, once the compositor has shown this frame
                    // (hiding it sooner leaves one frame with neither).
                    self.uncover();
                    (Some(LRESULT(0)), None)
                }
                WM_TIMER if wp.0 == T_REORDER => {
                    if self.reorder.held.is_none() && !self.reorder.moving {
                        let _ = KillTimer(self.hwnd, T_REORDER);
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_TIMER if wp.0 == T_AUTOHIDE => {
                    self.autohide_check();
                    (Some(LRESULT(0)), None)
                }
                WM_SIZE if wp.0 as u32 != SIZE_MINIMIZED && model.is_some() => {
                    // Draw the new size right away, inside the resize, so
                    // the window never shows a stretched or empty frame
                    // while it waits for WM_PAINT.
                    self.paint_now(model);
                    (Some(LRESULT(0)), None)
                }
                WM_SIZE | WM_TIMER => {
                    if msg == WM_SIZE && wp.0 as u32 == SIZE_MINIMIZED {
                        self.anchor_hide_now();
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_NCMOUSEMOVE => {
                    self.anchor_pointer_left();
                    (None, None)
                }
                WM_ACTIVATE => {
                    let active = (wp.0 & 0xFFFF) as u32 != WA_INACTIVE;
                    if !active && self.anchor_moving() && HWND(lp.0 as _) != self.anchor.hwnd {
                        // Focus went elsewhere mid-move (Alt+Tab, UAC, a
                        // toast): put the window back.
                        self.anchor_cancel();
                    }
                    (None, None)
                }
                WM_CANCELMODE => {
                    self.anchor_cancel();
                    (None, None)
                }
                WM_ENTERSIZEMOVE => {
                    self.native_drag = true;
                    self.keep_size = None;
                    self.drag_rect = None;
                    self.anchor_hide_now();
                    (None, None)
                }
                WM_MOVING => {
                    // Title-strip drag: the same side-edge magnet as the
                    // Anchor, applied to the rect Windows proposes.
                    let r = &mut *(lp.0 as *mut RECT);
                    if self.keep_size.is_none() && !self.zoomed() {
                        self.keep_size = Some((geom::w(r), geom::h(r)));
                    }
                    let mon = geom::monitor_at(cursor());
                    let (m, _) = geom::magnet(*r, mon.work, (anchor::SNAP * mon.scale) as i32);
                    *r = m;
                    self.drag_rect = Some(m);
                    (Some(LRESULT(1)), None)
                }
                WM_EXITSIZEMOVE => {
                    self.native_drag = false;
                    self.arm_autohide();
                    if self.keep_size.is_some() {
                        let _ = PostMessageW(self.hwnd, WM_APP_MOVED, WPARAM(0), LPARAM(0));
                    }
                    self.refresh_attach();
                    (None, None)
                }
                WM_WINDOWPOSCHANGING => {
                    // Windows Snap (dragging to a screen edge) would resize
                    // the window to half the screen; keep its size so it
                    // docks to the side instead. Maximising still works.
                    let wp = &mut *(lp.0 as *mut WINDOWPOS);
                    if let Some((w, h)) = self.keep_size {
                        if (wp.flags.0 & SWP_NOSIZE.0) == 0 && !self.zoomed() && (wp.cx, wp.cy) != (w, h) {
                            wp.cx = w;
                            wp.cy = h;
                        }
                    }
                    (None, None)
                }
                WM_APP_MOVED => {
                    let dropped = self.drag_rect.take();
                    if self.keep_size.take().is_some() && !self.zoomed() {
                        // Windows Snap may also have moved it (to the top of
                        // the screen): put it back where it was dropped.
                        let r = window_rect(self.hwnd);
                        let at = dropped.map_or(r, |d| geom::at(&r, d.left, d.top));
                        let mon = geom::monitor_at(cursor());
                        let (m, _) = geom::magnet(at, mon.work, (anchor::SNAP * mon.scale) as i32);
                        let m = geom::clamp_into(m, mon.work);
                        if (m.left, m.top) != (r.left, r.top) {
                            let _ = SetWindowPos(self.hwnd, None, m.left, m.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                        }
                    }
                    self.refresh_attach();
                    self.arm_autohide();
                    (Some(LRESULT(0)), None)
                }
                WM_WINDOWPOSCHANGED => {
                    if self.anchor_visible() && !self.anchor_moving() {
                        self.anchor_reposition();
                    }
                    if !self.native_drag && !self.anchor_moving() {
                        self.refresh_attach();
                    }
                    (None, None)
                }
                WM_DISPLAYCHANGE => {
                    self.anchor_cancel();
                    self.refresh_attach();
                    self.dock_monitors_changed();
                    (None, None)
                }
                WM_APP_DPI => {
                    self.scale = dpi_scale(self.hwnd);
                    self.anchor_reposition();
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_MOUSEMOVE if self.slide.is_some() => {
                    self.mouse = pos(lp, self.scale);
                    self.invalidate();
                    let Some((track, base, steps, last)) = self.slide else { return (Some(LRESULT(0)), None) };
                    let step = slider_step(track, steps, self.mouse.0);
                    if step == last {
                        return (Some(LRESULT(0)), None);
                    }
                    self.slide = Some((track, base, steps, step));
                    (Some(LRESULT(0)), Some(Cmd::Water(base + step)))
                }
                WM_MOUSEMOVE => {
                    self.mouse = pos(lp, self.scale);
                    if self.attach.docked() && !self.autohide_armed && !self.demo {
                        self.autohide_armed = true;
                    }
                    if !self.tracking {
                        crate::win::track_mouse_leave(self.hwnd);
                        self.tracking = true;
                    }
                    let mut rc = RECT::default();
                    let _ = GetClientRect(self.hwnd, &mut rc);
                    if anchor_zone(rc.right as f32 / self.scale).contains(self.mouse.0, self.mouse.1) {
                        self.anchor_reveal();
                    } else {
                        self.anchor_pointer_left();
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_MOUSELEAVE_ => {
                    self.tracking = false;
                    if self.autohide_armed {
                        SetTimer(self.hwnd, T_AUTOHIDE, 450, None);
                    }
                    self.mouse = (-1e4, -1e4);
                    self.anchor_pointer_left();
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_LBUTTONDOWN => {
                    if self.anchor_keyboard() {
                        // A keyboard carry ends with a click anywhere.
                        self.anchor_place();
                        return (Some(LRESULT(0)), None);
                    }
                    self.mouse = pos(lp, self.scale);
                    self.pressed = self.hit_at(self.mouse.0, self.mouse.1);
                    if self.pressed.is_some() {
                        SetCapture(self.hwnd);
                    }
                    // A grip picks its row up at once; it follows the
                    // pointer until the button is let go.
                    if let Some(Cmd::Grip(module)) = self.pressed {
                        self.pressed = None;
                        self.reorder.pick_up(module, self.mouse.1);
                        SetTimer(self.hwnd, T_REORDER, 15, None);
                    }
                    // A slider moves to the press and follows the drag.
                    if let Some(Cmd::Slide { base, steps }) = self.pressed {
                        self.pressed = None;
                        let track = self.hits.iter().rev().find(|(r, c)| r.contains(self.mouse.0, self.mouse.1) && *c == Cmd::Slide { base, steps }).map(|(r, _)| *r);
                        if let Some(track) = track {
                            let step = slider_step(track, steps, self.mouse.0);
                            self.slide = Some((track, base, steps, step));
                            self.invalidate();
                            return (Some(LRESULT(0)), Some(Cmd::Water(base + step)));
                        }
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_CAPTURECHANGED if self.reorder.held.is_some() && HWND(lp.0 as _) != self.hwnd => {
                    // Capture taken away (Alt+Tab, a dialog): the row goes
                    // back where it was.
                    self.reorder.cancel();
                    self.invalidate();
                    (None, None)
                }
                WM_LBUTTONUP if self.slide.is_some() => {
                    self.mouse = pos(lp, self.scale);
                    self.slide = None;
                    let _ = ReleaseCapture();
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_LBUTTONUP if self.reorder.held.is_some() => {
                    self.mouse = pos(lp, self.scale);
                    let dropped = self.reorder.put_down();
                    let _ = ReleaseCapture();
                    self.invalidate();
                    (Some(LRESULT(0)), dropped)
                }
                WM_LBUTTONUP => {
                    self.mouse = pos(lp, self.scale);
                    let _ = ReleaseCapture();
                    let pressed = self.pressed.take();
                    let here = self.hit_at(self.mouse.0, self.mouse.1);
                    self.invalidate();
                    match (pressed, here) {
                        (Some(a), Some(b)) if a == b => {
                            if let Cmd::Page(p) = a {
                                self.go(p);
                                (Some(LRESULT(0)), None)
                            } else if a == Cmd::RevealLocation {
                                self.reveal_location = !self.reveal_location;
                                (Some(LRESULT(0)), None)
                            } else if a == Cmd::Collapse {
                                self.collapse();
                                (Some(LRESULT(0)), None)
                            } else {
                                (Some(LRESULT(0)), Some(a))
                            }
                        }
                        _ => (Some(LRESULT(0)), None),
                    }
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
                    // The wheel scrolls whichever side the pointer is over.
                    if self.mouse.0 < SIDEBAR_W {
                        self.side_scroll = (self.side_scroll - delta / 120.0 * 56.0).clamp(0.0, self.side_max);
                    } else {
                        self.scroll = (self.scroll - delta / 120.0 * 56.0).clamp(0.0, self.max_scroll);
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                WM_KEYDOWN => {
                    let vk = wp.0 as u16;
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    if self.anchor_moving() {
                        match VIRTUAL_KEY(vk) {
                            VK_ESCAPE => self.anchor_cancel(),
                            VK_RETURN => self.anchor_place(),
                            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if self.anchor_keyboard() => {
                                let step = if shift {
                                    1.0
                                } else if ctrl {
                                    48.0
                                } else {
                                    12.0
                                };
                                let (dx, dy) = match VIRTUAL_KEY(vk) {
                                    VK_LEFT => (-step, 0.0),
                                    VK_RIGHT => (step, 0.0),
                                    VK_UP => (0.0, -step),
                                    _ => (0.0, step),
                                };
                                self.anchor_nudge(dx, dy);
                            }
                            _ => {}
                        }
                        return (Some(LRESULT(0)), None);
                    }
                    // Keyboard alternative to the Anchor: Ctrl+Shift+M picks
                    // the window up; arrows move it; Enter places; Esc
                    // cancels. Ctrl+Shift+D folds it into the Dock.
                    if ctrl && shift && vk == b'M' as u16 {
                        self.anchor_keyboard_move();
                        return (Some(LRESULT(0)), None);
                    }
                    if ctrl && shift && vk == b'D' as u16 {
                        self.collapse();
                        return (Some(LRESULT(0)), None);
                    }
                    if vk == VK_ESCAPE.0 || (ctrl && vk == b'W' as u16) {
                        return (Some(LRESULT(0)), Some(Cmd::Close));
                    }
                    let i = Page::ALL.iter().position(|p| *p == self.page).unwrap_or(0);
                    let next = if ctrl && vk == VK_TAB.0 {
                        let back = GetKeyState(VK_SHIFT.0 as i32) < 0;
                        Some(if back {
                            (i + Page::ALL.len() - 1) % Page::ALL.len()
                        } else {
                            (i + 1) % Page::ALL.len()
                        })
                    } else if vk == VK_DOWN.0 && self.max_scroll > 0.0 {
                        self.scroll = (self.scroll + 40.0).min(self.max_scroll);
                        None
                    } else if vk == VK_UP.0 {
                        self.scroll = (self.scroll - 40.0).max(0.0);
                        None
                    } else {
                        None
                    };
                    if let Some(n) = next {
                        self.go(Page::ALL[n]);
                    }
                    self.invalidate();
                    (Some(LRESULT(0)), None)
                }
                _ => (None, None),
            }
        }
    }
}

// ---------------------------------------------------------------- window proc

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // The whole window is client area; we draw the frame ourselves.
            WM_NCCALCSIZE if wp.0 != 0 => {
                if IsZoomed(hwnd).as_bool() {
                    // A maximised window hangs its frame off the screen:
                    // trim it so nothing is cut off.
                    let p = lp.0 as *mut NCCALCSIZE_PARAMS;
                    let dpi = GetDpiForWindow(hwnd);
                    let pad = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let fx = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + pad;
                    let fy = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + pad;
                    let r = &mut (*p).rgrc[0];
                    r.left += fx;
                    r.right -= fx;
                    r.top += fy;
                    r.bottom -= fy;
                }
                return LRESULT(0);
            }
            WM_NCHITTEST => return LRESULT(hit_test(hwnd, lp) as isize),
            WM_GETMINMAXINFO => {
                let info = lp.0 as *mut MINMAXINFO;
                let s = dpi_scale(hwnd);
                (*info).ptMinTrackSize = POINT {
                    x: (MIN.0 * s) as i32,
                    y: (MIN.1 * s) as i32,
                };
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let (mut x, mut y) = (r.left, r.top);
                // Mid-carry: keep the grab point under the pointer.
                if let Some((gx, gy)) = MOVE_GRAB.with(|g| g.get()) {
                    let s = (wp.0 & 0xFFFF) as f32 / 96.0;
                    let c = cursor();
                    x = c.x - (gx * s).round() as i32;
                    y = c.y - (gy * s).round() as i32;
                }
                let _ = SetWindowPos(hwnd, None, x, y, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = PostMessageW(hwnd, WM_APP_DPI, WPARAM(0), LPARAM(0));
                return LRESULT(0);
            }
            WM_CLOSE => {
                // Take the window out of the app, then destroy it outside
                // the app's borrow.
                let w = with_app(|a| a.take_settings_window(hwnd)).flatten();
                let _ = KillTimer(hwnd, TIMER_REFRESH);
                let _ = DestroyWindow(hwnd);
                drop(w);
                return LRESULT(0);
            }
            _ => {}
        }
        if let Some(Some(r)) = with_app(|a| a.settings_window_message(hwnd, msg, wp, lp)) {
            return r;
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

/// Resize borders, the draggable title strip, and controls inside it.
fn hit_test(hwnd: HWND, lp: LPARAM) -> u32 {
    unsafe {
        let mut p = POINT {
            x: (lp.0 & 0xFFFF) as i16 as i32,
            y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32,
        };
        let _ = ScreenToClient(hwnd, &mut p);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let s = dpi_scale(hwnd);
        let zoomed = IsZoomed(hwnd).as_bool();
        // The Anchor's reveal zone is client area, not a resize border.
        let in_anchor = !zoomed && anchor_zone(rc.right as f32 / s).contains(p.x as f32 / s, p.y as f32 / s);
        if in_anchor {
            return HTCLIENT;
        }
        if !zoomed {
            let b = (6.0 * s) as i32;
            let (l, r, t, bt) = (p.x < b, p.x >= rc.right - b, p.y < b, p.y >= rc.bottom - b);
            match (l, r, t, bt) {
                (true, _, true, _) => return HTTOPLEFT,
                (_, true, true, _) => return HTTOPRIGHT,
                (true, _, _, true) => return HTBOTTOMLEFT,
                (_, true, _, true) => return HTBOTTOMRIGHT,
                (true, ..) => return HTLEFT,
                (_, true, ..) => return HTRIGHT,
                (_, _, true, _) => return HTTOP,
                (.., true) => return HTBOTTOM,
                _ => {}
            }
        }
        let (x, y) = (p.x as f32 / s, p.y as f32 / s);
        let control = with_app(|a| a.settings_window_control_at(hwnd, x, y))
            .flatten()
            // The app is busy: only the window controls are certain.
            .unwrap_or(x < 90.0 && y < 40.0);
        if control {
            HTCLIENT
        } else if y < CAPTION_H {
            HTCAPTION
        } else {
            HTCLIENT
        }
    }
}

// ---------------------------------------------------------------- drawing

struct Painter<'a> {
    g: &'a mut Gfx,
    hits: &'a mut Vec<(Rect, Cmd)>,
    mouse: (f32, f32),
    pressed: Option<Cmd>,
    clip: Rect,
    /// The exact coordinates are shown (they start hidden).
    reveal_location: bool,
    /// Module rows being carried or settling (Modules page).
    reorder: &'a mut module_pages::Reorder,
    /// A slider under the pointer's drag: its track and the pointer's x,
    /// so the knob follows the pointer exactly.
    sliding: Option<(Rect, f32)>,
}

impl Painter<'_> {
    fn hovered(&self, r: Rect) -> bool {
        r.contains(self.mouse.0, self.mouse.1) && self.clip.contains(self.mouse.0, self.mouse.1)
    }

    fn hit(&mut self, r: Rect, cmd: Cmd) {
        // Only the visible part of a scrolled control is clickable.
        let x0 = r.x.max(self.clip.x);
        let y0 = r.y.max(self.clip.y);
        let x1 = r.r().min(self.clip.r());
        let y1 = r.b().min(self.clip.b());
        if x1 > x0 && y1 > y0 {
            self.hits.push((Rect::new(x0, y0, x1 - x0, y1 - y0), cmd));
        }
    }

    fn down(&self, cmd: Cmd) -> bool {
        self.pressed == Some(cmd)
    }

    fn heading(&mut self, s: &str, r: Rect, size: f32) {
        self.g.text_in(Font::Heading, s, r, size, col::TEXT, Weight::Semi, Align::Left);
    }

    fn body(&mut self, s: &str, r: Rect, size: f32, c: Color, weight: Weight) {
        self.g.text_in(Font::Body, s, r, size, c, weight, Align::Left);
    }

    fn card(&mut self, r: Rect) {
        self.g.fill_rr(r, 14.0, CARD);
    }

    fn divider(&mut self, x0: f32, x1: f32, y: f32) {
        self.g.fill_rect(Rect::new(x0, y, x1 - x0, 1.0), WHITE.with_a(0.05));
    }

    /// On/off switch (40Ã—22) centred in `r`; the whole of `row` is clickable.
    fn switch(&mut self, row: Rect, r: Rect, on: bool, cmd: Cmd) {
        let sw = r.centered(40.0, 22.0);
        let hov = self.hovered(row);
        let track = if on {
            GREEN
        } else if hov {
            WHITE.with_a(0.2)
        } else {
            WHITE.with_a(0.14)
        };
        self.g.fill_rr(sw, 11.0, track);
        let kx = if on { sw.r() - 11.0 } else { sw.x + 11.0 };
        self.g.circle(kx, sw.cy(), 8.0, WHITE);
        self.hit(row, cmd);
    }

    /// Segmented control: one selected option drawn in lime.
    fn segmented(&mut self, r: Rect, labels: &[&str], selected: Option<usize>, cmds: &[Cmd]) {
        self.g.fill_rr(r, 10.0, WELL);
        let inner = r.inset(4.0);
        for (i, cell) in inner.columns(labels.len(), 4.0).into_iter().enumerate() {
            let on = selected == Some(i);
            let hov = self.hovered(cell);
            if on {
                self.g.fill_rr(cell, 7.0, LIME);
            } else if hov || self.down(cmds[i]) {
                self.g.fill_rr(cell, 7.0, WHITE.with_a(0.06));
            }
            let (c, w) = if on { (BLACK, Weight::Semi) } else { (col::DIM, Weight::Medium) };
            self.g.text_in(Font::Body, labels[i], cell, 12.5, c, w, Align::Center);
            self.hit(cell, cmds[i]);
        }
    }

    /// A segmented control whose choice was made for the user: the selected
    /// cell sits in a deeper green and nothing takes clicks.
    fn segmented_auto(&mut self, r: Rect, labels: &[&str], selected: Option<usize>) {
        self.g.fill_rr(r, 10.0, WELL);
        let inner = r.inset(4.0);
        for (i, cell) in inner.columns(labels.len(), 4.0).into_iter().enumerate() {
            let on = selected == Some(i);
            if on {
                self.g.fill_rr(cell, 7.0, LIME.lerp(BLACK, 0.62));
            }
            let (c, w) = if on { (LIME, Weight::Semi) } else { (col::FAINT, Weight::Medium) };
            self.g.text_in(Font::Body, labels[i], cell, 12.5, c, w, Align::Center);
        }
    }

    /// Filled or quiet button with a label.
    fn button(&mut self, r: Rect, label: &str, primary: bool, cmd: Cmd) {
        let hov = self.hovered(r);
        let (bg, fg) = if primary {
            (if hov { LIME.lerp(WHITE, 0.15) } else { LIME }, BLACK)
        } else {
            (WHITE.with_a(if hov { 0.12 } else { 0.08 }), col::TEXT)
        };
        let bg = if self.down(cmd) { bg.lerp(BLACK, 0.15) } else { bg };
        self.g.fill_rr(r, 10.0, bg);
        self.g.text_in(Font::Body, label, r, 13.5, fg, Weight::Semi, Align::Center);
        self.hit(r, cmd);
    }

    /// Row with a label (and optional hint) on the left and a switch on the
    /// right. Returns the row's bottom.
    /// A slider: a rounded track filled in lime to `frac`, with a white
    /// knob that follows the pointer while dragged. `steps` + 1 values.
    fn slider(&mut self, track: Rect, frac: f32, base: u32, steps: u32) {
        let grab = track.inset_xy(-10.0, -12.0);
        let dragging = self.sliding.filter(|(r, _)| *r == grab);
        let frac = match dragging {
            Some((r, x)) => ((x - r.x - 10.0) / (r.w - 20.0).max(1.0)).clamp(0.0, 1.0),
            None => frac.clamp(0.0, 1.0),
        };
        let hot = dragging.is_some() || self.hovered(grab);
        let h = if hot { 6.0 } else { 4.0 };
        let bar = Rect::new(track.x, track.cy() - h / 2.0, track.w, h);
        self.g.fill_rr(bar, h / 2.0, WHITE.with_a(0.12));
        self.g.fill_rr(Rect::new(bar.x, bar.y, (bar.w * frac).max(h), h), h / 2.0, LIME);
        let kx = track.x + track.w * frac;
        let r = if dragging.is_some() { 10.0 } else { 9.0 };
        self.g.circle(kx, track.cy() + 1.0, r, hex(0x000000).with_a(0.35));
        self.g.circle(kx, track.cy(), r, WHITE);
        self.hit(grab, Cmd::Slide { base, steps });
    }

    fn switch_row(&mut self, x: f32, w: f32, y: f32, label: &str, hint: &str, on: bool, cmd: Cmd) -> f32 {
        let row = Rect::new(x, y, w, if hint.is_empty() { 50.0 } else { 58.0 });
        if self.hovered(row) {
            self.g.fill_rr(row.inset_xy(-8.0, 3.0), 8.0, WHITE.with_a(0.03));
        }
        let mut text = row;
        let sw = text.cut_right(44.0, 12.0);
        if hint.is_empty() {
            self.body(label, text, 14.0, col::TEXT, Weight::Regular);
        } else {
            self.body(
                label,
                Rect::new(text.x, text.y + 9.0, text.w, 20.0),
                14.0,
                col::TEXT,
                Weight::Regular,
            );
            self.body(
                hint,
                Rect::new(text.x, text.y + 29.0, text.w, 18.0),
                12.5,
                col::FAINT,
                Weight::Regular,
            );
        }
        self.switch(row, sw, on, cmd);
        row.b()
    }
}

/// What the Anchor and Dock add to the window: a discreet resting mark for
/// the Anchor at the top centre, and while docked to a side edge a lime
/// accent on that edge and the collapse control top-right.
fn dock_chrome(p: &mut Painter, w: f32, h: f32, attach: Side, mark: bool) {
    if mark {
        p.g.fill_rr(Rect::new(w / 2.0 - 11.0, 6.0, 22.0, 3.0), 1.5, WHITE.with_a(0.14));
    }
    let accent = LIME.with_a(0.55);
    let x = match attach {
        Side::Left => 1.0,
        Side::Right => w - 1.0,
        Side::None => return,
    };
    p.g.line(x, h * 0.3, x, h * 0.7, accent, 2.0);
    let r = collapse_btn(w);
    let hov = p.hovered(r);
    if hov || p.down(Cmd::Collapse) {
        p.g.fill_rr(r, 8.0, WHITE.with_a(0.08));
    }
    let c = if hov { LIME } else { col::DIM };
    // An arrow into a bar: "tuck the window into this edge".
    let dx = if attach == Side::Left { -1.0 } else { 1.0 };
    let (cx, cy) = (r.cx(), r.cy());
    let bx = cx + dx * 6.0;
    p.g.line(bx, cy - 6.0, bx, cy + 6.0, c, 1.6);
    p.g.line(cx - dx * 6.0, cy, cx + dx * 2.5, cy, c, 1.6);
    let hx = cx + dx * 3.0;
    p.g.line(hx, cy, hx - dx * 4.0, cy - 4.0, c, 1.6);
    p.g.line(hx, cy, hx - dx * 4.0, cy + 4.0, c, 1.6);
    p.hit(r, Cmd::Collapse);
}

/// A small rotated-square marker, the sidebar's and timetable's bullet.
fn diamond(p: &mut Painter, cx: f32, cy: f32, r: f32, fill: Option<Color>, outline: Color, bg: Color) {
    let pts = |k: f32| [(cx, cy - k), (cx + k, cy), (cx, cy + k), (cx - k, cy)];
    match fill {
        Some(c) => p.g.polygon(&pts(r), c),
        None => {
            p.g.polygon(&pts(r), outline);
            p.g.polygon(&pts(r - 1.4), bg);
        }
    }
}

/// Letter-spaced small capitals, as the design's group labels.
/// Letter-spaced caps; returns the x where the text ends.
/// A small label in sentence case (it used to be letter-spaced capitals,
/// which shout and read slower). Returns the x just past it.
fn label(p: &mut Painter, s: &str, x: f32, y: f32, size: f32, c: Color) -> f32 {
    let w = p.g.measure_in(Font::Body, s, size, Weight::Medium);
    p.g.text_in(Font::Body, s, Rect::new(x, y, w + 4.0, size + 6.0), size, c, Weight::Medium, Align::Left);
    x + w
}

/// The sidebar. Its navigation scrolls by `scroll` when the window is too
/// short for it; returns the navigation's full height.
fn sidebar(p: &mut Painter, r: Rect, page: Page, m: &Model, modules_open: bool, scroll: f32) -> f32 {
    p.g.fill_rect(r, SIDEBAR);
    p.g.fill_rect(Rect::new(r.r() - 1.0, r.y, 1.0, r.h), WHITE.with_a(0.04));
    // Window controls, as on a Mac: close, minimise, full screen.
    let lights = [
        (hex(0xFF5F57), "\u{E8BB}", Cmd::Close),
        (hex(0xFEBC2E), "\u{E921}", Cmd::Minimize),
        (hex(0x28C840), "\u{E740}", Cmd::Maximize),
    ];
    let group = Rect::new(14.0, 12.0, 84.0, 30.0);
    let show_glyphs = p.hovered(group);
    for (i, (c, g, cmd)) in lights.into_iter().enumerate() {
        let cx = 28.0 + i as f32 * 24.0;
        let cy = 28.0;
        let c = if p.down(cmd) { c.lerp(BLACK, 0.25) } else { c };
        p.g.circle(cx, cy, 7.5, c);
        if show_glyphs {
            p.g.icon(g, Rect::new(cx - 7.0, cy - 7.0, 14.0, 14.0), 7.0, BLACK.with_a(0.6));
        }
        p.hit(Rect::new(cx - 11.0, cy - 13.0, 22.0, 26.0), cmd);
    }

    // The written Waqt logo (assets/branding/Waqt written.svg), drawn
    // pixel for pixel from a copy pre-rendered for this display scale, so
    // its curves stay smooth (scaling a bitmap down at draw time aliases).
    if let Some((pw, ph, px)) = wordmark(136.0 * p.g.scale) {
        if let Some(bmp) = p.g.make_bitmap(pw, ph, px) {
            let s = p.g.scale;
            let x = ((r.x + 24.0) * s).round() / s;
            let y = (68.0 * s).round() / s;
            p.g.image_rr(&bmp, Rect::new(x, y, pw as f32 / s, ph as f32 / s), 0.0);
        }
    }

    // Navigation, in groups. Modules opens into the list of modules.
    let nav = Rect::new(r.x, NAV_TOP, r.w - 1.0, (r.h - NAV_TOP).max(0.0));
    let outer_clip = p.clip;
    p.clip = nav;
    p.g.push_clip(nav);
    let top = NAV_TOP - scroll;
    let mut ny = top;
    for (gi, (heading, pages)) in Page::GROUPS.iter().enumerate() {
        if !heading.is_empty() {
            ny += if gi == 0 { 0.0 } else { 14.0 };
            label(p, heading, r.x + 20.0, ny, 12.0, hex(0x8A978B));
            ny += 22.0;
        }
        for &pg in pages.iter() {
            let item = Rect::new(r.x + 12.0, ny, r.w - 24.0, 36.0);
            let on = pg == page;
            let parent = pg == Page::Modules;
            let hov = p.hovered(item);
            if on {
                nav_fill(p, item);
            } else if hov {
                p.g.fill_rr(item, 8.0, WHITE.with_a(0.05));
            }
            // An open Modules row reads as a heading: white, not lime.
            let fg = if on && !parent {
                LIME
            } else if parent && modules_open {
                col::TEXT
            } else {
                hex(0xBFC7BF)
            };
            let ink = if on && !parent { LIME } else { hex(0x9AA69A) };
            p.g.icon(pg.icon(), Rect::new(item.x + 11.0, item.cy() - 9.0, 18.0, 18.0), 15.0, ink);
            let text = Rect::new(item.x + 42.0, item.y, item.w - 46.0, item.h);
            p.body(pg.label(), text, 14.0, fg, Weight::Regular);
            if parent {
                let tw = p.g.measure_in(Font::Body, pg.label(), 14.0, Weight::Regular);
                let chevron = if modules_open { "\u{E70D}" } else { "\u{E76C}" };
                let c = if on || hov { LIME } else { hex(0x858C87) };
                p.g.icon(chevron, Rect::new(text.x + tw + 8.0, item.cy() - 7.0, 14.0, 14.0), 10.0, c);
            }
            p.hit(item, Cmd::Page(pg));
            ny += 38.0;
            if parent && modules_open {
                ny = module_list(p, r, ny + 2.0, page, m);
            }
        }
    }
    p.g.pop_clip();
    p.clip = outer_clip;
    // Fade the list where it scrolls under the logo, and where it runs on.
    if scroll > 0.0 {
        for i in 0..8 {
            let k = i as f32 / 8.0;
            p.g.fill_rect(Rect::new(r.x, NAV_TOP + i as f32 * 2.0, r.w - 1.0, 2.0), SIDEBAR.with_a(1.0 - k));
        }
    }
    ny - top + 16.0
}

/// The highlight behind the selected sidebar row.
fn nav_fill(p: &mut Painter, item: Rect) {
    p.g.fill_rr(item, 8.0, hex(0x1B221D));
    p.g.fill_rect(Rect::new(item.x + 8.0, item.y, item.w - 16.0, 1.0), WHITE.with_a(0.04));
}

/// The modules beneath an open Modules row, on a thin line, each marked
/// Off while its panel is hidden. Returns the y below the list.
fn module_list(p: &mut Painter, r: Rect, y: f32, page: Page, m: &Model) -> f32 {
    // The modules the app has, in tab order; all four if it has none yet.
    let mut kids: Vec<(ModulePage, bool)> =
        m.panels.iter().filter_map(|&(_, title, _, shown)| ModulePage::from_title(title).map(|mp| (mp, shown))).collect();
    if kids.is_empty() {
        kids = ModulePage::ALL.iter().map(|&mp| (mp, true)).collect();
    }
    let x = r.x + 12.0;
    let w = r.w - 24.0;
    let line_x = x + 20.0;
    let mut ky = y;
    let n = kids.len() as f32;
    p.g.fill_rect(Rect::new(line_x - 0.5, y + 4.0, 1.0, n * 34.0 - 2.0 - 8.0), WHITE.with_a(0.12));
    for (mp, shown) in kids {
        let item = Rect::new(x, ky, w, 32.0);
        let target = Page::Module(mp);
        let on = page == target;
        let hov = p.hovered(item);
        if on {
            nav_fill(p, item);
            p.g.fill_rr(Rect::new(line_x - 2.0, item.cy() - 8.0, 4.0, 16.0), 2.0, LIME);
        } else if hov {
            p.g.fill_rr(item, 8.0, WHITE.with_a(0.05));
        }
        let fg = if on {
            LIME
        } else if !shown {
            hex(0x858C87)
        } else {
            hex(0xB0B7B2)
        };
        let mut text = Rect::new(item.x + 42.0, item.y, item.w - 54.0, item.h);
        if !shown {
            let off = text.cut_right(28.0, 6.0);
            p.g.text_in(Font::Body, "Off", off, 12.0, hex(0x858C87), Weight::Regular, Align::Right);
        }
        p.body(mp.title(), text, 13.5, fg, Weight::Regular);
        p.hit(item, Cmd::Page(target));
        ky += 34.0;
    }
    ky
}

/// Draw `page` from the top of `r`; returns the y where content ends.
fn page(p: &mut Painter, r: Rect, page: Page, m: &Model) -> f32 {
    // A module page sits under Modules: say so above its title, as a way back.
    let r = if let Page::Module(_) = page {
        module_pages::crumb(p, Rect::new(r.x, r.y - 8.0, r.w, 20.0));
        Rect::new(r.x, r.y + 22.0, r.w, r.h)
    } else {
        r
    };
    p.heading(page.label(), Rect::new(r.x, r.y - 4.0, r.w, 48.0), 38.0);
    p.body(
        page.subtitle(),
        Rect::new(r.x, r.y + 46.0, r.w, 24.0),
        15.0,
        hex(0xA1AEA2),
        Weight::Regular,
    );
    let y = r.y + 96.0;
    match page {
        Page::Overview => overview(p, r.x, r.w, y, m),
        Page::Prayer => {
            let y = location(p, r.x, r.w, y, m);
            prayer(p, r.x, r.w, y + 16.0, m)
        }
        Page::Reminders => notifications(p, r.x, r.w, y, m),
        Page::Audio => audio(p, r.x, r.w, y, m),
        Page::Appearance => appearance(p, r.x, r.w, y, m),
        Page::Notch => notch(p, r.x, r.w, y, m),
        Page::Modules => module_pages::modules(p, r.x, r.w, y, m),
        Page::Module(mp) => module_pages::module(p, mp, r.x, r.w, y, m),
        Page::General => general(p, r.x, r.w, y, m),
        Page::Privacy => privacy(p, r.x, r.w, y, m),
    }
}

fn remaining(secs: i64) -> String {
    let m = (secs + 59) / 60;
    match (m / 60, m % 60) {
        (0, m) => format!("{m}m remaining"),
        (h, 0) => format!("{h}h remaining"),
        (h, m) => format!("{h}h {m}m remaining"),
    }
}

/// The right side of the hero: a horizon, an arc from the previous prayer
/// (left) to the next (right), and the sun or moon at the current time's
/// share of that interval. Drawn per frame from `s`; nothing animates, so
/// the window's one-second refresh is enough.
fn sky_arc(p: &mut Painter, hero: Rect, s: &crate::modules::prayer::SkySpan) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let sx = hero.x + (hero.w * 0.40).max(280.0);
    let (lx, rx) = (sx + 44.0, hero.r() - 62.0);
    let hy = hero.b() - 74.0;
    let (cx, ex) = ((lx + rx) / 2.0, (rx - lx) / 2.0);
    let ey = (hy - (hero.y + 34.0)).min(ex);
    let f = s.progress.clamp(0.0, 1.0);
    let at = |t: f32| {
        let a = -FRAC_PI_2 + PI * t;
        (cx + ex * a.sin(), hy - ey * a.cos())
    };
    let (bx, by) = at(f);

    if s.sun {
        // Daylight pooling on the horizon under the sun, and around it.
        p.g.glow(bx, hy + 6.0, 170.0, 58.0, LIME.with_a(0.20));
        p.g.glow(bx, by, 96.0, 96.0, LIME.with_a(0.16));
    } else {
        // Fixed stars (no twinkle: frames only come on the slow tick).
        const STARS: [(f32, f32, f32); 11] = [
            (0.06, 0.22, 1.0),
            (0.17, 0.62, 0.8),
            (0.26, 0.10, 1.2),
            (0.38, 0.44, 0.8),
            (0.49, 0.18, 1.0),
            (0.58, 0.58, 0.7),
            (0.67, 0.08, 0.9),
            (0.78, 0.34, 1.2),
            (0.88, 0.12, 0.8),
            (0.95, 0.52, 1.0),
            (0.02, 0.70, 0.7),
        ];
        let (w, h) = (hero.r() - sx + 30.0, hy - hero.y - 10.0);
        for (u, v, r) in STARS {
            p.g.circle(sx - 30.0 + u * w, hero.y + 12.0 + v * h, r, WHITE.with_a(0.42));
        }
        p.g.glow(bx, by, 70.0, 70.0, WHITE.with_a(0.07));
    }

    // Faint concentric guides inside the path.
    for k in 1..=3 {
        let t = 1.0 - k as f32 * 0.24;
        p.g.ellipse_arc(cx, hy, ex * t, ey * t, -FRAC_PI_2, PI, WHITE.with_a(0.045), 1.0);
    }

    // Hills on the horizon and the ground below, fading in from the text.
    let (g0, g1) = (sx - 90.0, hero.r() + 2.0);
    let hx = |u: f32| g0 + u * (g1 - g0);
    let segs = [
        ((hx(0.10), hy - 6.0), (hx(0.18), hy - 4.0)),
        ((hx(0.27), hy - 2.0), (hx(0.36), hy - 11.0)),
        ((hx(0.46), hy - 21.0), (hx(0.57), hy - 9.0)),
        ((hx(0.66), hy - 1.0), (hx(0.76), hy - 9.0)),
        ((hx(0.86), hy - 17.0), (hx(0.94), hy - 10.0)),
        ((hx(0.98), hy - 6.0), (g1, hy - 6.0)),
        ((g1, hero.b()), (g1, hero.b() + 2.0)),
        ((g0, hero.b() + 2.0), (g0, hero.b() + 2.0)),
    ];
    if let Some(geo) = p.g.quad_path((g0, hy), &segs, true) {
        let shade = if s.sun { 0.42 } else { 0.5 };
        p.g.fill_geometry_gradient(&geo, (g0, hy), (sx + 40.0, hy), BLACK.with_a(0.0), BLACK.with_a(shade));
    }
    p.g.line(lx - 34.0, hy, lx, hy, WHITE.with_a(0.08), 1.0);
    p.g.line(lx, hy, hero.r(), hy, WHITE.with_a(0.18), 1.0);

    // The path still to come, dotted; the part already travelled, solid.
    let n = ((ex + ey) * PI / 2.0 / 7.0) as usize;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        if t > f + 0.02 {
            let (px, py) = at(t);
            p.g.circle(px, py, 1.1, WHITE.with_a(0.34));
        }
    }
    let trail = if s.sun { LIME } else { WHITE.with_a(0.85) };
    p.g.ellipse_arc(cx, hy, ex, ey, -FRAC_PI_2, PI * f, trail, 2.2);

    // Endpoints on the horizon: passed (filled) and ahead (ring).
    p.g.circle(lx, hy, 4.5, trail);
    p.g.circle(rx, hy, 4.5, hex(0x1A2416));
    p.g.stroke_circle(rx, hy, 4.5, WHITE.with_a(0.7), 1.4);

    // The body.
    if s.sun {
        p.g.glow(bx, by, 30.0, 30.0, LIME.with_a(0.55));
        p.g.circle(bx, by, 10.0, LIME.lerp(WHITE, 0.35));
    } else {
        p.g.circle(bx, by, 21.0, WHITE.with_a(0.05));
        p.g.stroke_circle(bx, by, 21.0, WHITE.with_a(0.10), 1.0);
        p.g.crescent(bx + 2.0, by, 10.5, -0.45, WHITE);
    }

    // Labels: name, clock, and the day when it is not today.
    for (e, ex_, lead) in [(&s.from, lx, true), (&s.to, rx, false)] {
        let r = Rect::new(ex_ - 70.0, hy + 10.0, 140.0, 18.0);
        let name_c = if lead {
            if s.sun {
                LIME
            } else {
                WHITE
            }
        } else {
            hex(0xE5EBE5)
        };
        p.g.text_in(Font::Heading, NAMES[e.index], r, 13.5, name_c, Weight::Semi, Align::Center);
        p.g.text_in(
            Font::Body,
            &e.clock,
            Rect::new(r.x, r.y + 18.0, r.w, 16.0),
            12.0,
            hex(0xB4C1B0),
            Weight::Regular,
            Align::Center,
        );
        let day = match e.day {
            1 => "Tomorrow",
            -1 => "Yesterday",
            _ => "",
        };
        if !day.is_empty() {
            p.g.text_in(
                Font::Body,
                day,
                Rect::new(r.x, r.y + 34.0, r.w, 15.0),
                11.0,
                if e.day == 1 { LIME.with_a(0.9) } else { hex(0x8C9A8A) },
                Weight::Medium,
                Align::Center,
            );
        }
    }
}

fn overview(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    let Some(pv) = &m.prayer else { return no_prayer(p, x, w, y) };
    // The hero: the next prayer beside a sky arc that tracks the time
    // between the previous and the next prayer.
    let hero = Rect::new(x, y, w, 240.0);
    let night = pv.sky.as_ref().is_some_and(|s| !s.sun);
    let (c0, c1) = if night {
        (hex(0x0B110D), hex(0x22321A))
    } else {
        (hex(0x111B13), hex(0x405A20))
    };
    let (g0, g1) = ((hero.x, hero.b()), (hero.r(), hero.y));
    p.g.fill_rr_gradient(hero, 22.0, g0, g1, c0, c1);
    p.g.push_clip_rr(hero, 22.0);
    if let Some(s) = &pv.sky {
        sky_arc(p, hero, s);
    }
    p.g.pop_layer();
    p.g.stroke_rr(hero.inset(0.5), 22.0, hex(0x6E8750).with_a(0.45), 1.0);

    let inner = hero.inset_xy(30.0, 26.0);
    let end = label(p, "Next prayer", inner.x, inner.y, 13.0, hex(0xB7C6AC));
    if pv.next.is_some() && pv.next_day == 1 {
        // Tomorrow's time can differ by a minute from today's row below.
        p.g.circle(end + 8.0, inner.y + 9.0, 2.0, hex(0xB7C6AC).with_a(0.6));
        label(p, "Tomorrow", end + 16.0, inner.y, 13.0, LIME);
    }
    if let Some((i, clock)) = &pv.next {
        p.g.text_in(
            Font::Heading,
            NAMES[*i],
            Rect::new(inner.x - 2.0, inner.y + 26.0, inner.w, 46.0),
            36.0,
            WHITE,
            Weight::Semi,
            Align::Left,
        );
        let (num, suffix) = match clock.split_once(' ') {
            Some((a, b)) => (a.to_owned(), b.to_owned()),
            None => (clock.clone(), String::new()),
        };
        let size = 66.0;
        let nw = p.g.measure_in(Font::Heading, &num, size, Weight::Semi);
        let ty = inner.y + 74.0;
        p.g.text_in(
            Font::Heading,
            &num,
            Rect::new(inner.x - 3.0, ty, nw + 6.0, 80.0),
            size,
            LIME,
            Weight::Semi,
            Align::Left,
        );
        if !suffix.is_empty() {
            p.g.text_in(
                Font::Heading,
                &suffix,
                Rect::new(inner.x + nw + 8.0, ty + 34.0, 60.0, 34.0),
                22.0,
                LIME,
                Weight::Semi,
                Align::Left,
            );
        }
        if let Some(secs) = pv.next_in {
            p.body(
                &remaining(secs),
                Rect::new(inner.x, inner.b() - 24.0, inner.w, 24.0),
                16.0,
                hex(0xCDD9C3),
                Weight::Regular,
            );
        }
    }
    y = hero.b() + 34.0;

    // Today's timetable.
    p.g.text_in(
        Font::Heading,
        "Today's prayers",
        Rect::new(x, y, w, 28.0),
        22.0,
        hex(0xE5EBE5),
        Weight::Semi,
        Align::Left,
    );
    y += 40.0;
    let next = pv.next.as_ref().map(|n| n.0);
    for k in 0..6 {
        let row = Rect::new(x, y, w, 40.0);
        let on = next == Some(k);
        let bg = if on { hex(0x0F120F).lerp(LIME, 0.07) } else { hex(0x0F120F) };
        if on {
            p.g.fill_rr(row, 8.0, LIME.with_a(0.07));
        }
        diamond(
            p,
            row.x + 22.0,
            row.cy(),
            5.0,
            Some(if on { LIME } else { hex(0x536053) }),
            LIME,
            bg,
        );
        let fg = if on { LIME } else { hex(0xC1CBC1) };
        p.body(NAMES[k], Rect::new(row.x + 48.0, row.y, 200.0, row.h), 16.0, fg, Weight::Regular);
        p.g.text_in(
            Font::Body,
            &hhmm(pv.times[k]),
            Rect::new(row.x, row.y, row.w - 24.0, row.h),
            16.0,
            fg,
            Weight::Regular,
            Align::Right,
        );
        y += 40.0;
    }
    y += 22.0;
    let any = [0usize, 2, 3, 4, 5].iter().any(|&k| pv.bells[k]);
    p.g.circle(x + 6.0, y + 9.0, 4.5, if any { GREEN } else { WHITE.with_a(0.25) });
    p.body(
        if any { "Reminders active" } else { "Reminders off" },
        Rect::new(x + 18.0, y, 300.0, 18.0),
        12.5,
        hex(0x879887),
        Weight::Regular,
    );
    p.g.text_in(
        Font::Body,
        &pv.place,
        Rect::new(x, y, w, 18.0),
        12.5,
        hex(0x879887),
        Weight::Regular,
        Align::Right,
    );
    y + 20.0
}

fn audio(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    use crate::notification::ADHAN_VOLUMES;
    // The adhan, for the prayer time itself.
    let card = Rect::new(x, y, w, 18.0 + 62.0 + 58.0 + 56.0 + 12.0);
    p.card(card);
    let c = card.inset_xy(20.0, 18.0);
    let head = Rect::new(c.x, c.y, c.w, 44.0);
    let play = Rect::new(head.r() - 120.0, head.y + 2.0, 120.0, 36.0);
    let label = if m.adhan_playing { "Stop adhan" } else { "Play adhan" };
    p.button(play, label, !m.adhan_playing, Cmd::AdhanPreview);
    p.g.text_in(
        Font::Heading,
        "Adhan at prayer time",
        Rect::new(c.x, c.y, c.w - 130.0, 20.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.body(
        "Recited by Aaqib Azeez. It always plays for at least 10 seconds.",
        Rect::new(c.x, c.y + 22.0, c.w - 130.0, 18.0),
        12.5,
        col::FAINT,
        Weight::Regular,
    );
    let mut ry = c.y + 52.0;
    p.divider(c.x, c.r(), ry);
    ry = p.switch_row(
        c.x,
        c.w,
        ry,
        "Play the adhan when each prayer begins",
        "Off plays the reminder chime instead",
        m.notif.adhan,
        Cmd::NotifAdhan,
    );
    p.divider(c.x, c.r(), ry);
    let row = Rect::new(c.x, ry, c.w, 56.0);
    p.body("Adhan volume", row, 14.0, col::TEXT, Weight::Regular);
    let cmds: Vec<Cmd> = ADHAN_VOLUMES.iter().map(|v| Cmd::AdhanVolume(*v)).collect();
    let sel = ADHAN_VOLUMES
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| (i32::from(**v) - i32::from(m.notif.adhan_volume)).abs())
        .map(|(i, _)| i);
    p.segmented(
        Rect::new(row.r() - 300.0, row.cy() - 18.0, 300.0, 36.0),
        &["Quiet", "Medium", "Full"],
        sel,
        &cmds,
    );
    y = card.b() + 16.0;

    // The chime, for early reminders and everything else.
    let card = Rect::new(x, y, w, 126.0);
    p.card(card);
    let c = card.inset_xy(20.0, 18.0);
    p.g.text_in(
        Font::Heading,
        "Reminder chime",
        Rect::new(c.x, c.y, c.w, 20.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.body(
        "Plays for the 5, 10 or 15 minute heads-up (sound only). Click one to hear it.",
        Rect::new(c.x, c.y + 22.0, c.w, 18.0),
        12.5,
        col::FAINT,
        Weight::Regular,
    );
    let labels: Vec<&str> = Sound::ALL.iter().map(|s| s.label()).collect();
    let cmds: Vec<Cmd> = (0..Sound::ALL.len()).map(|i| Cmd::App(m.ids.sound + i as u32)).collect();
    let sel = Sound::ALL.iter().position(|s| *s == m.sound);
    p.segmented(Rect::new(c.x, c.b() - 36.0, c.w, 36.0), &labels, sel, &cmds);
    y = card.b() + 16.0;
    let card = Rect::new(x, y, w, 12.0 + 58.0);
    p.card(card);
    let c = card.inset_xy(20.0, 6.0);
    p.switch_row(
        c.x,
        c.w,
        c.y,
        "Play sounds with prayer reminders",
        "Off shows reminders silently, without the adhan or chime",
        m.notif.sound,
        Cmd::NotifSound,
    );
    card.b()
}

fn appearance(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    let card = Rect::new(x, y, w, 12.0 + 58.0 * 2.0);
    p.card(card);
    let c = card.inset_xy(20.0, 6.0);
    let sample = if m.clock12 { "Showing 4:02 PM" } else { "Showing 16:02" };
    let ry = p.switch_row(c.x, c.w, c.y, "12-hour clock", sample, m.clock12, Cmd::App(m.ids.clock12));
    p.divider(c.x, c.r(), ry);
    p.switch_row(
        c.x,
        c.w,
        ry,
        "Animations",
        "Reminders glide in and out",
        m.notif.animations,
        Cmd::NotifAnimations,
    );
    y = card.b() + 16.0;

    let card = Rect::new(x, y, w, 12.0 + 56.0 * 2.0);
    p.card(card);
    let c = card.inset_xy(20.0, 6.0);
    let row = Rect::new(c.x, c.y, c.w, 56.0);
    p.body("Reduce motion", row, 14.0, col::TEXT, Weight::Regular);
    let motions = [ReducedMotion::System, ReducedMotion::Always, ReducedMotion::Never];
    let cmds: Vec<Cmd> = motions.iter().map(|v| Cmd::NotifMotion(*v)).collect();
    let sel = motions.iter().position(|v| *v == m.notif.reduced_motion);
    p.segmented(
        Rect::new(row.r() - 300.0, row.cy() - 18.0, 300.0, 36.0),
        &["Like Windows", "Always", "Never"],
        sel,
        &cmds,
    );
    p.divider(c.x, c.r(), row.b());
    let row = Rect::new(c.x, row.b(), c.w, 56.0);
    p.body("Reminder strength", row, 14.0, col::TEXT, Weight::Regular);
    let cmds: Vec<Cmd> = INTENSITIES.iter().map(|v| Cmd::NotifIntensity(*v)).collect();
    let sel = INTENSITIES.iter().position(|v| *v == m.notif.intensity);
    p.segmented(
        Rect::new(row.r() - 300.0, row.cy() - 18.0, 300.0, 36.0),
        &["Low", "Balanced", "High"],
        sel,
        &cmds,
    );
    card.b()
}

fn hhmm(h: f64) -> String {
    crate::modules::prayer::hhmm(h)
}

fn section_label(p: &mut Painter, x: f32, w: f32, y: f32, s: &str) -> f32 {
    p.g.text_in(
        Font::Heading,
        s,
        Rect::new(x, y, w, 22.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    y + 30.0
}

fn no_prayer(p: &mut Painter, x: f32, w: f32, y: f32) -> f32 {
    p.body(
        "Prayer Times is not available.",
        Rect::new(x, y, w, 24.0),
        14.0,
        col::DIM,
        Weight::Regular,
    );
    y + 24.0
}

fn notifications(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    use crate::modules::prayer::{A_BEFORE, A_BELL, A_LIVE};
    let Some(pv) = &m.prayer else { return no_prayer(p, x, w, y) };

    // One row per salah: bell, name, time, switch.
    let rows = [0usize, 2, 3, 4, 5];
    let card = Rect::new(x, y, w, rows.len() as f32 * 54.0 + 12.0);
    p.card(card);
    let inner = card.inset_xy(20.0, 6.0);
    for (n, &k) in rows.iter().enumerate() {
        let row = Rect::new(inner.x, inner.y + n as f32 * 54.0, inner.w, 54.0);
        let on = pv.bells[k];
        let cmd = Cmd::Prayer(A_BELL + k as u32);
        let mut rest = row;
        let bell = rest.cut_left(36.0, 14.0).centered(36.0, 36.0);
        let hov = p.hovered(bell);
        let (bg, fg) = if on {
            (LIME.with_a(if hov { 0.2 } else { 0.12 }), LIME)
        } else {
            (WHITE.with_a(if hov { 0.09 } else { 0.05 }), WHITE.with_a(0.35))
        };
        p.g.fill_rr(bell, 10.0, bg);
        p.g.icon(glyph::BELL, bell, 15.0, fg);
        p.hit(bell, cmd);
        let name = rest.cut_left(100.0, 8.0);
        p.g.text_in(Font::Heading, NAMES[k], name, 16.5, col::TEXT, Weight::Medium, Align::Left);
        let sw = rest.cut_right(44.0, 18.0);
        let time = rest.cut_right(80.0, 16.0);
        p.g.text_in(
            Font::Body,
            &hhmm(pv.times[k]),
            time,
            15.0,
            if on { col::TEXT } else { col::FAINT },
            Weight::Medium,
            Align::Right,
        );
        let note = if k == 0 {
            format!("Sunrise {}", hhmm(pv.times[1]))
        } else if !on {
            "No reminder".to_owned()
        } else {
            String::new()
        };
        p.body(&note, rest, 12.5, col::FAINT, Weight::Regular);
        p.switch(sw, sw, on, cmd);
        if n + 1 < rows.len() {
            p.divider(row.x, row.r(), row.b());
        }
    }
    y = card.b() + 16.0;

    // Early reminder and the live countdown, side by side.
    let half = Rect::new(x, y, w, 118.0).columns(2, 16.0);
    p.card(half[0]);
    let c = half[0].inset_xy(20.0, 18.0);
    p.g.text_in(
        Font::Heading,
        "Remind me early",
        Rect::new(c.x, c.y, c.w, 20.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.body(
        "A chime before the prayer time (sound only)",
        Rect::new(c.x, c.y + 22.0, c.w, 18.0),
        12.5,
        col::FAINT,
        Weight::Regular,
    );
    let labels: Vec<String> = BEFORE
        .iter()
        .map(|b| if *b == 0 { "Off".to_owned() } else { format!("{b} min") })
        .collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let cmds: Vec<Cmd> = (0..BEFORE.len()).map(|i| Cmd::Prayer(A_BEFORE + i as u32)).collect();
    let sel = BEFORE.iter().position(|b| *b == pv.before);
    p.segmented(Rect::new(c.x, c.b() - 36.0, c.w, 36.0), &labels, sel, &cmds);

    p.card(half[1]);
    let c = half[1].inset_xy(20.0, 18.0);
    p.g.text_in(
        Font::Heading,
        "Countdown on the notch",
        Rect::new(c.x, c.y, c.w, 20.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.body(
        "Counts down 15 minutes before each prayer",
        Rect::new(c.x, c.y + 22.0, c.w - 56.0, 18.0),
        12.5,
        col::FAINT,
        Weight::Regular,
    );
    let sw = Rect::new(c.r() - 44.0, c.y, 44.0, 22.0);
    p.switch(half[1], sw, pv.live_on, Cmd::Prayer(A_LIVE));
    y = half[0].b() + 16.0;

    // How the prayer time looks: one tile per style, each with a preview
    // that plays the real effect on screen.
    const TILES_H: f32 = 168.0;
    let card = Rect::new(x, y, w, 290.0 + 58.0 * 2.0 + TILES_H - 38.0);
    p.card(card);
    let c = card.inset_xy(20.0, 18.0);
    p.g.text_in(
        Font::Heading,
        "Prayer time style",
        Rect::new(c.x, c.y, c.w, 20.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.body(
        "Each one stays until you press its button. Preview shows it on your screen.",
        Rect::new(c.x, c.y + 22.0, c.w - 150.0, 18.0),
        12.5,
        col::FAINT,
        Weight::Regular,
    );
    let preview = Rect::new(c.r() - 140.0, c.y, 140.0, 36.0);
    p.button(preview, "Preview current", false, Cmd::Preview(m.notif.default_style));
    let tiles = Rect::new(c.x, c.y + 54.0, c.w, TILES_H);
    for (cell, style) in tiles
        .columns(NotificationStyle::ALL.len(), 10.0)
        .into_iter()
        .zip(NotificationStyle::ALL)
    {
        style_tile(p, cell, style, m.notif.default_style == style);
    }
    let mut ry = tiles.b() + 12.0;
    ry = p.switch_row(c.x, c.w, ry, "Play the reminder sound", "", m.notif.sound, Cmd::NotifSound);
    p.divider(c.x, c.r(), ry);
    ry = p.switch_row(c.x, c.w, ry, "Animations", "", m.notif.animations, Cmd::NotifAnimations);
    p.divider(c.x, c.r(), ry);
    ry = p.switch_row(
        c.x,
        c.w,
        ry,
        "Show reminders over full-screen apps and games",
        "A few games that take over the display only get the sound",
        m.notif.over_borderless,
        Cmd::NotifOverBorderless,
    );
    p.divider(c.x, c.r(), ry);
    ry = p.switch_row(
        c.x,
        c.w,
        ry,
        "Remind me again until I respond",
        crate::app::FOLLOW_UP_HINT,
        m.notif.follow_ups,
        Cmd::NotifFollowUps,
    );
    p.divider(c.x, c.r(), ry);
    let row = Rect::new(c.x, ry, c.w, 56.0);
    // The prayer time itself stays until its button is pressed; this is
    // for the quiet card that catches up on a missed one.
    p.body("Late reminders stay for", row, 14.0, col::TEXT, Weight::Regular);
    let labels: Vec<String> = DURATIONS.iter().map(|d| format!("{d} s")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let cmds: Vec<Cmd> = DURATIONS.iter().map(|d| Cmd::NotifDuration(*d)).collect();
    let sel = DURATIONS.iter().position(|d| *d == m.notif.duration_seconds);
    p.segmented(Rect::new(row.r() - 260.0, row.cy() - 18.0, 260.0, 36.0), &labels, sel, &cmds);
    card.b()
}

/// One notification style: a small picture of it, its name, where it shows,
/// and a Preview button. Clicking the tile picks the style.
fn style_tile(p: &mut Painter, cell: Rect, style: NotificationStyle, on: bool) {
    let hov = p.hovered(cell);
    p.g.fill_rr(
        cell,
        12.0,
        if on {
            WELL.lerp(GREEN, 0.10)
        } else if hov {
            WELL.lerp(WHITE, 0.04)
        } else {
            WELL
        },
    );
    if on {
        p.g.stroke_rr(cell.inset(0.75), 12.0, LIME, 1.5);
    }
    p.hit(cell, Cmd::NotifStyle(style));
    let inner = cell.inset(10.0);
    let screen = Rect::new(inner.x, inner.y, inner.w, 64.0);
    style_picture(p, screen, style);
    let name_r = Rect::new(inner.x, screen.b() + 8.0, inner.w, 20.0);
    p.g.text_in(Font::Heading, style.label(), name_r, 14.0, col::TEXT, Weight::Semi, Align::Left);
    if on {
        p.g.icon(glyph::CHECK, Rect::new(name_r.r() - 16.0, name_r.y + 2.0, 16.0, 16.0), 11.0, LIME);
    }
    let (where_, c) = if style.uses_screen_overlay() {
        ("Full screen", LIME)
    } else {
        ("On the notch", col::FAINT)
    };
    p.body(where_, Rect::new(inner.x, name_r.b(), inner.w, 18.0), 11.5, c, Weight::Medium);
    let btn = Rect::new(inner.x, inner.b() - 28.0, inner.w, 28.0);
    let cmd = Cmd::Preview(style);
    let bh = p.hovered(btn);
    let bg = WHITE.with_a(if p.down(cmd) {
        0.16
    } else if bh {
        0.12
    } else {
        0.07
    });
    p.g.fill_rr(btn, 8.0, bg);
    let tw = p.g.measure_in(Font::Body, "Preview", 12.0, Weight::Semi);
    let x0 = btn.cx() - (tw + 16.0) / 2.0;
    p.g.icon(glyph::PLAY, Rect::new(x0, btn.y, 12.0, btn.h), 9.0, LIME);
    p.g.text_in(
        Font::Body,
        "Preview",
        Rect::new(x0 + 16.0, btn.y, tw + 4.0, btn.h),
        12.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.hit(btn, cmd);
}

/// A tiny desktop with the style drawn on it.
fn style_picture(p: &mut Painter, r: Rect, style: NotificationStyle) {
    p.g.push_clip_rr(r, 8.0);
    p.g.fill_rr(r, 8.0, hex(0x26322B));
    let cx = r.cx();
    let card = |p: &mut Painter| {
        let c = Rect::new(cx - 30.0, r.y + 5.0, 60.0, 20.0);
        p.g.fill_rr(c, 6.0, CARD.lerp(WHITE, 0.06));
        p.g.fill_rr(Rect::new(c.x + 8.0, c.y + 5.0, 22.0, 4.0), 2.0, LIME);
        p.g.fill_rr(Rect::new(c.x + 8.0, c.y + 12.0, 34.0, 3.0), 1.5, WHITE.with_a(0.5));
    };
    match style {
        NotificationStyle::Indicator => {
            // The triangle with its bell, and the two lights running off
            // along the screen edge.
            for (x0, x1) in [(r.x + 8.0, cx - 22.0), (cx + 22.0, r.r() - 8.0)] {
                let right = x0 > cx;
                let (from, to) = if right { (x0, x1) } else { (x1, x0) };
                p.g.fill_rr_gradient(
                    Rect::new(x0, r.y, x1 - x0, 2.5),
                    1.0,
                    (from, 0.0),
                    (to, 0.0),
                    LIME.with_a(0.0),
                    LIME.with_a(0.9),
                );
            }
            let t = Rect::new(cx - 14.0, r.y, 28.0, 14.0);
            if let Some(geo) = p.g.pointed_notch_geometry(t, 2.0, Edge::Top) {
                p.g.fill_geometry(&geo, BLACK);
            }
            p.g.icon(glyph::BELL, Rect::new(cx - 5.0, r.y + 0.5, 10.0, 10.0), 6.5, LIME);
        }
        NotificationStyle::TimeCapsule => {
            // The pill, grown and dropped a little, naming the prayer.
            let c = Rect::new(cx - 34.0, r.y + 6.0, 68.0, 18.0);
            p.g.fill_rr(c, 9.0, BLACK);
            p.g.circle(c.x + 9.0, c.cy(), 5.5, LIME.with_a(0.18));
            p.g.stroke_circle(c.x + 9.0, c.cy(), 5.5, LIME.with_a(0.6), 1.0);
            p.g.fill_rr(Rect::new(c.x + 18.0, c.y + 5.0, 20.0, 3.5), 1.75, LIME);
            p.g.fill_rr(Rect::new(c.x + 18.0, c.y + 10.5, 26.0, 2.5), 1.25, WHITE.with_a(0.45));
            p.g.text_in(
                Font::Body,
                "13:43",
                Rect::new(c.r() - 26.0, c.y, 22.0, c.h),
                6.5,
                WHITE,
                Weight::Semi,
                Align::Right,
            );
        }
        NotificationStyle::PrayerCard => card(p),
        NotificationStyle::AmbientWash => {
            let band = 9.0;
            for (rr, from, to) in [
                (Rect::new(r.x, r.y, r.w, band), (0.0, r.y), (0.0, r.y + band)),
                (Rect::new(r.x, r.b() - band, r.w, band), (0.0, r.b()), (0.0, r.b() - band)),
                (Rect::new(r.x, r.y, band, r.h), (r.x, 0.0), (r.x + band, 0.0)),
                (Rect::new(r.r() - band, r.y, band, r.h), (r.r(), 0.0), (r.r() - band, 0.0)),
            ] {
                p.g.fill_rr_gradient(rr, 0.0, from, to, LIME.with_a(0.75), GREEN.with_a(0.0));
            }
            card(p);
        }
        NotificationStyle::ImmersiveRings => {
            for (k, rad) in [18.0f32, 34.0, 52.0, 72.0].into_iter().enumerate() {
                let a = 0.9 - k as f32 * 0.2;
                p.g.stroke_circle(cx, r.y, rad, LIME.lerp(GREEN, k as f32 / 4.0).with_a(a), 2.0);
            }
            card(p);
        }
    }
    p.g.pop_layer();
}

fn prayer(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    use crate::modules::prayer::{A_ASR, A_HIJRI, A_HIJRI_MINUS, A_HIJRI_PLUS, A_MINUS, A_PLUS, HIJRI_ADJUST_MAX};
    let Some(pv) = &m.prayer else { return no_prayer(p, x, w, y) };

    // Calculation: the one method, stated, then the only choice left: Asr.
    let card = Rect::new(x, y, w, 236.0);
    p.card(card);
    let c = card.inset_xy(24.0, 20.0);
    let mut head = Rect::new(c.x, c.y, c.w, 40.0);
    let method = head.cut_right(240.0, 16.0);
    titled(
        p,
        head,
        "Calculation",
        "The same method everywhere, with seasonal Fajr and Isha at high latitudes",
    );
    let mut mr = method;
    let label = METHODS[0].1;
    let lw = p.g.measure_in(Font::Body, label, 14.0, Weight::Medium);
    let text = mr.cut_right(lw + 2.0, 8.0);
    p.g.text_in(Font::Body, label, text, 14.0, col::TEXT, Weight::Medium, Align::Right);
    p.g.icon("\u{E708}", mr.cut_right(16.0, 0.0), 14.0, col::FAINT);
    p.divider(c.x, c.r(), c.y + 56.0);
    titled(
        p,
        Rect::new(c.x, c.y + 72.0, c.w, 40.0),
        "Asr",
        "Pick the time your school of thought follows",
    );
    let opts = Rect::new(c.x, c.y + 124.0, c.w, 72.0);
    for (i, cell) in opts.columns(2, 12.0).into_iter().enumerate() {
        let on = pv.hanafi == (i == 1);
        let cmd = Cmd::Prayer(A_ASR + i as u32);
        let hov = p.hovered(cell);
        p.g.fill_rr(cell, 12.0, if hov && !on { WELL.lerp(WHITE, 0.04) } else { WELL });
        p.g.stroke_rr(cell.inset(0.5), 11.5, if on { LIME.with_a(0.55) } else { WHITE.with_a(0.06) }, 1.0);
        let mut inner = cell.inset_xy(16.0, 12.0);
        let radio = inner.cut_right(18.0, 8.0);
        let dot = Rect::new(radio.x, inner.y + 1.0, 18.0, 18.0);
        p.g.stroke_circle(dot.cx(), dot.cy(), 8.0, if on { LIME } else { WHITE.with_a(0.25) }, 1.5);
        if on {
            p.g.circle(dot.cx(), dot.cy(), 4.0, LIME);
        }
        let (name, school) = if i == 0 {
            ("Earlier", "Shafi\u{2019}i, Maliki and Hanbali")
        } else {
            ("Later", "Hanafi")
        };
        p.body(name, Rect::new(inner.x, inner.y, inner.w, 20.0), 14.0, col::TEXT, Weight::Medium);
        p.g.text_in(
            Font::Heading,
            &hhmm(pv.asr_times[i]),
            Rect::new(inner.x, inner.y + 20.0, 120.0, 30.0),
            24.0,
            if on { LIME } else { col::TEXT },
            Weight::Semi,
            Align::Left,
        );
        p.body(
            school,
            Rect::new(inner.x + 96.0, inner.y + 24.0, inner.w - 96.0, 24.0),
            12.5,
            col::FAINT,
            Weight::Regular,
        );
        p.hit(cell, cmd);
    }
    y = card.b() + 16.0;

    // The Islamic date: a switch, what the notch will show, and a nudge.
    let card = Rect::new(x, y, w, 226.0);
    p.card(card);
    let c = card.inset_xy(24.0, 20.0);
    let mut row = Rect::new(c.x, c.y, c.w, 40.0);
    let sw = row.cut_right(44.0, 16.0);
    titled(
        p,
        row,
        "Show the Islamic date",
        "The expanded notch shows the Hijri date in place of today\u{2019}s date",
    );
    p.switch(Rect::new(c.x, c.y, c.w, 40.0), sw, pv.hijri_on, Cmd::Prayer(A_HIJRI));
    let strips = Rect::new(c.x, c.y + 56.0, c.w, 64.0);
    let now = crate::time::Now::get();
    for (i, cell) in strips.columns(2, 12.0).into_iter().enumerate() {
        let shown = pv.hijri_on == (i == 1);
        p.body(
            if i == 0 { "Off" } else { "On" },
            Rect::new(cell.x, cell.y, cell.w, 16.0),
            12.0,
            col::FAINT,
            Weight::Regular,
        );
        let strip = Rect::new(cell.x, cell.y + 20.0, cell.w, 44.0);
        p.g.fill_rr(strip, 10.0, BLACK);
        p.g.stroke_rr(strip.inset(0.5), 9.5, WHITE.with_a(if shown { 0.12 } else { 0.05 }), 1.0);
        let mut s = strip.inset_xy(14.0, 0.0);
        let a = if shown { 1.0 } else { 0.45 };
        let clock = now.hhmm();
        let cw = p.g.measure_in(Font::Heading, &clock, 15.0, Weight::Semi);
        p.g.text_in(
            Font::Heading,
            &clock,
            s.cut_right(cw + 2.0, 8.0),
            15.0,
            col::TEXT.with_a(a),
            Weight::Semi,
            Align::Right,
        );
        let date = if i == 0 { now.short_date() } else { pv.hijri_today.clone() };
        p.g.text_in(
            Font::Body,
            &date,
            s,
            12.5,
            if i == 1 { col::TEXT.with_a(a) } else { col::DIM.with_a(a) },
            Weight::Regular,
            Align::Left,
        );
        if !shown {
            p.hit(strip, Cmd::Prayer(A_HIJRI));
        }
    }
    p.divider(c.x, c.r(), c.y + 136.0);
    let mut row = Rect::new(c.x, c.y + 150.0, c.w, 40.0);
    let stepper = row.cut_right(96.0, 16.0);
    titled(
        p,
        row,
        "Day adjustment",
        "Move the date by a day to match the moon sighting where you live",
    );
    let adj = pv.hijri_adjust;
    let mut st = stepper.centered(96.0, 28.0);
    let minus = st.cut_left(28.0, 0.0);
    let plus = st.cut_right(28.0, 0.0);
    for (b, glyph, cmd, enabled) in [
        (minus, "\u{E738}", Cmd::Prayer(A_HIJRI_MINUS), adj > -HIJRI_ADJUST_MAX),
        (plus, "\u{E710}", Cmd::Prayer(A_HIJRI_PLUS), adj < HIJRI_ADJUST_MAX),
    ] {
        let hov = enabled && p.hovered(b);
        p.g.fill_rr(b, 8.0, WHITE.with_a(if hov { 0.14 } else { 0.08 }));
        p.g.icon(glyph, b, 10.0, if enabled { col::TEXT } else { col::FAINT });
        if enabled {
            p.hit(b, cmd);
        }
    }
    let txt = if adj == 0 { "0".to_owned() } else { format!("{adj:+}") };
    p.g.text_in(
        Font::Body,
        &txt,
        st,
        14.0,
        if adj == 0 { col::FAINT } else { LIME },
        Weight::Semi,
        Align::Center,
    );
    y = card.b() + 16.0;

    let rows = 3;
    let card = Rect::new(x, y, w, 70.0 + rows as f32 * 50.0);
    p.card(card);
    let c = card.inset_xy(24.0, 18.0);
    p.g.text_in(
        Font::Heading,
        "Today's times",
        Rect::new(c.x, c.y, c.w, 20.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.body(
        "Nudge a time by a minute to match your mosque",
        Rect::new(c.x, c.y + 22.0, c.w, 18.0),
        12.5,
        col::FAINT,
        Weight::Regular,
    );
    let grid = Rect::new(c.x, c.y + 50.0, c.w, rows as f32 * 50.0);
    let cols = grid.columns(2, 32.0);
    for k in 0..6 {
        let col_r = cols[k / 3];
        let row = Rect::new(col_r.x, grid.y + (k % 3) as f32 * 50.0, col_r.w, 50.0);
        let mut rest = row;
        let name = rest.cut_left(84.0, 6.0);
        p.g.text_in(Font::Heading, NAMES[k], name, 15.0, col::TEXT, Weight::Medium, Align::Left);
        let plus = rest.cut_right(30.0, 0.0).centered(30.0, 30.0);
        let off = rest.cut_right(44.0, 0.0);
        let minus = rest.cut_right(30.0, 10.0).centered(30.0, 30.0);
        p.body(&hhmm(pv.times[k]), rest, 15.0, col::DIM, Weight::Medium);
        for (b, label, cmd) in [
            (minus, "\u{E738}", Cmd::Prayer(A_MINUS + k as u32)),
            (plus, "\u{E710}", Cmd::Prayer(A_PLUS + k as u32)),
        ] {
            let hov = p.hovered(b);
            p.g.fill_rr(b, 8.0, WHITE.with_a(if hov { 0.14 } else { 0.08 }));
            p.g.icon(label, b, 10.0, col::TEXT);
            p.hit(b, cmd);
        }
        let o = pv.offsets[k];
        let txt = if o == 0 { "0".to_owned() } else { format!("{o:+}") };
        p.g.text_in(
            Font::Body,
            &txt,
            off,
            14.0,
            if o == 0 { col::FAINT } else { LIME },
            Weight::Semi,
            Align::Center,
        );
        if k % 3 != 2 {
            p.divider(row.x, row.r(), row.b());
        }
    }
    let note = Rect::new(x + 4.0, card.b() + 14.0, w - 8.0, 0.0);
    let h = p.g.wrap_height_in(Font::Body, crate::prayer::DISCLAIMER, note.w, 12.5, Weight::Regular);
    p.g.text_wrap_in(Font::Body, crate::prayer::DISCLAIMER, Rect::new(note.x, note.y, note.w, h), 12.5, col::FAINT, Weight::Regular, Align::Left);
    note.y + h
}

/// A card's title on the first line of `r` and a quiet caption below it.
fn titled(p: &mut Painter, r: Rect, title: &str, caption: &str) {
    p.g.text_in(
        Font::Heading,
        title,
        Rect::new(r.x, r.y, r.w, 20.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.body(caption, Rect::new(r.x, r.y + 22.0, r.w, 18.0), 12.5, col::FAINT, Weight::Regular);
}

/// A small picture of one resting notch mode inside `r`.
fn mode_preview(p: &mut Painter, r: Rect, style: NotchStyle, beside: PillModule, reading: PillReading) {
    // A small stand-in for the desktop, its top edge the screen edge.
    p.g.fill_rr(r, 10.0, hex(0x26322B));
    let cx = r.cx();
    match style {
        NotchStyle::Minimal => {
            let t = Rect::new(cx - 28.0, r.y, 56.0, 30.0);
            if let Some(geo) = p.g.pointed_notch_geometry(t, 4.0, Edge::Top) {
                p.g.fill_geometry(&geo, BLACK);
            }
            p.g.stroke_circle(cx, r.y + 10.0, 5.0, WHITE.with_a(0.15), 1.6);
            p.g.arc(cx, r.y + 10.0, 5.0, 0.0, 4.0, LIME, 1.6);
        }
        NotchStyle::Pill => {
            let pill = Rect::new(cx - 78.0, r.y + 12.0, 156.0, 28.0);
            p.g.fill_rr(pill, 14.0, BLACK);
            p.g.stroke_circle(pill.x + 16.0, pill.cy(), 6.0, WHITE.with_a(0.15), 1.8);
            p.g.arc(pill.x + 16.0, pill.cy(), 6.0, 0.0, 3.6, LIME, 1.8);
            p.g.text_in(Font::Body, "17:38", pill, 12.5, WHITE, Weight::Semi, Align::Center);
            // The module picked below, as the Pill draws it.
            let (rx, cy) = (pill.r() - 16.0, pill.cy());
            match beside {
                PillModule::Off => {}
                PillModule::Media => {
                    for (i, hgt) in [5.0, 10.0, 7.0, 12.0, 6.0].into_iter().enumerate() {
                        let bx = rx - 9.0 + i as f32 * 4.0;
                        p.g.fill_rr(Rect::new(bx, cy - hgt / 2.0, 2.0, hgt), 1.0, WHITE.with_a(0.85));
                    }
                }
                PillModule::Water => {
                    p.g.stroke_circle(rx, cy, 6.0, WHITE.with_a(0.15), 1.8);
                    p.g.arc(rx, cy, 6.0, 0.0, -3.6, col::BLUE, 1.8);
                    p.g.icon(glyph::DROP, Rect::new(rx - 5.0, cy - 5.0, 10.0, 10.0), 6.5, col::BLUE);
                }
                PillModule::Performance => {
                    let levels = [0.2, 0.25, 0.2, 0.3, 0.55, 0.4, 0.35, 0.7];
                    let pts: Vec<(f32, f32)> =
                        levels.iter().enumerate().map(|(k, v)| (rx - 10.0 + k as f32 * 20.0 / 7.0, cy + 5.0 - v * 10.0)).collect();
                    p.g.smooth_line(&pts, WHITE.with_a(0.85), 1.4);
                    if let Some(&(x, y)) = pts.last() {
                        let ink = if reading == PillReading::Memory { col::ACCENT } else { col::CYAN };
                        p.g.circle(x, y, 1.8, ink);
                    }
                }
            }
        }
        // Only the triangle and the pill are offered.
        NotchStyle::Full | NotchStyle::Hidden => {}
    }
}

/// What the Pill shows to the right of the time. The prayer ring on the
/// left is not part of the choice.
fn pill_module_row(p: &mut Painter, row: Rect, m: &Model) -> Rect {
    let chosen = m.pill_module;
    // A chosen module that is switched off shows nothing: say so, since
    // the segment alone would suggest it is on the Pill.
    let switched_off = chosen.title().is_some_and(|t| m.panels.iter().any(|(_, title, _, on)| *title == t && !on));
    let hint = if m.style != NotchStyle::Pill {
        "Shown on the Pill, to the right of the clock".to_owned()
    } else if switched_off {
        format!("{} is switched off in Modules", chosen.label())
    } else {
        match chosen {
            PillModule::Off => "Only the prayer ring and the time",
            PillModule::Media => "The visualiser while something plays",
            PillModule::Water => "A ring that fills as you drink",
            PillModule::Performance => "A line of the last few seconds",
        }
        .to_owned()
    };
    p.body("Beside the time", Rect::new(row.x, row.y + 9.0, row.w, 20.0), 14.0, col::TEXT, Weight::Regular);
    p.body(&hint, Rect::new(row.x, row.y + 29.0, row.w - 400.0, 18.0), 12.5, col::FAINT, Weight::Regular);
    let labels: Vec<&str> = PillModule::ALL.iter().map(|c| c.label()).collect();
    let cmds: Vec<Cmd> = (0..PillModule::ALL.len()).map(|i| Cmd::App(m.ids.pill_module + i as u32)).collect();
    let sel = PillModule::ALL.iter().position(|c| *c == chosen);
    p.segmented(Rect::new(row.r() - 380.0, row.cy() - 18.0, 380.0, 36.0), &labels, sel, &cmds);
    row
}

fn notch(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    let cols = MODES.len();
    let card_h = 170.0;
    let grid = Rect::new(x, y, w, card_h);
    for row in [grid] {
        for (col_i, cell) in row.columns(cols, 14.0).into_iter().enumerate() {
            let (style, name, desc) = MODES[col_i];
            let idx = NotchStyle::ALL.iter().position(|s| *s == style).unwrap_or(0) as u32;
            let cmd = Cmd::App(m.ids.style + idx);
            let on = m.style == style;
            let hov = p.hovered(cell);
            p.g.fill_rr(cell, 14.0, if hov && !on { CARD.lerp(WHITE, 0.03) } else { CARD });
            if on {
                p.g.stroke_rr(cell.inset(0.75), 14.0, LIME, 1.5);
            }
            let inner = cell.inset(12.0);
            mode_preview(p, Rect::new(inner.x, inner.y, inner.w, 92.0), style, m.pill_module, m.pill_reading);
            let ny = inner.y + 104.0;
            let nw = p.g.measure_in(Font::Heading, name, 15.0, Weight::Semi);
            p.g.text_in(
                Font::Heading,
                name,
                Rect::new(inner.x, ny, inner.w, 22.0),
                15.0,
                col::TEXT,
                Weight::Semi,
                Align::Left,
            );
            if style == NotchStyle::Pill {
                let tag = Rect::new(inner.x + nw + 8.0, ny + 3.0, 40.0, 17.0);
                p.g.fill_rr(tag, 6.0, LIME);
                p.g.text_in(Font::Body, "Main", tag, 11.0, BLACK, Weight::Semi, Align::Center);
            }
            if on {
                p.g.icon(glyph::CHECK, Rect::new(inner.r() - 18.0, ny + 2.0, 18.0, 18.0), 12.0, LIME);
            }
            p.body(
                desc,
                Rect::new(inner.x, ny + 24.0, inner.w, 18.0),
                12.5,
                col::FAINT,
                Weight::Regular,
            );
            p.hit(cell, cmd);
        }
    }
    y = grid.b() + 16.0;

    // Performance asks one more thing: which reading the line follows.
    let reading = m.pill_module == PillModule::Performance;
    let card = Rect::new(x, y, w, 12.0 + 58.0 + if reading { 58.0 } else { 0.0 } + 56.0 + 58.0 + 58.0);
    p.card(card);
    let c = card.inset_xy(20.0, 6.0);
    let mut row = pill_module_row(p, Rect::new(c.x, c.y, c.w, 58.0), m);
    p.divider(c.x, c.r(), row.b());
    if reading {
        row = Rect::new(c.x, row.b(), c.w, 58.0);
        p.body("Performance line", Rect::new(row.x, row.y + 9.0, row.w, 20.0), 14.0, col::TEXT, Weight::Regular);
        let hint = match m.pill_reading {
            PillReading::Processor => "How busy the processor has been",
            PillReading::Memory => "How much memory is in use",
        };
        p.body(hint, Rect::new(row.x, row.y + 29.0, row.w - 260.0, 18.0), 12.5, col::FAINT, Weight::Regular);
        let labels: Vec<&str> = PillReading::ALL.iter().map(|r| r.label()).collect();
        let cmds: Vec<Cmd> = (0..PillReading::ALL.len()).map(|i| Cmd::App(m.ids.pill_reading + i as u32)).collect();
        let sel = PillReading::ALL.iter().position(|r| *r == m.pill_reading);
        p.segmented(Rect::new(row.r() - 240.0, row.cy() - 18.0, 240.0, 36.0), &labels, sel, &cmds);
        p.divider(c.x, c.r(), row.b());
    }
    let row = Rect::new(c.x, row.b(), c.w, 56.0);
    // The notch rests opposite the taskbar. When Windows tells us where the
    // taskbar is, the edge is chosen for the user: the selected side sits in
    // a deeper green and the control takes no clicks, so it reads as
    // information rather than a choice.
    if m.edge_auto {
        p.body("Screen edge", Rect::new(row.x, row.y + 9.0, row.w, 20.0), 14.0, col::TEXT, Weight::Regular);
        p.body("Set by your taskbar", Rect::new(row.x, row.y + 29.0, row.w, 18.0), 12.5, col::FAINT, Weight::Regular);
    } else {
        p.body("Screen edge", row, 14.0, col::TEXT, Weight::Regular);
    }
    let labels: Vec<&str> = Edge::NOTCH.iter().map(|e| e.label()).collect();
    let cmds: Vec<Cmd> = (0..Edge::NOTCH.len()).map(|i| Cmd::App(m.ids.edge + i as u32)).collect();
    let sel = Edge::NOTCH.iter().position(|e| *e == m.edge);
    let seg = Rect::new(row.r() - 300.0, row.cy() - 18.0, 300.0, 36.0);
    if m.edge_auto {
        p.segmented_auto(seg, &labels, sel);
    } else {
        p.segmented(seg, &labels, sel, &cmds);
    }
    p.divider(c.x, c.r(), row.b());
    let mut ry = row.b();
    ry = p.switch_row(
        c.x,
        c.w,
        ry,
        "Show the notch while idle",
        "Off keeps the edge clear until a reminder",
        m.notch_enabled,
        Cmd::App(m.ids.notch_enabled),
    );
    p.divider(c.x, c.r(), ry);
    p.switch_row(
        c.x,
        c.w,
        ry,
        "Slim down over maximised apps",
        "Makes room for apps and games that fill the screen",
        m.make_room,
        Cmd::App(m.ids.make_room),
    );
    card.b()
}

fn location(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    let Some(pv) = &m.prayer else { return no_prayer(p, x, w, y) };
    let card = Rect::new(x, y, w, 88.0);
    p.card(card);
    let mut c = card.inset_xy(24.0, 20.0);
    let tile = c.cut_left(48.0, 16.0).centered(48.0, 48.0);
    p.g.fill_rr(tile, 12.0, WHITE.with_a(0.06));
    p.g.icon("\u{E707}", tile, 18.0, LIME);
    let btn = c.cut_right(160.0, 16.0).centered(160.0, 38.0);
    p.button(btn, "Change location", false, Cmd::ChangeLocation);
    p.g.text_in(
        Font::Heading,
        &pv.place,
        Rect::new(c.x, c.y + 2.0, c.w, 24.0),
        18.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    // Exact coordinates stay hidden until asked for, so a screen share or
    // a glance over the shoulder does not give away where someone lives.
    let line = Rect::new(c.x, c.y + 28.0, c.w, 20.0);
    let shown = if p.reveal_location {
        format!("{}   \u{00B7}   {}", pv.coordinates, pv.timezone)
    } else {
        format!("Exact position hidden   \u{00B7}   {}", pv.timezone)
    };
    let tw = p.g.measure_in(Font::Body, &shown, 13.0, Weight::Regular);
    p.body(&shown, line, 13.0, col::FAINT, Weight::Regular);
    let label = if p.reveal_location { "Hide" } else { "Show" };
    let lw = p.g.measure_in(Font::Body, label, 13.0, Weight::Medium);
    let link = Rect::new(line.x + tw + 12.0, line.y - 2.0, lw + 36.0, 24.0);
    let hov = p.hovered(link);
    if hov {
        p.g.fill_rr(link, 6.0, WHITE.with_a(0.06));
    }
    let mut lr = link.inset_xy(6.0, 0.0);
    p.g.icon(
        if p.reveal_location { "\u{ED1A}" } else { "\u{E7B3}" },
        lr.cut_left(14.0, 4.0),
        12.0,
        if hov { col::TEXT } else { col::DIM },
    );
    p.body(label, lr, 13.0, if hov { col::TEXT } else { col::DIM }, Weight::Medium);
    p.hit(link, Cmd::RevealLocation);
    y = card.b() + 12.0;
    p.g.text_wrap_in(
        Font::Body,
        "Change location opens the city finder on the notch at the top of your screen. Search for your city, or enter coordinates and a time zone, then confirm. Your reminders move to the new times straight away.",
        Rect::new(x + 4.0, y, w - 8.0, 44.0),
        12.5,
        col::FAINT,
        Weight::Regular,
        Align::Left,
    );
    y + 44.0
}

fn general(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    let card = Rect::new(x, y, w, 12.0 + 58.0 * 3.0);
    p.card(card);
    let c = card.inset_xy(20.0, 6.0);
    let mut ry = c.y;
    ry = p.switch_row(
        c.x,
        c.w,
        ry,
        "Start with Windows",
        "Waqt opens when you sign in",
        m.startup,
        Cmd::App(m.ids.startup),
    );
    p.divider(c.x, c.r(), ry);
    let sample = if m.clock12 { "Showing 4:02 PM" } else { "Showing 16:02" };
    ry = p.switch_row(c.x, c.w, ry, "12-hour clock", sample, m.clock12, Cmd::App(m.ids.clock12));
    p.divider(c.x, c.r(), ry);
    let status = if m.update_status.is_empty() { "Looks for a newer Waqt once a day" } else { m.update_status.as_str() };
    p.switch_row(c.x, c.w, ry, "Check for updates", status, m.update_check, Cmd::App(m.ids.update_check));
    y = card.b() + 16.0;

    let card = Rect::new(x, y, w, 112.0);
    p.card(card);
    let c = card.inset_xy(20.0, 18.0);
    p.g.text_in(
        Font::Heading,
        "Reminder sound",
        Rect::new(c.x, c.y, c.w, 20.0),
        15.0,
        col::TEXT,
        Weight::Semi,
        Align::Left,
    );
    p.body(
        "Click one to hear it",
        Rect::new(c.x, c.y + 22.0, c.w, 18.0),
        12.5,
        col::FAINT,
        Weight::Regular,
    );
    let labels: Vec<&str> = Sound::ALL.iter().map(|s| s.label()).collect();
    let cmds: Vec<Cmd> = (0..Sound::ALL.len()).map(|i| Cmd::App(m.ids.sound + i as u32)).collect();
    let sel = Sound::ALL.iter().position(|s| *s == m.sound);
    p.segmented(Rect::new(c.x, c.b() - 36.0, c.w, 36.0), &labels, sel, &cmds);
    y = card.b() + 18.0;

    let b1 = Rect::new(x, y, 200.0, 42.0);
    p.button(b1, "Open Waqt data folder", false, Cmd::App(m.ids.data));
    let b2 = Rect::new(b1.r() + 10.0, y, 120.0, 42.0);
    let hov = p.hovered(b2);
    p.g.stroke_rr(b2.inset(0.5), 10.0, WHITE.with_a(if hov { 0.3 } else { 0.14 }), 1.0);
    p.g.text_in(Font::Body, "Quit Waqt", b2, 13.5, col::DIM, Weight::Semi, Align::Center);
    p.hit(b2, Cmd::App(m.ids.quit));
    let v = format!("Waqt {}", m.version);
    p.body(&v, Rect::new(x, y + 54.0, w, 18.0), 12.0, col::FAINT, Weight::Regular);
    y + 72.0
}

fn privacy(p: &mut Painter, x: f32, w: f32, mut y: f32, m: &Model) -> f32 {
    const KEPT: [(&str, &str); 4] = [
        ("Your location", "The city or coordinates you chose, used only to work out prayer times here."),
        ("Your preferences", "Notch, reminder and panel settings, in plain text files you can open."),
        ("Your water log", "How much you drank and when, for the Water panel's week."),
        ("Nothing else", "No account or analytics. Where you are and what you play never leave this PC."),
    ];
    const ONLINE: [(&str, &str); 1] = [
        ("Updates", "Once a day, if you allow it, Waqt asks GitHub whether a newer version exists."),
    ];
    for (heading, rows) in [("What Waqt keeps on this PC", &KEPT[..]), ("When Waqt goes online", &ONLINE[..])] {
        y = section_label(p, x, w, y, heading);
        let card = Rect::new(x, y, w, 12.0 + 62.0 * rows.len() as f32);
        p.card(card);
        let c = card.inset_xy(20.0, 6.0);
        let mut ry = c.y;
        for (k, (title, detail)) in rows.iter().enumerate() {
            if k > 0 {
                p.divider(c.x, c.r(), ry);
            }
            p.g.text_in(Font::Heading, title, Rect::new(c.x, ry + 12.0, c.w, 20.0), 14.5, col::TEXT, Weight::Medium, Align::Left);
            p.body(detail, Rect::new(c.x, ry + 34.0, c.w, 18.0), 12.5, col::FAINT, Weight::Regular);
            ry += 62.0;
        }
        y = card.b() + 22.0;
    }
    let b = Rect::new(x, y, 200.0, 42.0);
    p.button(b, "Open Waqt data folder", false, Cmd::App(m.ids.data));
    // The policy and the licences beside it, or on a row of their own
    // when the window is narrow.
    let (lx, ly) = if b.r() + 10.0 + 370.0 <= x + w { (b.r() + 10.0, y) } else { (x, b.b() + 10.0) };
    let b2 = Rect::new(lx, ly, 170.0, 42.0);
    p.button(b2, "Privacy policy", false, Cmd::App(m.ids.privacy_policy));
    let b3 = Rect::new(b2.r() + 10.0, ly, 190.0, 42.0);
    p.button(b3, "Open-source licences", false, Cmd::App(m.ids.licences));
    b3.b() + 12.0
}
/// The logo copy (width, height, premultiplied BGRA) closest to `px` pixels
/// wide, preferring a larger one. `wordmark.bin` holds the logo rendered at
/// 136 DIP wide for 100% to 300% scaling: a count, then per copy its width
/// and height (u32 LE) and pixels.
pub(crate) fn wordmark(px: f32) -> Option<(u32, u32, &'static [u8])> {
    let bin: &'static [u8] = crate::packed::wordmark();
    let u32_at = |o: usize| bin.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let want = px.round() as i64;
    let mut best: Option<(u32, u32, &'static [u8])> = None;
    let mut o = 4;
    for _ in 0..u32_at(0)? {
        let (w, h) = (u32_at(o)?, u32_at(o + 4)?);
        let data = bin.get(o + 8..o + 8 + (w * h * 4) as usize)?;
        o += 8 + data.len();
        let better = match best {
            None => true,
            Some((bw, ..)) => {
                let (d, bd) = (w as i64 - want, bw as i64 - want);
                // Prefer the smallest copy at least as wide as wanted.
                (d >= 0 && (bd < 0 || d < bd)) || (d < 0 && bd < 0 && d > bd)
            }
        };
        if better {
            best = Some((w, h, data));
        }
    }
    best
}

/// The small desktop picture of a reminder style, for the onboarding
/// window: the same drawing the Reminders page uses.
/// The notch mode picture from the Notch page, for the onboarding window.
pub(crate) fn draw_mode_preview(g: &mut Gfx, r: Rect, style: NotchStyle, beside: PillModule) {
    let mut hits = Vec::new();
    let mut reorder = module_pages::Reorder::default();
    let mut p = Painter {
        g,
        hits: &mut hits,
        mouse: (-1e4, -1e4),
        pressed: None,
        clip: r,
        reveal_location: false,
        reorder: &mut reorder,
        sliding: None,
    };
    mode_preview(&mut p, r, style, beside, PillReading::Processor);
}

pub(crate) fn draw_style_picture(g: &mut Gfx, r: Rect, style: NotificationStyle) {
    let mut hits = Vec::new();
    let mut reorder = module_pages::Reorder::default();
    let mut p = Painter {
        g,
        hits: &mut hits,
        mouse: (-1e4, -1e4),
        pressed: None,
        clip: r,
        reveal_location: false,
        reorder: &mut reorder,
        sliding: None,
    };
    style_picture(&mut p, r, style);
}
