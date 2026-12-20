//! The settings window's link to the app: the model it draws, the
//! commands its clicks send, and the settings actions themselves.

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{After, App};
use crate::notification::NotificationPreferences;
use crate::settings_window::{AppIds, Cmd, Model, Page, SettingsWindow};
use crate::store::{Edge, NotchStyle, PillModule, PillReading, Sound};
use crate::{log, sound, startup};

// Settings action ids. Ranges take an index on top.
const S_STYLE: u32 = 10;
const S_EDGE: u32 = 20;
const S_CENTER: u32 = 30;
const S_STARTUP: u32 = 60;
const S_DATA: u32 = 63;
const S_QUIT: u32 = 65;
const S_LICENCES: u32 = 66;
const S_PRIVACY_POLICY: u32 = 67;
const S_SOUND: u32 = 80;
const S_CLOCK12: u32 = 110;
const S_MAKE_ROOM: u32 = 111;
const S_NOTCH_ENABLED: u32 = 114;
const S_UPDATE_CHECK: u32 = 115;
const S_CHECK_NOW: u32 = 116;
const S_PANEL: u32 = 120;
const S_PILL_MODULE: u32 = 140;
const S_PILL_READING: u32 = 150;
/// + 0 the 12-hour clock, + 1 the 24-hour clock.
const S_CLOCK_FORMAT: u32 = 100;
/// + 0 open the notch on Prayer Times, + 1 on the panel picked last.
const S_OPEN_ON: u32 = 104;

const IDS: AppIds = AppIds {
    style: S_STYLE,
    edge: S_EDGE,
    center: S_CENTER,
    startup: S_STARTUP,
    data: S_DATA,
    quit: S_QUIT,
    licences: S_LICENCES,
    privacy_policy: S_PRIVACY_POLICY,
    sound: S_SOUND,
    panel: S_PANEL,
    clock12: S_CLOCK12,
    make_room: S_MAKE_ROOM,
    notch_enabled: S_NOTCH_ENABLED,
    pill_module: S_PILL_MODULE,
    pill_reading: S_PILL_READING,
    update_check: S_UPDATE_CHECK,
    check_now: S_CHECK_NOW,
    clock_format: S_CLOCK_FORMAT,
    open_on: S_OPEN_ON,
};

/// `index` if `id` falls in the `len` ids starting at `first`.
fn in_range(id: u32, first: u32, len: usize) -> Option<usize> {
    (first..first + len as u32).contains(&id).then(|| (id - first) as usize)
}

/// Open Waqt's privacy policy in the browser.
pub(crate) fn open_privacy_policy() {
    open_in_shell(crate::notices::PRIVACY_POLICY);
}

fn open_in_shell(target: &str) {
    let target = HSTRING::from(target);
    unsafe {
        ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL);
    }
}

impl App {
    /// Show the settings window (or bring it forward), optionally on a page.
    pub fn open_settings_window(&mut self, page: Option<Page>) {
        if let Some(window) = self.settings_window.as_mut() {
            window.show_page(page.unwrap_or(window.page));
            return;
        }
        match SettingsWindow::create(page.unwrap_or(Page::Overview)) {
            Ok(window) => self.settings_window = Some(window),
            Err(e) => log::debug(&format!("settings window failed: {e}")),
        }
    }

    /// The settings window closed: hand it over to be destroyed.
    pub fn take_settings_window(&mut self, hwnd: HWND) -> Option<SettingsWindow> {
        if self.settings_window.as_ref().is_some_and(|w| w.hwnd == hwnd) {
            self.settings_window.take()
        } else {
            None
        }
    }

    pub fn settings_window_control_at(&self, hwnd: HWND, x: f32, y: f32) -> Option<bool> {
        let window = self.settings_window.as_ref().filter(|w| w.hwnd == hwnd)?;
        Some(window.is_control_at(x, y))
    }

    fn redraw_settings_window(&self) {
        if let Some(window) = &self.settings_window {
            window.invalidate();
        }
    }

    /// The settings window, when it is open.
    pub fn settings_hwnd(&self) -> Option<HWND> {
        self.settings_window.as_ref().map(|w| w.hwnd)
    }

