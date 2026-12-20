//! The notch's panels.
//!
//! Each panel is a `Module`: it draws itself into the open notch, answers
//! clicks and keys, and may raise toasts from its once-a-second `tick`.
//! The order in `all()` is the order of the tabs.

use windows::Win32::Foundation::HWND;

use crate::gfx::{Color, Rect};
use crate::notification::Presentation;
use crate::store::Settings;
use crate::time::Now;
use crate::ui::Ui;

// The panels, in tab order, then the helpers and services.
pub mod prayer;
pub mod media;
pub mod water;
pub mod monitor;
pub mod media_apps;
pub mod update;

/// Content size every tab opens to (DIPs), so the tab bar stays still when
/// switching. A panel may ask for more in `size()`.
pub const PANEL: (f32, f32) = (520.0, 176.0);

/// Every panel, in their default tab order. Updates has no tab of its own;
/// it only raises toasts.
pub fn all(hwnd: HWND) -> Vec<Box<dyn Module>> {
    let prayer: Box<dyn Module> = Box::new(prayer::Prayer::load());
    let media: Box<dyn Module> = Box::new(media::Media::new(hwnd));
    let water: Box<dyn Module> = Box::new(water::Water::load());
    let monitor: Box<dyn Module> = Box::new(monitor::Monitor::new());
    let updates: Box<dyn Module> = Box::new(update::Updates::new(hwnd));
    vec![prayer, media, water, monitor, updates]
}

/// Something a panel wants to say while the notch is closed: the notch
/// grows to show it for a few seconds, or, for a prayer reminder, until it
/// is answered. Built with `Toast::new` and the chained setters below.
#[derive(Clone, Debug)]
pub struct Toast {
    /// Raising a toast whose key is already showing or queued replaces it.
    pub key: String,
    /// How long it stays, in seconds.
    pub secs: f32,

    // What it shows.
    pub title: String,
    pub sub: String,
    pub icon: &'static str,
    pub color: Color,
    /// A square picture drawn in place of the icon: width, height and
    /// premultiplied BGRA pixels.
    pub image: Option<std::sync::Arc<(u32, u32, Vec<u8>)>>,
    /// A few words pinned to the right-hand end.
    pub right: String,
    /// Fill of a thin bar beneath the text, 0..1.
    pub progress: Option<f32>,

    // How it can be answered.
    /// Button labels, each with the action id it sends back to the panel.
    pub actions: Vec<(String, u32)>,
    /// The button drawn filled in the accent colour.
    pub primary: usize,
    /// The action id sent when the toast itself, not a button, is clicked.
    pub click: Option<u32>,

    // How it sounds.
    /// Ring the reminder sound on arrival.
    pub chime: bool,
    /// Ring the water droplet instead of the chosen reminder sound.
    pub water_cue: bool,
    /// A prayer reminder's look and sound.
    pub presentation: Option<Presentation>,

    // Book-keeping.
    /// The raising panel's index; `Ctx::toast` fills it in.
    pub module: usize,
    /// A reminder that has to outlive a restart carries a token. Once the
    /// toast is on screen the token goes back to its panel.
    pub delivery_token: Option<String>,
    /// A toast still waiting in the queue after this Unix second is thrown away.
    pub expires_at: Option<i64>,
}

impl Toast {
    pub fn new(key: impl Into<String>, icon: &'static str, color: Color, title: impl Into<String>, sub: impl Into<String>) -> Toast {
        let (key, title, sub) = (key.into(), title.into(), sub.into());
        Toast {
            key,
            secs: 3.0,
            title,
            sub,
            icon,
            color,
            image: None,
            right: String::new(),
            progress: None,
            actions: vec![],
            primary: 0,
            click: None,
            chime: false,
            water_cue: false,
            presentation: None,
            module: 0,
            delivery_token: None,
            expires_at: None,
        }
    }

    pub fn right(mut self, text: impl Into<String>) -> Toast {
        self.right = text.into();
        self
    }

    pub fn progress(mut self, value: f32) -> Toast {
        self.progress = Some(value);
        self
    }

    pub fn action(mut self, label: impl Into<String>, id: u32) -> Toast {
        self.actions.push((label.into(), id));
        self
    }

    /// Draw action `index` as the primary button (the first by default).
    pub fn primary(mut self, index: usize) -> Toast {
        self.primary = index;
        self
    }

    pub fn secs(mut self, secs: f32) -> Toast {
        self.secs = secs;
        self
    }

    pub fn chime(mut self) -> Toast {
        self.chime = true;
        self
    }

