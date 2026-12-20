//! Following up on a prayer reminder until the user answers it.
//!
//! A reminder that goes off while someone is deep in a game is easy to
//! miss: the card is up for a few seconds and the adhan may be drowned out.
//! So once a prayer-time reminder has been delivered, Waqt comes back to it
//! every few minutes (a chime and the card again, then a screen-wide wash)
//! until the user acknowledges it: with the reminder's "going to pray"
//! button, by opening the notch, stopping the adhan from the tray, or
//! pressing Ctrl+Shift+Backspace, which works without leaving a full-screen
//! game. Stepping away from the PC (no keyboard, mouse or controller input
//! for a few minutes) also counts: they have most likely gone to pray, and
//! a chime mid-prayer would be the opposite of helpful. Settings can turn
//! follow-ups off.
//!
//! If it is still unanswered 15 minutes before the prayer's time runs out
//! (Fajr at sunrise, Dhuhr at Asr, and so on), it warns once more.
//!
//! The shortcut avoids Ctrl+Alt, which is AltGr on many keyboard layouts,
//! and is only registered while a reminder is waiting.

use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, RegisterHotKey, UnregisterHotKey, LASTINPUTINFO, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_BACK,
};
use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE, XUSER_MAX_COUNT};

use super::App;
use crate::log;
use crate::modules::Toast;
use crate::notification::{AlertPhase, NotificationStyle, Presentation};

/// The hotkey's id on the notch window (WM_HOTKEY's wParam).
pub(super) const HOTKEY_ACKNOWLEDGE: i32 = 0x5741;
/// The shortcut, as Settings and the reminder name it.
pub(crate) const HOTKEY_NAME: &str = "Ctrl+Shift+Backspace";
/// Settings' description of follow-ups.
pub(crate) const FOLLOW_UP_HINT: &str = "Every 5 min, and before time runs out. Ctrl+Shift+Backspace answers";
/// Seconds between follow-ups.
pub(super) const INTERVAL: i64 = 5 * 60;
/// Follow-ups after the first reminder; the last ones are screen-wide.
pub(super) const MAX_FOLLOW_UPS: u8 = 4;
/// From this follow-up on, the reminder washes the whole screen, which
/// shows over full-screen apps whatever the settings.
pub(super) const ESCALATE_FROM: u8 = 3;
/// No keyboard, mouse or controller input for this long after a reminder means the
/// user has stepped away (most likely to pray): stop, so the PC does not
/// chime through their prayer.
pub(super) const AWAY_AFTER: u32 = 150;
/// A follow-up that cannot be shown soon is not worth showing late.
const FOLLOW_UP_LIFETIME: i64 = 120;
/// Warn this long before the prayer's time runs out.
pub(super) const WARN_BEFORE: i64 = 15 * 60;
/// No warning this soon after the reminder itself (a short prayer window).
const WARN_NOT_BEFORE: i64 = 10 * 60;
/// Isha has no end to warn about; a missed one waits this long at most.
const WAIT_WITHOUT_END: i64 = 3 * 3600;

/// A prayer reminder that has gone off and not been answered yet.
#[derive(Clone, Debug)]
pub(super) struct FollowUp {
    /// The reminder as first presented.
    presentation: Presentation,
    title: String,
    /// Unix seconds the reminder went off.
    started: i64,
    /// Unix seconds the next follow-up is due.
    next_at: i64,
    /// Follow-ups made so far.
    sent: u8,
    /// Each controller's last packet number (None: not connected).
    pads: [Option<u32>; XUSER_MAX_COUNT as usize],
    /// Unix seconds a controller was last used.
    pad_used: i64,
    /// Unix seconds the prayer's time runs out, if it does.
    ends_at: Option<i64>,
    /// The "time runs out" warning has been made.
    warned: bool,
}

/// Whether a delivered toast starts a follow-up: a live prayer-time
/// reminder, not an early one, a late recovery, a preview, or a follow-up.
pub(super) fn starts_follow_up(toast: &Toast) -> bool {
    toast
        .presentation
        .as_ref()
        .is_some_and(|p| p.event_id.is_some() && !p.preview && p.follow_up == 0 && p.phase == AlertPhase::OnTime)
}

