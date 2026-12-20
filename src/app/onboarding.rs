//! The onboarding window's link to the app: when it opens, what it starts
//! from, and saving what it chose.

use super::App;
use crate::notification::NotificationPreferences;
use crate::onboarding_window::{self, Choices, Seed};
use crate::sound;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set once startup has decided whether the onboarding window opens. Until
/// then a first run hides the notch, so it never flashes up before setup.
static ONBOARDING_DECIDED: AtomicBool = AtomicBool::new(false);

/// True while a first run's setup is under way: before the onboarding
/// window is opened, and while it is open. If the window cannot open, the
/// notch shows so its own setup panel can be used instead.
pub(super) fn setup_in_progress(app: &App) -> bool {
    if onboarding_window::is_open() {
        return true;
    }
    let set_up = app.modules.iter().any(|m| m.resting_notch());
    !set_up && !ONBOARDING_DECIDED.load(Ordering::Relaxed)
}

impl App {
    /// On a first run, show the onboarding window instead of the notch's
    /// own setup panel.
    pub fn start_onboarding_if_needed(&mut self) {
        let needs = self.modules.iter_mut().any(|m| m.as_prayer().is_some_and(|p| p.needs_setup()));
        if !needs || onboarding_window::is_open() {
            ONBOARDING_DECIDED.store(true, Ordering::Relaxed);
            self.sync_visibility();
            return;
        }
        let opened = onboarding_window::open(self.onboarding_seed());
        ONBOARDING_DECIDED.store(true, Ordering::Relaxed);
        if opened {
            for m in self.modules.iter_mut() {
                if let Some(prayer) = m.as_prayer() {
                    prayer.hand_setup_to_window();
                }
            }
            // The notch opened itself on its setup panel; let it rest.
            self.open = false;
            self.close_at = None;
        }
        self.sync_visibility();
        self.request_frame();
    }

    pub(super) fn onboarding_seed(&mut self) -> Seed {
        let preferences = NotificationPreferences::load();
        // Prayer Times always stays, so it gets no switch.
        let prayer: Vec<bool> = self.modules.iter_mut().map(|m| m.as_prayer().is_some()).collect();
        let panels = (0..self.modules.len())
            .filter(|&i| self.modules[i].has_tab() && !prayer[i])
            .map(|i| (i, self.modules[i].title(), self.modules[i].icon(), self.panel_on(i)))
            .collect();
        Seed {
            sound: self.settings.sound,
            style: preferences.default_style,
            adhan: preferences.adhan,
            reduced_motion: preferences.reduced_motion,
            panels,
            follow_ups: preferences.follow_ups,
            notch: self.settings.style,
            pill: self.settings.pill_module,
        }
    }

    /// Save the onboarding choices. The prayer setup and the panel choices
    /// go in one recoverable transaction; nothing changes if it fails.
    pub fn finish_onboarding(&mut self, choices: Choices) -> Result<(), String> {
        let mut settings = self.settings.clone();
        settings.sound = choices.draft.sound;
        for &(i, on) in &choices.panels {
            let Some(module) = self.modules.get(i) else { continue };
            let title = module.title().to_owned();
            if module.opt_in() {
                let key = super::opt_in_key(&title);
                if on {
                    settings.extra.insert(key, "1".into());
                } else {
                    settings.extra.remove(&key);
                }
            } else {
                settings.hidden_panels.retain(|t| *t != title);
                if !on {
                    settings.hidden_panels.push(title);
                }
            }
        }
        settings.style = choices.notch;
        settings.pill_module = choices.pill;
        let prayer = self
            .modules
            .iter_mut()
            .find_map(|m| m.as_prayer())
            .ok_or("Prayer times are not available")?;
        prayer.commit_draft(&choices.draft, &settings)?;
        self.settings = settings;
        sound::set(self.settings.sound);
        let mut preferences = NotificationPreferences::load();
        preferences.default_style = choices.style;
        preferences.adhan = choices.adhan;
        preferences.follow_ups = choices.follow_ups;
        preferences.save();
        self.tick();
        self.sync_visibility();
        self.request_frame();
        Ok(())
    }

    /// The onboarding window closed. Saved: open the notch on today's
    /// prayers. Not saved: the notch's own setup takes over again.
    pub fn onboarding_closed(&mut self, saved: bool) {
        if saved {
            self.open_prayer();
        } else {
            for m in self.modules.iter_mut() {
                if let Some(prayer) = m.as_prayer() {
                    prayer.take_setup_back();
                }
            }
            self.tick();
        }
        // The onboarding window is gone: the notch may show now.
        self.sync_visibility();
        self.request_frame();
    }
}
