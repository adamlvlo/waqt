//! One frame of the notch: pending opens and closes, the toast queue, the
//! shape's spring, drawing, and how soon the next frame is due.

use std::collections::VecDeque;

use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use super::layout::Mode;
use super::{App, Showing, TIMER_FRAME};
use crate::modules::Toast;
use crate::notification::{NotificationStyle, Presentation};
use crate::{log, sound};

/// `frame_ms` meaning "every display refresh".
const EVERY_REFRESH: u32 = 1;

/// When the main loop should draw next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pacing {
    /// Nothing moves: wait for a message.
    Idle,
    /// Something is moving: draw on every display refresh.
    Refresh,
    /// A slow animation: draw again after this many seconds.
    After(f64),
}

/// The reminder's sound: the adhan or reminder chime for prayers, the
/// chosen chime for anything else.
pub(super) fn play_toast_sound(toast: &Toast) {
    match &toast.presentation {
        Some(p) => {
            sound::prayer_alert(p);
        }
        None if toast.water_cue => {
            sound::water();
        }
        None => {
            sound::chime();
        }
    }
}

/// Early reminders (before the prayer time) are a sound only.
fn sound_only(toast: &Toast) -> bool {
    toast.presentation.as_ref().is_some_and(|p| p.sound_only())
}

/// Prayer reminders behind a full-screen app still go off on time: their
/// sound plays and they count as delivered, without drawing over the app.
pub(super) fn delivers_hidden(toast: &Toast) -> bool {
    toast.presentation.as_ref().is_some_and(|p| !p.style.uses_screen_overlay() && !p.waiting)
}

/// The Indicator's edge lights and the Immersive ripples keep coming for
/// as long as the reminder waits for its button (and through a preview, so
/// it can be seen from Settings).
pub(super) fn effect_repeats(showing: &Showing, t: f64) -> bool {
    showing.held(t)
        && showing.toast.presentation.as_ref().is_some_and(|p: &Presentation| {
            p.animate && matches!(p.style, NotificationStyle::ImmersiveRings | NotificationStyle::Indicator)
        })
}

/// Content opacity `since` seconds after the notch changed shape: it waits
/// `delay`, then eases in over `secs`. Time-based, so it only ever rises.
pub(super) fn content_fade(since: f64, delay: f64, secs: f64) -> f32 {
    ease_out(((since - delay) / secs) as f32)
}

/// Fast start, gentle landing.
pub(super) fn ease_out(x: f32) -> f32 {
    let rest = 1.0 - x.clamp(0.0, 1.0);
    1.0 - rest * rest * rest
}

/// Move `x` toward `target` on a critically damped spring: quick, no
/// overshoot (nothing was thrown, so nothing should bounce), and it picks
/// up from wherever it is when the target changes mid-motion. Fixed
/// sub-steps make any frame rate move the same way. Returns the distance
/// left; 0 once it has settled.
pub(super) fn spring(x: &mut [f32; 3], v: &mut [f32; 3], target: [f32; 3], dt: f32) -> f32 {
    // Angular frequency for a response of about 0.35 s.
    const STIFFNESS: f32 = 18.0;
    const DAMPING: f32 = 1.0;
    let steps = ((dt * 240.0).ceil() as usize).clamp(1, 32);
    let h = dt / steps as f32;
    for _ in 0..steps {
        for k in 0..3 {
            let accel = STIFFNESS * STIFFNESS * (target[k] - x[k]) - 2.0 * DAMPING * STIFFNESS * v[k];
            v[k] += accel * h;
            x[k] += v[k] * h;
        }
    }
    x.iter_mut().for_each(|value| *value = value.max(0.0));
    let left = (x[0] - target[0]).abs() + (x[1] - target[1]).abs();
    let speed = v[0].abs() + v[1].abs();
    if left < 0.3 && speed < 6.0 {
        *x = target;
        *v = [0.0; 3];
        return 0.0;
    }
    left.max(0.31)
}

/// A reminder that leaves the queue: (panel, token, drawn or expired).
type Ack = (usize, String, bool);

impl App {
    pub fn request_frame(&mut self) {
        self.set_frame_ms(EVERY_REFRESH);
    }