impl FollowUp {
    pub(super) fn new(toast: &Toast, now: i64) -> Option<Self> {
        let presentation = toast.presentation.clone()?;
        Some(Self {
            presentation,
            title: toast.title.clone(),
            started: now,
            next_at: now + INTERVAL,
            sent: 0,
            pads: read_pads(),
            pad_used: now,
            ends_at: toast.presentation.as_ref().and_then(|p| p.ends_at),
            warned: false,
        })
    }

    /// When the "time runs out" warning is due, if there is one.
    pub(super) fn warn_at(&self) -> Option<i64> {
        let at = self.ends_at? - WARN_BEFORE;
        (at >= self.started + WARN_NOT_BEFORE).then_some(at)
    }

    /// Following up right now (rather than waiting for the warning): the
    /// time to notice the user stepping away.
    pub(super) fn active(&self) -> bool {
        self.sent < MAX_FOLLOW_UPS || self.warned
    }

    /// Nothing left to do: the prayer's time is over, or (for Isha) the
    /// follow-ups are done.
    pub(super) fn finished(&self, now: i64) -> bool {
        match self.ends_at {
            Some(end) => now >= end,
            None => self.sent >= MAX_FOLLOW_UPS,
        }
    }

    /// The warning due at `now`, if it is.
    pub(super) fn warning_due(&mut self, now: i64) -> Option<Toast> {
        let end = self.ends_at?;
        if self.warned || now < self.warn_at()? || now >= end {
            return None;
        }
        self.warned = true;
        // The warning takes over from any follow-ups still to come.
        self.sent = self.sent.max(MAX_FOLLOW_UPS);
        let mut p = self.presentation.clone();
        p.event_id = None;
        p.expires_at = Some(end);
        p.phase = AlertPhase::EndsSoon {
            minutes: ((end - now + 30) / 60).max(1) as u32,
        };
        p.adhan = false;
        let mut toast = Toast::new(
            "prayer-ends-soon",
            crate::modules::prayer::MOON,
            crate::gfx::col::ACCENT,
            self.title.clone(),
            "Time ends soon",
        )
        .presentation(p);
        toast.expires_at = Some(end);
        toast.chime = true;
        Some(toast)
    }

    /// The follow-up due at `now`, if one is: the toast to show and whether
    /// it was the last.
    pub(super) fn due(&mut self, now: i64) -> Option<(Toast, bool)> {
        if now < self.next_at || self.sent >= MAX_FOLLOW_UPS || self.warn_at().is_some_and(|at| now >= at) {
            return None;
        }
        self.sent += 1;
        // A long sleep must not fire a burst of follow-ups on wake.
        self.next_at = now + INTERVAL;
        Some((self.toast(now), self.sent >= MAX_FOLLOW_UPS))
    }

    fn toast(&self, now: i64) -> Toast {
        let minutes = ((now - self.started) / 60).max(1) as u32;
        let mut p = self.presentation.clone();
        // Not durable: the schedule already counts the reminder delivered.
        p.event_id = None;
        p.expires_at = Some(now + FOLLOW_UP_LIFETIME);
        p.phase = AlertPhase::Late { minutes };
        p.follow_up = self.sent;
        // The full adhan has had its turn; follow-ups chime.
        p.adhan = false;
        // Follow-ups stay up a little longer each time.
        p.duration_seconds = (p.duration_seconds + 10 * u32::from(self.sent)).min(60);
        if self.sent >= ESCALATE_FROM {
            p.style = NotificationStyle::AmbientWash;
        }
        let sub = format!("Began {minutes} min ago \u{00B7} {HOTKEY_NAME} to answer");
        let mut toast = Toast::new(
            "prayer-follow-up",
            crate::modules::prayer::MOON,
            crate::gfx::col::ACCENT,
            self.title.clone(),
            sub,
        )
        .presentation(p);
        toast.expires_at = Some(now + FOLLOW_UP_LIFETIME);
        toast.chime = true;
        toast
    }
}

/// The copy of a reminder delivered unseen behind a full-screen app that
/// waits, quietly, for the app to close (until the prayer's time is over).
pub(super) fn waiting_copy(toast: &Toast, now: i64) -> Option<Toast> {
    if !starts_follow_up(toast) {
        return None;
    }
    let mut copy = toast.clone();
    let p = copy.presentation.as_mut()?;
    let until = p.ends_at.unwrap_or(now + WAIT_WITHOUT_END);
    if now >= until {
        return None;
    }
    p.waiting = true;
    p.event_id = None;
    p.expires_at = Some(until);
    p.play_sound = false;
    copy.delivery_token = None;
    copy.chime = false;
    copy.expires_at = Some(until);
    Some(copy)
}