    /// For `--dock-capture`: keep the notch closed so only the settings
    /// window and its Dock move on screen.
    pub fn close_notch_for_capture(&mut self) {
        self.open = false;
        self.keyboard = None;
        self.request_frame();
    }

    pub fn settings_window_message(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        if self.settings_window.as_ref().map_or(true, |w| w.hwnd != hwnd) {
            return None;
        }
        // Folded into the Dock, the window's timer keeps the card's times fresh.
        if msg == WM_TIMER && self.settings_window.as_ref().is_some_and(|w| w.dock_card_open()) {
            let view = self.prayer_view();
            if let Some(window) = self.settings_window.as_mut() {
                window.set_dock_prayer(view);
            }
            return Some(LRESULT(0));
        }
        let model = (msg == WM_PAINT || msg == WM_SIZE || msg == crate::settings_window::WM_APP_SNAP).then(|| self.settings_model());
        let (reply, cmd) = self.settings_window.as_mut()?.handle(msg, wp, lp, model.as_ref());
        if let Some(cmd) = cmd {
            self.settings_command(cmd);
        }
        reply
    }

    /// A message for the settings window's Anchor or Dock.
    pub fn settings_surface_message(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        if !self.settings_window.as_ref().is_some_and(|w| w.owns_surface(hwnd)) {
            return None;
        }
        if msg == WM_LBUTTONUP {
            // The click may open the Dock card: give it fresh times.
            let view = self.prayer_view();
            if let Some(window) = self.settings_window.as_mut() {
                window.set_dock_prayer(view);
            }
        }
        self.settings_window.as_mut()?.surface_message(hwnd, msg, wp, lp)
    }

    pub(super) fn prayer_view(&mut self) -> Option<crate::modules::prayer::PrayerView> {
        self.modules.iter_mut().find_map(|m| m.as_prayer().map(|p| p.view()))
    }

    /// Everything the settings window shows, fresh for each paint.
    pub fn settings_model(&mut self) -> Model {
        let panels = self
            .tab_order()
            .into_iter()
            .map(|i| (i, self.modules[i].title(), self.modules[i].icon(), self.panel_on(i)))
            .collect();
        let prayer = self.prayer_view();
        let water = self.modules.iter_mut().find_map(|m| m.as_water().map(|w| w.view()));
        let media = self.modules.iter_mut().find_map(|m| m.as_media().map(|m| m.view()));
        let performance = self.modules.iter_mut().find_map(|m| m.as_monitor().map(|p| p.view()));
        let update_status = self.modules.iter_mut().find_map(|m| m.as_updates().map(|u| u.status())).unwrap_or_default();
        let st = &self.settings;
        Model {
            ids: IDS,
            style: st.style,
            edge: self.resting_edge(),
            edge_auto: self.taskbar_edge.is_some(),
            make_room: st.make_room,
            pill_module: st.pill_module,
            pill_reading: st.pill_reading,
            notch_enabled: st.notch_enabled,
            startup: startup::enabled(),
            clock12: st.clock12,
            open_on_prayer: st.open_on_prayer,
            sound: st.sound,
            update_check: st.update_check,
            update_status,
            panels,
            prayer,
            notif: NotificationPreferences::load(),
            adhan_playing: sound::adhan_active(),
            water,
            media,
            performance,
            version: crate::identity::VERSION,
        }
    }

