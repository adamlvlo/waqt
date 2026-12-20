//! Offline prayer-time calculation.
//!
//! The calculator is independent of the UI, settings storage, system clock,
//! and Windows APIs so callers and tests must provide every input explicitly.

pub mod calc;
pub mod cities;
pub mod hijri;
pub mod locate;
pub mod onboarding;
pub mod schedule;
pub mod timezone;

/// Shown wherever prayer times are offered: they are calculated, not
/// taken from a mosque's timetable.
pub const DISCLAIMER: &str = "Prayer times are calculated on this PC from your location and the method you chose. They can differ from your local mosque by a few minutes, so please check them with your mosque and adjust them if needed.";