    /// 0: no frames; EVERY_REFRESH: every refresh; else every `ms`. The main
    /// loop paces frames; the Windows timer only keeps them coming inside
    /// modal loops (the tray menu), where the main loop does not run.
    fn set_frame_ms(&mut self, ms: u32) {
        if self.frame_ms == ms {
            return;
        }
        self.frame_ms = ms;
        unsafe {
            match ms {
                0 => {
                    let _ = KillTimer(self.hwnd, TIMER_FRAME);
                }
                EVERY_REFRESH => {
                    SetTimer(self.hwnd, TIMER_FRAME, 16, None);
                }
                ms => {
                    SetTimer(self.hwnd, TIMER_FRAME, ms, None);
                }
            }
        }
    }

    fn notch_pacing(&self) -> Pacing {
        match self.frame_ms {
            0 => Pacing::Idle,
            EVERY_REFRESH => Pacing::Refresh,
            ms => Pacing::After((self.last_frame + ms as f64 / 1000.0 - self.now()).max(0.0)),
        }
    }

    /// The main loop's question: when to draw next.
    pub fn pacing(&self) -> Pacing {
        if self.settings_window.as_ref().is_some_and(|w| w.wants_frames()) || crate::onboarding_window::wants_frames() {
            return Pacing::Refresh;
        }
        self.notch_pacing()
    }

    /// The main loop's draw: the settings window's Anchor and Dock step
    /// while they move; the notch draws when it is due.
    pub fn pump(&mut self) {
        if let Some(window) = self.settings_window.as_mut().filter(|w| w.wants_frames()) {
            window.frame();
        }
        if crate::onboarding_window::wants_frames() {
            crate::onboarding_window::frame();
        }
        match self.notch_pacing() {
            Pacing::Refresh => self.frame(),
            Pacing::After(secs) if secs < 0.001 => self.frame(),
            _ => {}
        }
    }

    /// The fallback timer: draw only when the main loop has not (it is
    /// stuck in a modal loop), so frames are never doubled.
    pub(super) fn frame_timer(&mut self) {
        let overdue = if self.frame_ms == EVERY_REFRESH { 0.03 } else { self.frame_ms as f64 / 1000.0 * 1.5 };
        if self.now() - self.last_frame >= overdue {
            self.frame();
        }
    }

    /// Open after the pointer rested long enough; close after it left.
    fn open_or_close_on_time(&mut self, t: f64) -> bool {
        if self.pointer.inside && self.may_open_on_hover() && t - self.pointer.entered >= self.look().hover_delay() {
            self.open_from_hover();
        }
        if let Some(at) = self.close_at {
            if t >= at && !self.pointer.inside && self.keyboard.is_none() {
                self.open = false;
                self.close_at = None;
                return true;
            }
        }
        false
    }

    /// Take every queued toast `drop` says to hand over without drawing:
    /// play its sound and report it delivered (or expired).
    fn deliver_unseen(&mut self, unix: i64, acks: &mut Vec<Ack>, drop: impl Fn(&App, &Toast) -> bool, why: &str) {
        if !self.queue.iter().any(|t| drop(self, t)) {
            return;
        }
        let mut keep = VecDeque::with_capacity(self.queue.len());
        while let Some(toast) = self.queue.pop_front() {
            if !drop(self, &toast) {
                keep.push_back(toast);
                continue;
            }
            let expired = toast.expired_at(unix);
            if !expired && toast.chime {
                play_toast_sound(&toast);
            }
            if !expired {
                log::debug(why);
                self.arm_follow_up(&toast, unix);
                // Heard but not seen: a copy waits for the app to close.
                if let Some(copy) = super::follow_up::waiting_copy(&toast, unix) {
                    keep.push_back(copy);
                }
            }
            if let Some(token) = toast.delivery_token {
                acks.push((toast.module, token, !expired));
            }
        }
        self.queue = keep;
    }