    /// Sound the water droplet when it appears.
    pub fn water_cue(mut self) -> Toast {
        self.chime = true;
        self.water_cue = true;
        self
    }

    pub fn image(mut self, picture: std::sync::Arc<(u32, u32, Vec<u8>)>) -> Toast {
        self.image = Some(picture);
        self
    }

    pub fn click(mut self, id: u32) -> Toast {
        self.click = Some(id);
        self
    }

    pub fn durable(mut self, token: impl Into<String>, expires_at: i64) -> Toast {
        self.delivery_token = Some(token.into());
        self.expires_at = Some(expires_at);
        self
    }

    /// Make this a prayer reminder; it stays up as long as the
    /// presentation asks.
    pub fn presentation(mut self, presentation: Presentation) -> Toast {
        self.secs = presentation.duration_seconds as f32;
        self.presentation = Some(presentation);
        self
    }

    pub fn expired_at(&self, unix_seconds: i64) -> bool {
        matches!(self.expires_at, Some(deadline) if unix_seconds > deadline)
    }
}

/// Handed to a panel with each call. It says what the app is doing now
/// and collects what the panel asks for; the app acts on the requests once
/// the call returns.
pub struct Ctx<'a> {
    pub hwnd: HWND,
    pub settings: &'a mut Settings,
    pub now: Now,
    /// The notch is open, on any tab.
    pub notch_open: bool,
    /// The notch is open on the tab of the panel being called.
    pub open: bool,
    /// The notch is out of sight behind a full-screen app.
    pub hidden: bool,
    /// The tab on show, or the one shown last.
    pub(crate) showing: usize,
    /// The panel being called.
    pub(crate) module: usize,

    // Requests, filled in by the methods below.
    pub(crate) toasts: &'a mut Vec<Toast>,
    pub(crate) keyboard: &'a mut Option<bool>,
    pub(crate) open_tab: &'a mut Option<usize>,
    pub(crate) switch_tab: &'a mut Option<usize>,
    pub(crate) close: &'a mut bool,
    pub(crate) tray_menu: &'a mut bool,
}

impl Ctx<'_> {
    pub fn toast(&mut self, mut toast: Toast) {
        toast.module = self.module;
        self.toasts.push(toast);
    }

    pub fn show_tray_menu(&mut self) {
        *self.tray_menu = true;
    }

    /// Asks for the notch to fold away.
    pub fn close_panel(&mut self) {
        *self.close = true;
    }

    /// Asks for the notch to open, showing the calling panel.
    pub fn open_my_tab(&mut self) {
        let me = self.module;
        self.open_tab.replace(me);
    }

    /// The notch shows this panel's tab.
    pub fn showing_my_tab(&self) -> bool {
        self.showing == self.module
    }

    /// Bring the already open notch to this panel's tab, without opening
    /// it or changing when it closes.
    pub fn switch_to_my_tab(&mut self) {
        *self.switch_tab = Some(self.module);
    }

    /// Take (true) or give back (false) the keyboard, for typing.
    pub fn want_keyboard(&mut self, on: bool) {
        *self.keyboard = Some(on);
    }
}

/// What a module shows on the Pill, to the right of the time.
#[derive(Clone, Debug, PartialEq)]
pub enum Glance {
    /// The media visualiser's bars, while something plays.
    Bars,
    /// A ring that fills anticlockwise, 0..1, around the module's icon.
    Ring(f32),
    /// Recent readings, oldest first, each 0..1, drawn as a small line
    /// whose newest point is marked in `ink`.
    Trace { levels: Vec<f32>, ink: Color },
}

/// A panel of the notch, or a background service with no tab. Every method
/// has a default, so a panel spells out only what it does differently.
#[allow(unused_variables)]
pub trait Module {
    // ----- Identity and tab -----