    /// Change one setting. Every change, from the settings window or the
    /// tray, goes through here so settings.txt has one writer.
    pub(super) fn apply_setting(&mut self, id: u32) {
        if let Some(i) = in_range(id, S_STYLE, NotchStyle::ALL.len()) {
            self.settings.style = NotchStyle::ALL[i];
        } else if let Some(i) = in_range(id, S_EDGE, Edge::ALL.len()) {
            // Choosing an edge also puts the notch back in the middle of it.
            self.set_edge(Edge::ALL[i], true);
        } else if let Some(i) = in_range(id, S_SOUND, Sound::ALL.len()) {
            let chosen = Sound::ALL[i];
            self.settings.sound = chosen;
            sound::set(chosen);
            sound::play(chosen);
        } else if let Some(i) = in_range(id, S_PILL_MODULE, PillModule::ALL.len()) {
            self.settings.pill_module = PillModule::ALL[i];
        } else if let Some(i) = in_range(id, S_PILL_READING, PillReading::ALL.len()) {
            self.settings.pill_reading = PillReading::ALL[i];
        } else if let Some(i) = in_range(id, S_CLOCK_FORMAT, 2) {
            self.settings.clock12 = i == 0;
            crate::time::set_twelve_hour(self.settings.clock12);
        } else if let Some(i) = in_range(id, S_OPEN_ON, 2) {
            self.settings.open_on_prayer = i == 0;
        } else if let Some(i) = in_range(id, S_PANEL, self.modules.len()) {
            self.toggle_panel(i);

        } else {
            match id {
                S_CENTER => self.set_edge(self.resting_edge(), true),
                S_STARTUP => startup::set(!startup::enabled()),
                S_NOTCH_ENABLED => self.settings.notch_enabled = !self.settings.notch_enabled,
                S_CLOCK12 => {
                    self.settings.clock12 = !self.settings.clock12;
                    crate::time::set_twelve_hour(self.settings.clock12);
                }
                S_MAKE_ROOM => {
                    self.settings.make_room = !self.settings.make_room;
                    self.sync_passthrough();
                }
                S_UPDATE_CHECK => self.settings.update_check = !self.settings.update_check,
                S_CHECK_NOW => self.check_updates_now(),
                S_DATA => open_in_shell(&crate::store::dir().display().to_string()),
                S_QUIT => self.after.push(After::Quit),
                S_LICENCES => match crate::notices::unpacked() {
                    Some(path) => open_in_shell(&path.display().to_string()),
                    None => open_in_shell(crate::notices::ONLINE),
                },
                S_PRIVACY_POLICY => open_in_shell(crate::notices::PRIVACY_POLICY),
                _ => {}
            }
        }
        self.settings.save();
        self.redraw_settings_window();
        self.tick();
        self.sync_visibility();
        self.request_frame();
    }

    /// Put panel `module`'s tab just before (or after) `target`'s, keeping
    /// the whole order (switched off panels included) so it survives
    /// toggling them.
    fn move_tab(&mut self, module: usize, target: usize, after: bool) {
        let mut order = self.tab_order();
        order.retain(|&i| i != module);
        let Some(at) = order.iter().position(|&i| i == target) else { return };
        order.insert(if after { at + 1 } else { at }, module);
        self.settings.tab_order = order.into_iter().map(|k| self.modules[k].title().to_owned()).collect();
        self.settings.save();
        self.redraw_settings_window();
        self.request_frame();
    }

    /// Show or hide a panel's tab. Prayer Times always stays, and so does
    /// at least one tab.
    fn toggle_panel(&mut self, i: usize) {
        if self.modules[i].resting_notch() {
            return;
        }
        let title = self.modules[i].title().to_owned();
        if self.modules[i].opt_in() {
            let key = super::opt_in_key(&title);
            if self.panel_on(i) {
                if self.tabs().len() > 1 {
                    self.settings.extra.remove(&key);
                }
            } else {
                self.settings.extra.insert(key, "1".into());
            }
            return;
        }
        if self.settings.panel_hidden(&title) {
            self.settings.hidden_panels.retain(|t| *t != title);
        } else if self.tabs().len() > 1 {
            self.settings.hidden_panels.push(title);
        }
    }

    fn edit_preferences(edit: impl FnOnce(&mut NotificationPreferences)) -> NotificationPreferences {
        let mut preferences = NotificationPreferences::load();
        edit(&mut preferences);
        preferences.save();
        preferences
    }

    fn call_panel(&mut self, which: impl Fn(&mut dyn crate::modules::Module) -> bool, id: u32) {
        if let Some(i) = (0..self.modules.len()).find(|&i| which(self.modules[i].as_mut())) {
            self.call(i, |m, c| m.action(id, (0.0, 0.0), c));
            self.request_frame();
        }
    }

