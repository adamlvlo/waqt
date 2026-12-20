//! Finite, interruptible tweens. Every animation has a fixed duration and
//! reports when it has settled, so the frame loop can go back to sleep.

use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub enum Ease {
    /// Decelerating; the default for things appearing.
    OutCubic,
    /// Slight overshoot, for the organic "emerging" feel.
    OutBack,
    /// Accelerating; for things leaving.
    InCubic,
    InOutCubic,
}

impl Ease {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::OutCubic => 1.0 - (1.0 - t).powi(3),
            Ease::OutBack => {
                let c1 = 1.25;
                let c3 = c1 + 1.0;
                1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
            }
            Ease::InCubic => t * t * t,
            Ease::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    dur: f32,
    ease: Ease,
}

/// A value that may be gliding towards a target.
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    pub v: f32,
    tween: Option<Tween>,
}

impl Anim {
    pub const fn new(v: f32) -> Anim {
        Anim { v, tween: None }
    }

    /// Glide from the current value to `to` over `ms` milliseconds.
    pub fn to(&mut self, to: f32, ms: f32, ease: Ease) {
        if self.target() == to && (self.tween.is_some() || self.v == to) {
            return;
        }
        if ms <= 0.0 {
            self.set(to);
            return;
        }
        self.tween = Some(Tween {
            from: self.v,
            to,
            start: Instant::now(),
            dur: ms / 1000.0,
            ease,
        });
    }

    pub fn set(&mut self, v: f32) {
        self.v = v;
        self.tween = None;
    }

    pub fn target(&self) -> f32 {
        self.tween.map(|t| t.to).unwrap_or(self.v)
    }

    pub fn active(&self) -> bool {
        self.tween.is_some()
    }

    /// Advance to `now`. Returns true if the value changed.
    pub fn step(&mut self, now: Instant) -> bool {
        let Some(t) = self.tween else { return false };
        let k = (now - t.start).as_secs_f32() / t.dur;
        let old = self.v;
        if k >= 1.0 {
            self.v = t.to;
            self.tween = None;
        } else {
            self.v = t.from + (t.to - t.from) * t.ease.apply(k);
        }
        self.v != old
    }
}

pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