/// Each controller's packet number, which changes whenever its state does.
fn read_pads() -> [Option<u32>; XUSER_MAX_COUNT as usize] {
    std::array::from_fn(|i| {
        let mut state = XINPUT_STATE::default();
        (unsafe { XInputGetState(i as u32, &mut state) } == 0).then_some(state.dwPacketNumber)
    })
}

/// Seconds since the last keyboard or mouse input anywhere in the session.
fn seconds_since_input() -> u32 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return 0;
    }
    unsafe { GetTickCount() }.wrapping_sub(info.dwTime) / 1000
}

impl App {
    /// A prayer reminder was just delivered (drawn, or sounded behind a
    /// full-screen app): follow up on it until it is answered.
    pub(super) fn arm_follow_up(&mut self, toast: &Toast, now: i64) {
        if !self.interactive || !starts_follow_up(toast) || !crate::notification::NotificationPreferences::load().follow_ups {
            return;
        }
        let Some(follow_up) = FollowUp::new(toast, now) else { return };
        log::debug("prayer reminder: following up until acknowledged");
        self.follow_up = Some(follow_up);
        self.set_acknowledge_hotkey(true);
    }

    /// The user answered the reminder: no more follow-ups.
    pub(super) fn acknowledge_reminder(&mut self) {
        if self.follow_up.take().is_some() {
            log::debug("prayer reminder acknowledged");
            self.set_acknowledge_hotkey(false);
        }
    }

    /// The shortcut: "going to pray" from anywhere, a game included.
    pub(super) fn acknowledge_from_hotkey(&mut self) {
        let on_screen = self
            .showing
            .as_ref()
            .is_some_and(|s| !s.acked && s.toast.presentation.as_ref().is_some_and(|p| !p.preview));
        if on_screen {
            // As if its button were pressed: the adhan finishes gently.
            self.acknowledge();
        } else {
            crate::sound::finish_adhan();
        }
        // Durable reminders still queued stay; copies and follow-ups go.
        self.queue.retain(|t| t.presentation.as_ref().is_none_or(|p| p.event_id.is_some()));
        self.acknowledge_reminder();
        self.sync_visibility();
        self.request_frame();
    }

    /// Once a second: send the next follow-up or warning when it is due.
    pub(super) fn follow_up_tick(&mut self) {
        if self.follow_up.is_none() {
            return;
        }
        let now = crate::time::unix_now().round() as i64;
        if self.follow_up.as_ref().is_some_and(|f| f.finished(now)) {
            self.prayer_time_over(now);
            return;
        }
        if let Some(follow_up) = self.follow_up.as_mut() {
            let pads = read_pads();
            if pads.iter().zip(&follow_up.pads).any(|(new, old)| new.is_some() && new != old) {
                follow_up.pad_used = now;
            }
            follow_up.pads = pads;
        }
        let pad_idle = self.follow_up.as_ref().map_or(0, |f| (now - f.pad_used).max(0) as u32);
        let active = self.follow_up.as_ref().is_some_and(FollowUp::active);
        if active && seconds_since_input().min(pad_idle) >= AWAY_AFTER {
            log::debug("prayer reminder: user stepped away");
            self.acknowledge_reminder();
            return;
        }
        if let Some(warning) = self.follow_up.as_mut().and_then(|f| f.warning_due(now)) {
            log::debug("prayer time ends soon");
            self.set_acknowledge_hotkey(true);
            if !self.ring_again(&warning) {
                self.push_toast(warning);
            }
            self.request_frame();
            return;
        }
        let Some((toast, last)) = self.follow_up.as_mut().and_then(|f| f.due(now)) else {
            return;
        };
        log::debug("prayer reminder follow-up");
        if last {
            // Quiet now until the warning, if one is still to come.
            self.set_acknowledge_hotkey(false);
            if self.follow_up.as_ref().is_some_and(|f| f.finished(now) || f.warn_at().is_none()) {
                self.follow_up = None;
            }
        }
        if !self.ring_again(&toast) {
            self.push_toast(toast);
        }
        self.request_frame();
    }