    /// Carry out a click in the settings window.
    pub fn settings_command(&mut self, cmd: Cmd) {
        let hwnd = self.settings_window.as_ref().map(|w| w.hwnd);
        match cmd {
            Cmd::Page(_) | Cmd::Collapse | Cmd::RevealLocation | Cmd::Grip(_) | Cmd::Slide { .. } => {}
            Cmd::MoveTab { module, target, after } => self.move_tab(module, target, after),
            Cmd::App(id) => self.apply_setting(id),
            Cmd::Prayer(id) => self.call_panel(|m| m.as_prayer().is_some(), id),
            Cmd::Water(id) => self.call_panel(|m| m.as_water().is_some(), id),
            Cmd::Media(id) => {
                self.call_panel(|m| m.as_media().is_some(), id);
                // The Media tab may come or go with "Show the Media tab".
                self.tick();
            }
            Cmd::Performance(id) => self.call_panel(|m| m.as_monitor().is_some(), id),
            Cmd::NotifStyle(style) => NotificationPreferences::set_default_style(style),
            Cmd::NotifSound => {
                Self::edit_preferences(|p| p.sound = !p.sound);
            }
            Cmd::NotifOverBorderless => {
                Self::edit_preferences(|p| p.over_borderless = !p.over_borderless);
            }
            Cmd::NotifFollowUps => {
                Self::edit_preferences(|p| p.follow_ups = !p.follow_ups);
                if !NotificationPreferences::load().follow_ups {
                    self.acknowledge_reminder();
                }
            }
            Cmd::NotifAnimations => {
                Self::edit_preferences(|p| p.animations = !p.animations);
            }
            Cmd::NotifDuration(secs) => {
                Self::edit_preferences(|p| p.duration_seconds = secs);
            }
            Cmd::NotifIntensity(value) => {
                Self::edit_preferences(|p| p.intensity = value);
            }
            Cmd::NotifMotion(value) => {
                Self::edit_preferences(|p| p.reduced_motion = value);
            }
            Cmd::NotifAdhan => {
                if !Self::edit_preferences(|p| p.adhan = !p.adhan).adhan {
                    sound::stop_adhan();
                }
            }
            Cmd::AdhanVolume(volume) => {
                Self::edit_preferences(|p| p.adhan_volume = volume);
                sound::set_adhan_volume(volume);
            }
            Cmd::AdhanPreview => {
                if sound::adhan_active() {
                    sound::stop_adhan();
                } else if !sound::adhan(NotificationPreferences::load().adhan_volume) {
                    sound::chime();
                }
            }
            Cmd::Preview(style) => self.preview_notification(style),
            Cmd::ChangeLocation => {
                self.open_prayer();
                self.call_panel(|m| m.as_prayer().is_some(), crate::modules::prayer::A_SETTINGS);
                // Stay open while the user searches.
                self.close_at = Some(self.now() + 30.0);
                self.raise();
            }
            Cmd::Close | Cmd::Minimize | Cmd::Maximize => {
                if let Some(h) = hwnd {
                    unsafe {
                        match cmd {
                            Cmd::Close => {
                                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                            Cmd::Minimize => {
                                let _ = ShowWindow(h, SW_MINIMIZE);
                            }
                            _ => {
                                let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                            }
                        }
                    }
                }
            }
        }
        self.redraw_settings_window();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_map_ids_to_indexes() {
        assert_eq!(in_range(S_STYLE, S_STYLE, 4), Some(0));
        assert_eq!(in_range(S_STYLE + 3, S_STYLE, 4), Some(3));
        assert_eq!(in_range(S_STYLE + 4, S_STYLE, 4), None);
        assert_eq!(in_range(S_STYLE - 1, S_STYLE, 4), None);
    }

    #[test]
    fn setting_ids_never_overlap() {
        let mut ranges = vec![
            (S_STYLE, NotchStyle::ALL.len() as u32),
            (S_EDGE, Edge::ALL.len() as u32),
            (S_SOUND, Sound::ALL.len() as u32),
            (S_PANEL, 16),
            (S_PILL_MODULE, PillModule::ALL.len() as u32),
            (S_PILL_READING, PillReading::ALL.len() as u32),
            (S_CLOCK_FORMAT, 2),
            (S_OPEN_ON, 2),
        ];
        for single in [S_CENTER, S_STARTUP, S_DATA, S_QUIT, S_LICENCES, S_PRIVACY_POLICY, S_CLOCK12, S_MAKE_ROOM, S_NOTCH_ENABLED, S_UPDATE_CHECK, S_CHECK_NOW] {
            ranges.push((single, 1));
        }
        ranges.sort();
        for pair in ranges.windows(2) {
            assert!(pair[0].0 + pair[0].1 <= pair[1].0, "{pair:?}");
        }
    }
}