    /// The tab's name, also used to store per-panel settings.
    fn title(&self) -> &'static str {
        ""
    }
    /// The panel's colour.
    fn accent(&self) -> Color {
        crate::gfx::col::ACCENT
    }
    /// The tab's icon glyph.
    fn icon(&self) -> &'static str {
        ""
    }
    /// A colour for the selected tab other than the usual lime.
    fn tab_tint(&self) -> Option<Color> {
        None
    }
    /// Services without a tab say false.
    fn has_tab(&self) -> bool {
        true
    }
    /// Return false to drop out of the tab bar for now, for example while
    /// there is nothing to show.
    fn tab_wanted(&self) -> bool {
        true
    }
    /// Off until the person switches it on in Settings.
    fn opt_in(&self) -> bool {
        false
    }
    /// Still raises toasts while its tab is switched off.
    fn background_service(&self) -> bool {
        false
    }
    /// The space it wants under the tab bar, never less than `PANEL`.
    fn size(&self) -> (f32, f32) {
        PANEL
    }

    // ----- Reaching a specific panel -----

    fn as_prayer(&mut self) -> Option<&mut prayer::Prayer> {
        None
    }
    fn as_media(&mut self) -> Option<&mut media::Media> {
        None
    }
    fn as_water(&mut self) -> Option<&mut water::Water> {
        None
    }
    fn as_monitor(&mut self) -> Option<&mut monitor::Monitor> {
        None
    }
    fn as_updates(&mut self) -> Option<&mut update::Updates> {
        None
    }

    // ----- Time passing -----

    /// Called every second, and whenever a worker thread wakes the app.
    fn tick(&mut self, ctx: &mut Ctx) {}
    /// A toast that carried a delivery token made it onto the screen.
    fn toast_presented(&mut self, token: &str, ctx: &mut Ctx) {}
    /// A toast that carried a delivery token ran out of time in the queue.
    fn toast_expired(&mut self, token: &str, ctx: &mut Ctx) {}
    /// True while something on the panel moves, so frames keep coming.
    fn animating(&self) -> bool {
        false
    }

    // ----- Drawing the open panel -----

    fn draw(&mut self, ui: &mut Ui, r: Rect) {}
    /// The tooltip for a hit that was recorded without one.
    fn tip(&self, id: u32) -> &'static str {
        ""
    }

    // ----- Input -----

    /// A click on one of the panel's hits.
    fn action(&mut self, id: u32, rel: Rel, ctx: &mut Ctx) {}
    /// The pointer went down on hit `id`, `rel` of the way across it.
    /// Returning true turns the press into a drag: every move then arrives
    /// here, the last with `done` set, and no click is sent.
    fn scrub(&mut self, id: u32, rel: f32, done: bool) -> bool {
        false
    }
    /// The wheel turned; positive is away from the person. Return true if
    /// the panel used it, or the wheel moves between tabs instead.
    fn scroll(&mut self, delta: f32) -> bool {
        false
    }
    /// The panel lost the keyboard.
    fn blur(&mut self) {}
    /// A typed character while the panel had the keyboard. True if handled.
    fn chr(&mut self, c: char, ctx: &mut Ctx) -> bool {
        false
    }
    /// A key went down while the panel had the keyboard. True if handled.
    fn key(&mut self, vk: u16, ctrl: bool, ctx: &mut Ctx) -> bool {
        false
    }

    // ----- The closed notch and the Pill -----

    /// The panel's countdown sits in the closed notch.
    fn resting_notch(&self) -> bool {
        false
    }
    /// Asks for the closed notch, with a priority; the highest wins.
    fn live(&self) -> Option<u8> {
        None
    }
    fn live_color(&self) -> Color {
        self.accent()
    }
    /// Draws into the closed notch's left and right wings. Nothing there
    /// can be clicked.
    fn draw_live(&mut self, ui: &mut Ui, left: Rect, right: Rect) {}
    /// How full the closed notch's ring is, 0..1.
    fn live_progress(&self) -> Option<f32> {
        None
    }
    /// What the Pill shows for this panel beside the time.
    fn glance(&self) -> Option<Glance> {
        None
    }

    /// A line about the panel's state for the self-test report.
    fn debug_state(&self) -> String {
        String::new()
    }
}

/// Where inside a hit the click landed, as fractions of its width and
/// height.
pub type Rel = (f32, f32);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::col;

    #[test]
    fn a_durable_toast_expires_only_after_its_deadline() {
        let toast = Toast::new("prayer:test", "", col::ACCENT, "Prayer", "test").durable("event", 1_900);
        assert!(!toast.expired_at(1_900));
        assert!(toast.expired_at(1_901));
        assert!(!Toast::new("k", "", col::ACCENT, "", "").expired_at(i64::MAX));
    }

    #[test]
    fn builder_options_land_on_the_toast() {
        let toast = Toast::new("k", "", col::ACCENT, "t", "s").right("70%").progress(0.7).action("OK", 5).secs(9.0).chime().click(3);
        assert_eq!(toast.right, "70%");
        assert_eq!(toast.progress, Some(0.7));
        assert_eq!(toast.actions, vec![("OK".to_owned(), 5)]);
        assert_eq!(toast.secs, 9.0);
        assert!(toast.chime);
        assert_eq!(toast.click, Some(3));
    }
}