    /// The prayer's time is over: an unanswered card for it has nothing
    /// left to ask, so it leaves.
    fn prayer_time_over(&mut self, now: i64) {
        let t = self.now();
        log::debug("prayer time over");
        if let Some(showing) = self.showing.as_mut().filter(|s| {
            !s.acked
                && s.toast
                    .presentation
                    .as_ref()
                    .is_some_and(|p| !p.preview && p.ends_at.is_some_and(|end| now >= end))
        }) {
            showing.acked = true;
            showing.end_at(t + 0.45);
        }
        self.queue.retain(|q| !q.expired_at(now));
        self.follow_up = None;
        self.set_acknowledge_hotkey(false);
        self.sync_visibility();
        self.request_frame();
    }

    /// The reminder is still on screen waiting for its button: ring it
    /// again (and, later on, spread it across the screen) rather than
    /// queueing a second card behind it.
    fn ring_again(&mut self, follow_up: &Toast) -> bool {
        let t = self.now();
        let Some(next) = follow_up.presentation.as_ref() else {
            return false;
        };
        let Some(showing) = self.showing.as_mut().filter(|s| s.held(t)) else {
            return false;
        };
        let Some(p) = showing.toast.presentation.as_mut().filter(|p| !p.preview) else {
            return false;
        };
        if next.style.uses_screen_overlay() {
            p.style = next.style;
        }
        // The card now says the time is running out.
        if matches!(next.phase, AlertPhase::EndsSoon { .. }) {
            p.phase = next.phase;
            p.waiting = false;
        }
        let sound = p.play_sound;
        // Restart the entrance so the card draws the eye again.
        showing.toast.secs = 1.0;
        showing.until = t + 1.0;
        if sound {
            crate::sound::chime();
        }
        self.raise();
        self.place();
        self.sync_visibility();
        true
    }