    /// Advance the toast on screen and the queue. True if the notch must
    /// re-place itself (a reminder came or went).
    fn advance_toasts(&mut self, t: f64, unix: i64, acks: &mut Vec<Ack>) -> bool {
        self.deliver_unseen(unix, acks, |_, toast| sound_only(toast), "early reminder: sound only");
        if self.hidden {
            self.deliver_unseen(
                unix,
                acks,
                |app, toast| delivers_hidden(toast) && !app.shows_over_fullscreen(toast),
                "reminder delivered behind a full-screen app",
            );
        }
        // Toasts wait while the panel is open, and while the notch is
        // hidden, so nothing expires or sounds unseen.
        let next_may_show = self.showing.as_ref().map(|s| &s.toast).or_else(|| self.queue.front()).is_some_and(|t| self.shows_over_fullscreen(t));
        if self.mode() == Mode::Open || (self.hidden && !next_may_show) {
            return false;
        }
        let mut changed = false;
        if let Some(showing) = self.showing.as_mut() {
            // A prayer reminder stays until its button is pressed; the start
            // stays put so the effect's clock runs on smoothly.
            if showing.held(t) && showing.until - t < 1.0 {
                showing.end_at(t + 1.0);
            }
            if t >= showing.until && !self.pointer.inside {
                self.showing = None;
                changed = true;
            }
        }
        while self.showing.is_none() {
            let Some(toast) = self.queue.pop_front() else { break };
            if toast.expired_at(unix) {
                if let Some(token) = toast.delivery_token {
                    acks.push((toast.module, token, false));
                }
                continue;
            }
            if toast.chime {
                play_toast_sound(&toast);
            }
            self.arm_follow_up(&toast, unix);
            if let Some(token) = toast.delivery_token.clone() {
                acks.push((toast.module, token, true));
            }
            self.showing = Some(Showing { until: t + toast.secs as f64, toast, acked: false });
            changed = true;
            // Another always-on-top window may have covered the notch.
            self.raise();
        }
        changed
    }

    pub fn frame(&mut self) {
        let t = self.now();
        let unix = crate::time::unix_now().round() as i64;
        let dt = (t - self.last_frame).clamp(0.0, 0.1) as f32;
        self.last_frame = t;
        // A reminder or an opened panel must take clicks again at once.
        self.sync_passthrough();

        // Closed, the notch reopens on the panel picked last.
        if self.mode() == Mode::Resting {
            if let Some(i) = self.remembered_tab() {
                self.tab = i;
                self.switch.shown = i;
            }
        }
        let mut acks = Vec::new();
        // An acknowledged adhan plays to its minimum, then fades.
        self.adhan_finishing = sound::adhan_step();
        let closed = self.open_or_close_on_time(t);
        if self.advance_toasts(t, unix, &mut acks) || closed {
            // Reminders come top-centre on their monitor; the resting notch
            // goes back to its own edge and position.
            self.place();
            self.sync_visibility();
        }

        let mode = self.mode();
        if mode != self.shown_mode {
            self.previous_mode = self.shown_mode;
            self.shown_mode = mode;
            self.mode_at = t;
        }

        // A new tab slides in from the side it was picked on.
        if self.tab != self.switch.shown {
            if self.mode() == Mode::Open {
                self.switch.previous = self.switch.shown;
                self.switch.at = t;
                self.switch.direction = if self.tab >= self.switch.shown { 1.0 } else { -1.0 };
            }
            self.switch.shown = self.tab;
        }

        let target = self.target();
        let mut size = [self.size.0, self.size.1, self.size.2];
        let mut velocity = [self.velocity.0, self.velocity.1, self.velocity.2];
        let mut left = spring(&mut size, &mut velocity, [target.0, target.1, target.2], dt);
        self.size = (size[0], size[1], size[2]);
        self.velocity = (velocity[0], velocity[1], velocity[2]);
        // Floating off and docking onto the edge use one soft curve with
        // the resize, so the two read as a single motion.
        let float = self.float_target();
        if (self.float_gap - float).abs() > 0.05 {
            self.float_gap += (float - self.float_gap) * (1.0 - (-dt * 13.0).exp());
            left = left.max(0.31);
        } else {
            self.float_gap = float;
        }

        self.render(target, left);

        // Acknowledge after drawing: a crash before this leaves the reminder
        // to be recovered (possibly twice), never silently lost.
        for (module, token, drawn) in acks {
            self.call(module, |m, c| if drawn { m.toast_presented(&token, c) } else { m.toast_expired(&token, c) });
        }
        self.choose_next_frame(t, left);
        self.sync_visibility();
    }