    fn set_acknowledge_hotkey(&mut self, on: bool) {
        if on == self.hotkey_registered {
            return;
        }
        unsafe {
            if on {
                // Another app may own the shortcut: the button still works.
                match RegisterHotKey(
                    self.hwnd,
                    HOTKEY_ACKNOWLEDGE,
                    MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                    u32::from(VK_BACK.0),
                ) {
                    Ok(()) => self.hotkey_registered = true,
                    Err(error) => log::debug(format!("{HOTKEY_NAME} unavailable: {error}")),
                }
            } else {
                let _ = UnregisterHotKey(self.hwnd, HOTKEY_ACKNOWLEDGE);
                self.hotkey_registered = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notification::NotificationPreferences;
    use crate::prayer::schedule::Prayer;

    fn reminder(phase: AlertPhase) -> Toast {
        let preferences = NotificationPreferences::default();
        let p = Presentation::live("asr-1".to_owned(), Prayer::Asr, phase, "15:30".to_owned(), 10_000, &preferences);
        Toast::new("prayer:asr-1", "", crate::gfx::col::ACCENT, "Asr", "Time to pray").presentation(p)
    }

    #[test]
    fn only_live_prayer_time_reminders_are_followed_up() {
        assert!(starts_follow_up(&reminder(AlertPhase::OnTime)));
        assert!(!starts_follow_up(&reminder(AlertPhase::Upcoming { minutes: 10 })));
        assert!(!starts_follow_up(&reminder(AlertPhase::Late { minutes: 3 })));
        let plain = Toast::new("waqt", "", crate::gfx::col::ACCENT, "Hello", "");
        assert!(!starts_follow_up(&plain));
    }

    #[test]
    fn follow_ups_come_every_interval_escalate_and_stop() {
        let mut follow_up = FollowUp::new(&reminder(AlertPhase::OnTime), 1_000).unwrap();
        assert!(follow_up.due(1_000 + INTERVAL - 1).is_none());
        let mut t = 1_000;
        let mut styles = Vec::new();
        for n in 1..=MAX_FOLLOW_UPS {
            t += INTERVAL;
            let (toast, last) = follow_up.due(t).expect("follow-up due");
            assert_eq!(last, n == MAX_FOLLOW_UPS);
            assert!(!starts_follow_up(&toast), "a follow-up never starts another");
            let p = toast.presentation.unwrap();
            assert!(p.event_id.is_none() && !p.adhan && p.follow_up == n);
            assert!(toast.chime);
            styles.push(p.style);
        }
        assert_eq!(styles[0], NotificationStyle::PrayerCard);
        assert_eq!(*styles.last().unwrap(), NotificationStyle::AmbientWash);
        assert!(follow_up.due(t + 10 * INTERVAL).is_none());
    }

    fn ending(phase: AlertPhase, ends_at: i64) -> Toast {
        let mut toast = reminder(phase);
        toast.presentation.as_mut().unwrap().ends_at = Some(ends_at);
        toast
    }

    #[test]
    fn an_unanswered_prayer_warns_once_before_its_time_runs_out() {
        let end = 2 * 3600;
        let mut follow_up = FollowUp::new(&ending(AlertPhase::OnTime, end), 0).unwrap();
        assert_eq!(follow_up.warn_at(), Some(end - WARN_BEFORE));
        for n in 1..=MAX_FOLLOW_UPS {
            assert!(follow_up.due(i64::from(n) * INTERVAL).is_some());
        }
        assert!(!follow_up.active() && !follow_up.finished(end - WARN_BEFORE - 1));
        assert!(follow_up.warning_due(end - WARN_BEFORE - 1).is_none());
        let warning = follow_up.warning_due(end - WARN_BEFORE).expect("warning");
        let p = warning.presentation.unwrap();
        assert_eq!(p.phase, AlertPhase::EndsSoon { minutes: 15 });
        assert!(p.holds() && p.event_id.is_none() && warning.chime);
        assert_eq!(warning.expires_at, Some(end));
        assert!(follow_up.active());
        assert!(follow_up.warning_due(end - 60).is_none(), "only once");
        assert!(follow_up.finished(end));
    }

    #[test]
    fn the_warning_takes_over_from_follow_ups_in_a_short_prayer_window() {
        let end = 30 * 60;
        let mut follow_up = FollowUp::new(&ending(AlertPhase::OnTime, end), 0).unwrap();
        assert!(follow_up.due(INTERVAL).is_some());
        assert!(follow_up.due(3 * INTERVAL).is_none(), "the warning is due instead");
        assert!(follow_up.warning_due(3 * INTERVAL).is_some());
        assert!(follow_up.due(4 * INTERVAL).is_none());
    }

    #[test]
    fn no_warning_right_after_the_reminder_or_for_isha() {
        let short = FollowUp::new(&ending(AlertPhase::OnTime, 20 * 60), 0).unwrap();
        assert_eq!(short.warn_at(), None);
        let isha = FollowUp::new(&reminder(AlertPhase::OnTime), 0).unwrap();
        assert_eq!(isha.warn_at(), None);
        assert!(!isha.finished(10 * 3600));
    }

    #[test]
    fn a_reminder_missed_behind_a_game_waits_quietly_until_its_time_ends() {
        let copy = waiting_copy(&ending(AlertPhase::OnTime, 5_000), 1_000).expect("copy");
        let p = copy.presentation.as_ref().unwrap();
        assert!(p.waiting && p.holds() && p.event_id.is_none() && !p.play_sound);
        assert!(!copy.chime && copy.delivery_token.is_none());
        assert_eq!(copy.expires_at, Some(5_000));
        assert!(!super::super::frame::delivers_hidden(&copy), "it waits instead of being dropped");
        assert!(!starts_follow_up(&copy));
        // Nothing waits for an early chime, a late catch-up, or a time already over.
        assert!(waiting_copy(&ending(AlertPhase::Upcoming { minutes: 10 }, 5_000), 1_000).is_none());
        assert!(waiting_copy(&ending(AlertPhase::Late { minutes: 3 }, 5_000), 1_000).is_none());
        assert!(waiting_copy(&ending(AlertPhase::OnTime, 5_000), 5_000).is_none());
    }

    #[test]
    fn waking_from_sleep_sends_one_follow_up_not_a_burst() {
        let mut follow_up = FollowUp::new(&reminder(AlertPhase::OnTime), 0).unwrap();
        assert!(follow_up.due(3 * INTERVAL).is_some());
        assert!(follow_up.due(3 * INTERVAL + 1).is_none());
    }
}