    /// The panel whose content is on screen now, if any: the open tab,
    /// the Full notch's live wings, or the Pill's glance. Music playing in
    /// a panel nobody can see must not keep the notch redrawing.
    fn drawn_module(&self) -> Option<usize> {
        match self.mode() {
            Mode::Open => Some(self.tab),
            Mode::Resting => match self.look() {
                crate::store::NotchStyle::Full => self.live_module(),
                crate::store::NotchStyle::Pill => {
                    let title = self.settings.pill_module.title()?;
                    self.modules.iter().position(|m| m.title() == title)
                }
                _ => None,
            },
            Mode::Reminder => None,
        }
    }

    fn choose_next_frame(&mut self, t: f64, left: f32) {
        let reminder_moving = self.showing.as_ref().is_some_and(|s| {
            s.toast.presentation.as_ref().is_some_and(|p| {
                p.animate && (t - s.started() < crate::notification::animation_seconds(p.style) || s.until - t < 0.4 || effect_repeats(s, t))
            })
        });
        // The Pill's glance is fading in or out. (The visualiser's bars keep
        // moving through `panel_live`, since Media animates while it plays.)
        let glance_moving = self.look() == crate::store::NotchStyle::Pill
            && self.mode() == Mode::Resting
            && (self.glance_fade.0 - if self.pill_glance().is_some() { 1.0 } else { 0.0 }).abs() > 0.0;
        let panel_live = self.drawn_module().is_some_and(|i| self.panel_on(i) && self.modules[i].animating());
        // The edge lights travel far each frame: give them every refresh.
        let lights = reminder_moving && self.reminder_style() == Some(NotificationStyle::Indicator);
        if !self.visible {
            // Nothing on screen to draw. An acknowledged adhan still fades
            // out on its own clock.
            self.set_frame_ms(if self.adhan_finishing { 33 } else { 0 });
            return;
        }
        let moving = left > 0.0 || t - self.switch.at < 0.6 || t - self.mode_at < 0.4 || lights;
        if moving {
            self.request_frame();
        } else if reminder_moving || glance_moving || panel_live || self.close_at.is_some() || self.pointer.inside || self.adhan_finishing {
            // 60 fps for moving content in the open panel, 30 otherwise.
            self.set_frame_ms(if self.mode() == Mode::Open && panel_live { 16 } else { 33 });
        } else if let Some(showing) = &self.showing {
            // Wake for the exit fade.
            let wait = (showing.until - t - 0.22).max(0.033);
            self.set_frame_ms(((wait * 1000.0) as u32).max(33));
        } else {
            self.set_frame_ms(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spring_settles_on_its_target_at_any_frame_rate() {
        for fps in [30.0f32, 60.0, 144.0, 240.0] {
            let (mut x, mut v) = ([56.0, 24.0, 6.0], [0.0; 3]);
            let mut frames = 0;
            while spring(&mut x, &mut v, [520.0, 230.0, 26.0], 1.0 / fps) > 0.0 {
                frames += 1;
                assert!(frames < fps as usize * 3, "{fps} fps never settled");
            }
            assert_eq!(x, [520.0, 230.0, 26.0]);
        }
    }

    #[test]
    fn the_spring_never_overshoots() {
        let (mut x, mut v) = ([0.0; 3], [0.0; 3]);
        let mut peak = 0.0f32;
        let mut last = 0.0f32;
        for _ in 0..240 {
            spring(&mut x, &mut v, [100.0, 0.0, 0.0], 1.0 / 120.0);
            assert!(x[0] >= last, "moved backwards: {last} then {}", x[0]);
            last = x[0];
            peak = peak.max(x[0]);
        }
        assert!(peak <= 100.0 && peak > 99.0, "peak {peak}");
    }

    #[test]
    fn content_fades_in_without_dipping() {
        let mut last = 0.0;
        for k in 0..60 {
            let a = content_fade(k as f64 / 60.0, 0.06, 0.2);
            assert!(a >= last);
            last = a;
        }
        assert_eq!(last, 1.0);
    }

    #[test]
    fn ease_out_runs_from_zero_to_one() {
        assert_eq!(ease_out(-1.0), 0.0);
        assert_eq!(ease_out(2.0), 1.0);
        assert!(ease_out(0.5) > 0.5);
    }
}
