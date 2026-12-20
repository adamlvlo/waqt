//! Prayer-notification preferences and presentation coordination.
//!
//! Rendering stays in the native Direct2D host. This module owns the typed,
//! versioned choices and the rules that decide whether a durable event may be
//! presented, deferred or discarded.

use std::collections::{BTreeMap, HashSet};

use crate::prayer::schedule::Prayer;
use crate::store;
use windows::Win32::Foundation::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};

pub const PREFERENCES_VERSION: u32 = 1;
pub const PREFERENCES_FILE: &str = "notification-presentation.txt";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NotificationStyle {
    Indicator,
    TimeCapsule,
    #[default]
    PrayerCard,
    AmbientWash,
    ImmersiveRings,
}

impl NotificationStyle {
    pub const ALL: [Self; 5] = [
        Self::Indicator,
        Self::TimeCapsule,
        Self::PrayerCard,
        Self::AmbientWash,
        Self::ImmersiveRings,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Indicator => "indicator",
            Self::TimeCapsule => "time-capsule",
            Self::PrayerCard => "prayer-card",
            Self::AmbientWash => "ambient-wash",
            Self::ImmersiveRings => "immersive-rings",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Indicator => "Indicator",
            Self::TimeCapsule => "Time",
            Self::PrayerCard => "Prayer",
            Self::AmbientWash => "Ambient",
            Self::ImmersiveRings => "Immersive",
        }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.key() == value)
    }

    pub const fn uses_screen_overlay(self) -> bool {
        matches!(self, Self::AmbientWash | Self::ImmersiveRings)
    }

    /// Styles that draw on the screen-wide overlay window: the screen-wide
    /// styles, and the Indicator's brief pulse along the screen edge.
    pub const fn draws_on_overlay(self) -> bool {
        matches!(self, Self::Indicator | Self::AmbientWash | Self::ImmersiveRings)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlertPhase {
    Upcoming {
        minutes: u32,
    },
    #[default]
    OnTime,
    Late {
        minutes: u32,
    },
    /// The prayer's time runs out in this many minutes.
    EndsSoon {
        minutes: u32,
    },
}

impl AlertPhase {
    pub fn supporting_copy(self) -> String {
        match self {
            Self::Upcoming { minutes: 1 } => "Begins in 1 minute".to_owned(),
            Self::Upcoming { minutes } => format!("Begins in {minutes} minutes"),
            Self::OnTime => "Time to pray".to_owned(),
            Self::Late { minutes: 1 } => "Began 1 minute ago".to_owned(),
            Self::Late { minutes } => format!("Began {minutes} minutes ago"),
            Self::EndsSoon { minutes: 1 } => "Time ends in 1 minute".to_owned(),
            Self::EndsSoon { minutes } => format!("Time ends in {minutes} minutes"),
        }
    }

    pub const fn is_late(self) -> bool {
        matches!(self, Self::Late { .. })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MonitorTarget {
    #[default]
    Selected,
    Primary,
    Pointer,
}

impl MonitorTarget {
    fn key(self) -> &'static str {
        match self {
            Self::Selected => "selected",
            Self::Primary => "primary",
            Self::Pointer => "pointer",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        match value {
            "selected" => Some(Self::Selected),
            "primary" => Some(Self::Primary),
            "pointer" => Some(Self::Pointer),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReducedMotion {
    #[default]
    System,
    Always,
    Never,
}

impl ReducedMotion {
    fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Always => "always",
            Self::Never => "never",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "always" => Some(Self::Always),
            "never" => Some(Self::Never),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationPreferences {
    pub default_style: NotificationStyle,
    pub per_prayer: BTreeMap<Prayer, NotificationStyle>,
    pub duration_seconds: u32,
    /// Visual strength from 0 to 100. Renderers clamp again at use sites.
    pub intensity: u8,
    pub animations: bool,
    /// Whether prayer presentations may use the existing selected sound.
    pub sound: bool,
    pub monitor_target: MonitorTarget,
    pub reduced_motion: ReducedMotion,
    /// Show prayer reminders over full-screen apps and games (a game in
    /// true exclusive mode may still only hear the sound).
    pub over_borderless: bool,
    /// Come back to an unanswered prayer-time reminder every few minutes.
    pub follow_ups: bool,
    /// Play the full adhan when a prayer time arrives (early reminders
    /// always use the chosen chime).
    pub adhan: bool,
    /// Adhan volume, 0..100.
    pub adhan_volume: u8,
}

/// The adhan volume steps Settings offers.
pub const ADHAN_VOLUMES: [u8; 3] = [40, 70, 100];

impl Default for NotificationPreferences {
    fn default() -> Self {
        Self {
            default_style: NotificationStyle::PrayerCard,
            per_prayer: BTreeMap::new(),
            duration_seconds: 20,
            intensity: 50,
            animations: true,
            sound: true,
            monitor_target: MonitorTarget::Selected,
            reduced_motion: ReducedMotion::System,
            over_borderless: true,
            follow_ups: true,
            adhan: true,
            adhan_volume: 70,
        }
    }
}

impl NotificationPreferences {
    pub fn load() -> Self {
        Self::decode(&store::read(PREFERENCES_FILE))
    }

    pub fn save(&self) {
        store::write(PREFERENCES_FILE, &self.encode());
    }

    pub fn style_for(&self, prayer: Prayer) -> NotificationStyle {
        self.per_prayer.get(&prayer).copied().unwrap_or(self.default_style)
    }

    pub fn set_default_style(style: NotificationStyle) {
        let mut preferences = Self::load();
        preferences.default_style = style;
        preferences.save();
    }

    pub fn decode(raw: &str) -> Self {
        let values = store::parse_kv(raw);
        if values
            .get("version")
            .and_then(|value| value.parse::<u32>().ok())
            .is_some_and(|version| version != PREFERENCES_VERSION)
        {
            return Self::default();
        }
        let mut preferences = Self::default();

        // Pre-version foundation builds may have used either key. Both are
        // migrated to the versioned `default_style` field on the next save.
        preferences.default_style = values
            .get("default_style")
            .or_else(|| values.get("notification_style"))
            .or_else(|| values.get("style"))
            .and_then(|value| NotificationStyle::from_key(value))
            .unwrap_or_default();
        preferences.duration_seconds = values
            .get("duration_seconds")
            .and_then(|value| value.parse().ok())
            .unwrap_or(20)
            .clamp(3, 30);
        preferences.intensity = values.get("intensity").and_then(|value| value.parse().ok()).unwrap_or(50).min(100);
        preferences.animations = bool_value(&values, "animations", true);
        preferences.sound = bool_value(&values, "sound", true);
        preferences.over_borderless = bool_value(&values, "over_borderless", true);
        preferences.follow_ups = bool_value(&values, "follow_ups", true);
        preferences.adhan = bool_value(&values, "adhan", true);
        preferences.adhan_volume = values
            .get("adhan_volume")
            .and_then(|value| value.parse().ok())
            .unwrap_or(70u8)
            .clamp(10, 100);
        preferences.monitor_target = values
            .get("monitor_target")
            .and_then(|value| MonitorTarget::from_key(value))
            .unwrap_or_default();
        preferences.reduced_motion = values
            .get("reduced_motion")
            .and_then(|value| ReducedMotion::from_key(value))
            .unwrap_or_default();

        for prayer in PRAYERS {
            if let Some(style) = values
                .get(&format!("style_{}", prayer_key(prayer)))
                .and_then(|value| NotificationStyle::from_key(value))
            {
                preferences.per_prayer.insert(prayer, style);
            }
        }
        preferences
    }

    pub fn encode(&self) -> String {
        let mut values = BTreeMap::new();
        values.insert("version".to_owned(), PREFERENCES_VERSION.to_string());
        values.insert("default_style".to_owned(), self.default_style.key().to_owned());
        values.insert("duration_seconds".to_owned(), self.duration_seconds.clamp(3, 30).to_string());
        values.insert("intensity".to_owned(), self.intensity.min(100).to_string());
        values.insert("animations".to_owned(), bool_key(self.animations).to_owned());
        values.insert("sound".to_owned(), bool_key(self.sound).to_owned());
        values.insert("over_borderless".to_owned(), bool_key(self.over_borderless).to_owned());
        values.insert("follow_ups".to_owned(), bool_key(self.follow_ups).to_owned());
        values.insert("adhan".to_owned(), bool_key(self.adhan).to_owned());
        values.insert("adhan_volume".to_owned(), self.adhan_volume.clamp(10, 100).to_string());
        values.insert("monitor_target".to_owned(), self.monitor_target.key().to_owned());
        values.insert("reduced_motion".to_owned(), self.reduced_motion.key().to_owned());
        for (prayer, style) in &self.per_prayer {
            values.insert(format!("style_{}", prayer_key(*prayer)), style.key().to_owned());
        }
        store::write_kv(&values)
    }
}

const PRAYERS: [Prayer; 5] = [Prayer::Fajr, Prayer::Dhuhr, Prayer::Asr, Prayer::Maghrib, Prayer::Isha];

fn prayer_key(prayer: Prayer) -> &'static str {
    match prayer {
        Prayer::Fajr => "fajr",
        Prayer::Dhuhr => "dhuhr",
        Prayer::Asr => "asr",
        Prayer::Maghrib => "maghrib",
        Prayer::Isha => "isha",
    }
}

fn bool_value(values: &BTreeMap<String, String>, key: &str, default: bool) -> bool {
    values.get(key).map_or(default, |value| matches!(value.as_str(), "1" | "true"))
}

fn bool_key(value: bool) -> &'static str {
    if value {
        "1"
    } else {
        "0"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub event_id: Option<String>,
    pub style: NotificationStyle,
    pub expires_at: Option<i64>,
    pub duration_seconds: u32,
    pub intensity: u8,
    pub animate: bool,
    pub play_sound: bool,
    pub monitor_target: MonitorTarget,
    pub preview: bool,
    pub prayer: Prayer,
    pub phase: AlertPhase,
    pub scheduled_time: String,
    /// May show over a borderless full-screen app.
    pub over_borderless: bool,
    /// The prayer-time sound is the adhan (else the chosen chime).
    pub adhan: bool,
    pub adhan_volume: u8,
    /// 0 for the reminder itself; 1.. for each follow-up after it went
    /// unanswered.
    pub follow_up: u8,
    /// Unix seconds this prayer's time runs out (the next prayer, or
    /// sunrise for Fajr; None for Isha, which lasts the night).
    pub ends_at: Option<i64>,
    /// A copy of a reminder that went off behind a full-screen app without
    /// being drawn: it waits, unsounded, for the app to close.
    pub waiting: bool,
}

impl Presentation {
    pub fn live(
        event_id: String,
        prayer: Prayer,
        phase: AlertPhase,
        scheduled_time: String,
        expires_at: i64,
        preferences: &NotificationPreferences,
    ) -> Self {
        let selected_style = preferences.style_for(prayer);
        // Recovery should never surprise someone with a screen-wide effect.
        // The content still says when the prayer began, but the treatment is
        // the quiet shared Prayer card.
        let style = if phase.is_late() && selected_style.uses_screen_overlay() {
            NotificationStyle::PrayerCard
        } else {
            selected_style
        };
        Self {
            event_id: Some(event_id),
            style,
            expires_at: Some(expires_at),
            duration_seconds: preferences.duration_seconds,
            intensity: preferences.intensity,
            animate: preferences.animations && motion_allowed(preferences.reduced_motion),
            play_sound: preferences.sound,
            monitor_target: preferences.monitor_target,
            preview: false,
            prayer,
            phase,
            scheduled_time,
            over_borderless: preferences.over_borderless,
            adhan: preferences.adhan,
            adhan_volume: preferences.adhan_volume,
            follow_up: 0,
            ends_at: None,
            waiting: false,
        }
    }

    pub fn preview(style: NotificationStyle) -> Self {
        Self::preview_with_preferences(style, &NotificationPreferences::default())
    }

    pub fn preview_with_preferences(style: NotificationStyle, preferences: &NotificationPreferences) -> Self {
        Self {
            event_id: None,
            style,
            expires_at: None,
            duration_seconds: preferences.duration_seconds.min(8),
            intensity: preferences.intensity,
            animate: preferences.animations && motion_allowed(preferences.reduced_motion),
            play_sound: false,
            monitor_target: preferences.monitor_target,
            preview: true,
            prayer: Prayer::Asr,
            phase: AlertPhase::OnTime,
            scheduled_time: "13:43".to_owned(),
            over_borderless: preferences.over_borderless,
            adhan: preferences.adhan,
            adhan_volume: preferences.adhan_volume,
            follow_up: 0,
            ends_at: None,
            waiting: false,
        }
    }

    pub fn supporting_copy(&self) -> String {
        self.phase.supporting_copy()
    }

    /// Early reminders (5, 10 or 15 minutes before) are a sound only: no
    /// card and no screen effect, so they never get in the way of a game.
    /// Only the prayer time itself is presented on screen.
    pub fn sound_only(&self) -> bool {
        !self.preview && matches!(self.phase, AlertPhase::Upcoming { .. })
    }

    /// Whether it asks to be acknowledged with its "going to pray" button:
    /// every presentation that is drawn (the prayer time, a late catch-up,
    /// and previews, so the button can be seen from Settings).
    pub fn prompts(&self) -> bool {
        !self.sound_only()
    }

    /// Whether it stays (and its effect keeps playing) until acknowledged:
    /// the prayer time itself, and previews (for up to
    /// `PREVIEW_HOLD_SECONDS`). A late catch-up leaves after its duration.
    pub fn holds(&self) -> bool {
        self.preview || self.waiting || matches!(self.phase, AlertPhase::OnTime | AlertPhase::EndsSoon { .. })
    }
}

/// A preview waits this long for its button before leaving by itself.
pub const PREVIEW_HOLD_SECONDS: f64 = 30.0;
/// Acknowledging stops the adhan only once it has played this long, so
/// the call to prayer is always heard, however quickly the button is
/// pressed. (Early reminders are a chime and stop at once.)
pub const ADHAN_MIN_SECONDS: f64 = 10.0;
/// How long the adhan takes to fade out once it may stop.
pub const ADHAN_FADE_SECONDS: f64 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionFrame {
    pub surface: f32,
    pub text: f32,
    pub pulse: f32,
    pub effect: f32,
}

fn cubic_out(value: f32) -> f32 {
    let inverse = 1.0 - value.clamp(0.0, 1.0);
    1.0 - inverse * inverse * inverse
}

/// Deterministic, clamped presentation motion. The host supplies monotonic
/// elapsed time and stops requesting frames once the entrance has settled.
pub fn motion_frame(style: NotificationStyle, elapsed_seconds: f64, animate: bool) -> MotionFrame {
    if !animate {
        return MotionFrame {
            surface: 1.0,
            text: 1.0,
            pulse: 0.5,
            effect: 1.0,
        };
    }
    let elapsed = elapsed_seconds.max(0.0) as f32;
    let surface_duration = match style {
        NotificationStyle::Indicator => 0.18,
        NotificationStyle::TimeCapsule => 0.30,
        NotificationStyle::PrayerCard => 0.38,
        NotificationStyle::AmbientWash => 0.40,
        NotificationStyle::ImmersiveRings => 0.22,
    };
    let effect_duration = match style {
        NotificationStyle::AmbientWash => 0.90,
        NotificationStyle::ImmersiveRings => 1.25,
        _ => surface_duration,
    };
    let surface = cubic_out(elapsed / surface_duration);
    let text = cubic_out(((elapsed / surface_duration) - 0.28) / 0.72);
    let effect = cubic_out(elapsed / effect_duration);
    let pulse = if style == NotificationStyle::Indicator && elapsed < 0.85 {
        0.5 + 0.5 * (elapsed / 0.85 * std::f32::consts::PI).sin()
    } else {
        0.5
    };
    MotionFrame {
        surface,
        text,
        pulse,
        effect,
    }
}

pub const fn animation_seconds(style: NotificationStyle) -> f64 {
    match style {
        NotificationStyle::Indicator => INDICATOR_SECONDS,
        NotificationStyle::TimeCapsule => CAPSULE_SECONDS,
        NotificationStyle::PrayerCard => 0.38,
        NotificationStyle::AmbientWash => AMBIENT_SECONDS,
        NotificationStyle::ImmersiveRings => IMMERSIVE_SECONDS,
    }
}

/// Indicator: the ring turns into a bell that rings, while two thin lights
/// run from the notch around the screen edge, one each way, cross at the
/// bottom and come back round to the notch, where the bell rings again.
/// The entrance is the first lap; held reminders keep lapping.
pub const INDICATOR_SECONDS: f64 = PULSE_START as f64 + LAP_SECONDS as f64 + 2.4;
/// Time capsule: the pill grows, drops a little and names the prayer.
pub const CAPSULE_SECONDS: f64 = 0.9;
const PULSE_START: f32 = 0.42;
/// One lap: from the notch, all the way round, back to the notch.
const LAP_SECONDS: f32 = 5.6;
/// The pause at the notch before the next lap.
const LAP_REST: f32 = 0.9;
pub const LAP_PERIOD: f64 = (LAP_SECONDS + LAP_REST) as f64;
/// Immersive repeats its ripples (every this many seconds) for as long as
/// the adhan plays.
pub const IMMERSIVE_PERIOD: f64 = 6.0;

fn back_out(value: f32) -> f32 {
    let x = value.clamp(0.0, 1.0) - 1.0;
    let c = 1.6;
    1.0 + (c + 1.0) * x * x * x + c * x * x
}

/// The Indicator's ring-to-bell morph at this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BellFrame {
    /// The countdown ring, 1 = as it rests, 0 = gone.
    pub ring: f32,
    /// The bell's size, 0 = not yet, 1 = full (overshoots a little).
    pub bell: f32,
    /// The bell's swing, in radians (clockwise), settling to 0.
    pub swing: f32,
}

pub fn bell_frame(elapsed_seconds: f64, animate: bool, looping: bool) -> BellFrame {
    if !animate {
        return BellFrame { ring: 0.0, bell: 1.0, swing: 0.0 };
    }
    let e = elapsed_seconds.max(0.0) as f32;
    let ring = 1.0 - cubic_out(e / 0.36);
    let bell = back_out((e - 0.20) / 0.40);
    let swing_at = |rung: f32, size: f32| {
        if (0.0..2.4).contains(&rung) {
            size * (std::f32::consts::TAU * rung / 0.52).sin() * (-rung * 1.9).exp()
        } else {
            0.0
        }
    };
    let mut swing = swing_at(e - 0.55, 0.42);
    // The lights coming home ring it again, a little more softly.
    let home = ((e - PULSE_START - LAP_SECONDS) / (LAP_SECONDS + LAP_REST)).floor();
    if home >= 0.0 && (looping || home == 0.0) {
        let arrived = e - (PULSE_START + LAP_SECONDS + home * (LAP_SECONDS + LAP_REST));
        swing += swing_at(arrived, 0.28);
    }
    BellFrame { ring, bell, swing }
}

/// The Indicator's edge lights: how far each has gone round (0 at the
/// notch, 0.5 where they cross at the bottom centre, 1 back at the notch)
/// and their opacity. One lap, or one after another while `looping`.
pub fn edge_pulse(elapsed_seconds: f64, animate: bool, looping: bool) -> Option<(f32, f32)> {
    if !animate {
        return None;
    }
    let since = elapsed_seconds as f32 - PULSE_START;
    if since < 0.0 || (!looping && since >= LAP_SECONDS) {
        return None;
    }
    let u = (since % (LAP_SECONDS + LAP_REST)) / LAP_SECONDS;
    if u >= 1.0 {
        return None;
    }
    // Leaves gently, keeps a steady pace round the screen, and slows as it
    // reaches home.
    let reach = 0.5 - 0.5 * (std::f32::consts::PI * u).cos();
    let opacity = cubic_out(u / 0.06) * (1.0 - ((u - 0.9) / 0.1).clamp(0.0, 1.0)).powf(1.4);
    Some((reach, opacity))
}

/// The edge glow between repeated Immersive bursts: it rests on the hold
/// level and swells gently with each new burst, never dropping to dark.
pub fn repeat_glow(local_seconds: f64) -> f32 {
    let x = (local_seconds as f32 / 3.0).clamp(0.0, 1.0);
    GLOW_HOLD + (1.0 - GLOW_HOLD) * 0.8 * (std::f32::consts::PI * x).sin()
}

/// Ambient: fade in, three breaths that settle, then a steady glow.
pub const AMBIENT_SECONDS: f64 = 5.0;
/// Immersive: a burst of ripples from the notch, then a steady glow.
pub const IMMERSIVE_SECONDS: f64 = 3.8;
pub const RIPPLES: usize = 5;
const RIPPLE_GAP: f32 = 0.42;
const RIPPLE_LIFE: f32 = 2.0;
/// Edge-glow strength the screen-wide styles hold after their entrance.
const GLOW_HOLD: f32 = 0.62;

/// Strength (0..1) of the screen-edge glow of the screen-wide styles. The
/// motion is finite: once the entrance is over the value is constant, so
/// the overlay stops redrawing.
pub fn edge_glow(style: NotificationStyle, elapsed_seconds: f64, animate: bool) -> f32 {
    if !animate {
        return GLOW_HOLD;
    }
    let e = elapsed_seconds.max(0.0) as f32;
    match style {
        NotificationStyle::AmbientWash => {
            let fade = cubic_out(e / 0.5);
            let breathing = (e - 0.5).max(0.0);
            let decay = 1.0 - (breathing / 4.5).clamp(0.0, 1.0);
            let wave = 0.5 * (1.0 + (std::f32::consts::TAU * breathing / 1.5).cos());
            fade * (GLOW_HOLD + (1.0 - GLOW_HOLD) * wave * decay)
        }
        NotificationStyle::ImmersiveRings => {
            // Swells as the ripples leave, then settles on the hold level.
            let rise = cubic_out(e / 0.6);
            let settle = ((e - 0.6) / 2.4).clamp(0.0, 1.0);
            rise * (1.0 + (GLOW_HOLD - 1.0) * settle)
        }
        _ => 0.0,
    }
}

/// One ripple of the Immersive style: radius as a fraction of the distance
/// to the farthest screen corner, and its opacity. None before it starts
/// and after it has faded.
pub fn ripple(index: usize, elapsed_seconds: f64, animate: bool) -> Option<(f32, f32)> {
    if !animate {
        return None;
    }
    let local = elapsed_seconds as f32 - index as f32 * RIPPLE_GAP;
    if !(0.0..RIPPLE_LIFE).contains(&local) {
        return None;
    }
    let p = local / RIPPLE_LIFE;
    let reach = cubic_out(p);
    let opacity = (1.0 - p).powf(1.3) * cubic_out(local / 0.12);
    Some((reach, opacity))
}

/// A soft full-screen flash as the Immersive style begins.
pub fn entrance_flash(elapsed_seconds: f64, animate: bool) -> f32 {
    if !animate {
        return 0.0;
    }
    let e = elapsed_seconds.max(0.0) as f32;
    if e >= 0.7 {
        0.0
    } else {
        cubic_out(e / 0.12) * (1.0 - e / 0.7).powi(2)
    }
}

/// Fade the whole transient surface at the end without changing layout.
pub fn presentation_alpha(remaining_seconds: f64, animate: bool) -> f32 {
    if !animate {
        return 1.0;
    }
    cubic_out((remaining_seconds.max(0.0) as f32) / 0.22)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImmersiveEffectFrame {
    pub offset: f32,
    pub opacity: f32,
}

/// One restrained sweep followed by a retreat. It never loops.
pub fn immersive_effect_frame(elapsed_seconds: f64, animate: bool) -> ImmersiveEffectFrame {
    if !animate {
        return ImmersiveEffectFrame {
            offset: 1.0,
            opacity: 0.34,
        };
    }
    let elapsed = elapsed_seconds.max(0.0) as f32;
    if elapsed < 1.25 {
        let p = cubic_out(elapsed / 1.25);
        ImmersiveEffectFrame {
            offset: p,
            opacity: p * 0.72,
        }
    } else if elapsed < 1.50 {
        ImmersiveEffectFrame {
            offset: 1.0,
            opacity: 0.72,
        }
    } else if elapsed < 2.30 {
        let p = cubic_out((elapsed - 1.50) / 0.80);
        ImmersiveEffectFrame {
            offset: 1.0 - p * 0.28,
            opacity: (1.0 - p) * 0.72,
        }
    } else {
        ImmersiveEffectFrame {
            offset: 0.72,
            opacity: 0.0,
        }
    }
}

pub(crate) fn motion_allowed(preference: ReducedMotion) -> bool {
    match preference {
        ReducedMotion::Always => false,
        ReducedMotion::Never => true,
        ReducedMotion::System => {
            let mut enabled = BOOL(1);
            unsafe {
                SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some((&mut enabled as *mut BOOL).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
                .map_or(true, |_| enabled.as_bool())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationDecision {
    Present,
    Expired,
    Duplicate,
}

#[derive(Clone, Debug, Default)]
pub struct NotificationCoordinator {
    active: HashSet<String>,
}

impl NotificationCoordinator {
    /// Whether a live event may be presented now. Full screen no longer
    /// defers anything: the notch host delivers a reminder behind a
    /// full-screen app itself (the sound plays; borderless windows may still
    /// show the reminder), so prayer reminders never wait for a game to end.
    pub fn decide(&mut self, presentation: &Presentation, now: i64, _fullscreen: bool) -> PresentationDecision {
        let Some(event_id) = presentation.event_id.as_deref() else {
            return PresentationDecision::Present;
        };
        if presentation.expires_at.is_some_and(|deadline| now > deadline) {
            return PresentationDecision::Expired;
        }
        if self.active.contains(event_id) {
            return PresentationDecision::Duplicate;
        }
        self.active.insert(event_id.to_owned());
        PresentationDecision::Present
    }

    pub fn complete(&mut self, event_id: &str) {
        self.active.remove(event_id);
    }

    pub fn is_active(&self, event_id: &str) -> bool {
        self.active.contains(event_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_five_styles_round_trip() {
        assert_eq!(NotificationStyle::ALL.len(), 5);
        for style in NotificationStyle::ALL {
            assert_eq!(NotificationStyle::from_key(style.key()), Some(style));
        }
    }

    #[test]
    fn preferences_round_trip_global_and_per_prayer_styles() {
        let mut preferences = NotificationPreferences {
            default_style: NotificationStyle::TimeCapsule,
            duration_seconds: 24,
            intensity: 72,
            animations: false,
            sound: false,
            monitor_target: MonitorTarget::Pointer,
            reduced_motion: ReducedMotion::Always,
            follow_ups: false,
            ..Default::default()
        };
        preferences.per_prayer.insert(Prayer::Fajr, NotificationStyle::AmbientWash);
        preferences.per_prayer.insert(Prayer::Isha, NotificationStyle::ImmersiveRings);
        let decoded = NotificationPreferences::decode(&preferences.encode());
        assert_eq!(decoded, preferences);
        assert_eq!(decoded.style_for(Prayer::Dhuhr), NotificationStyle::TimeCapsule);
        assert_eq!(decoded.style_for(Prayer::Fajr), NotificationStyle::AmbientWash);
    }

    #[test]
    fn legacy_and_invalid_preferences_recover_safely() {
        let migrated = NotificationPreferences::decode("notification_style=indicator\nduration_seconds=999\nintensity=250\n");
        assert_eq!(migrated.default_style, NotificationStyle::Indicator);
        assert_eq!(migrated.duration_seconds, 30);
        assert_eq!(migrated.intensity, 100);

        let invalid = NotificationPreferences::decode("version=99\ndefault_style=indicator\nduration_seconds=40\n");
        assert_eq!(invalid, NotificationPreferences::default());
    }

    #[test]
    fn coordinator_presents_in_fullscreen_expires_and_prevents_duplicates() {
        let preferences = NotificationPreferences::default();
        let presentation = Presentation::live(
            "event".to_owned(),
            Prayer::Asr,
            AlertPhase::OnTime,
            "13:43".to_owned(),
            1_900,
            &preferences,
        );
        let mut coordinator = NotificationCoordinator::default();
        assert_eq!(coordinator.decide(&presentation, 1_800, true), PresentationDecision::Present);
        assert!(coordinator.is_active("event"));
        assert_eq!(coordinator.decide(&presentation, 1_801, false), PresentationDecision::Duplicate);
        coordinator.complete("event");
        assert!(!coordinator.is_active("event"));
        assert_eq!(coordinator.decide(&presentation, 1_901, false), PresentationDecision::Expired);
    }

    #[test]
    fn screen_wide_styles_can_present_over_supported_fullscreen_windows() {
        for style in [NotificationStyle::AmbientWash, NotificationStyle::ImmersiveRings] {
            let preferences = NotificationPreferences {
                default_style: style,
                ..Default::default()
            };
            let presentation = Presentation::live(
                format!("fullscreen-{}", style.key()),
                Prayer::Asr,
                AlertPhase::OnTime,
                "13:43".to_owned(),
                1_900,
                &preferences,
            );
            let mut coordinator = NotificationCoordinator::default();
            assert_eq!(coordinator.decide(&presentation, 1_800, true), PresentationDecision::Present);
        }
    }

    #[test]
    fn preview_is_isolated_from_live_delivery_state() {
        let mut coordinator = NotificationCoordinator::default();
        for style in NotificationStyle::ALL {
            let preview = Presentation::preview(style);
            assert_eq!(coordinator.decide(&preview, 1_800, false), PresentationDecision::Present);
            assert!(preview.event_id.is_none());
            assert!(preview.expires_at.is_none());
            assert!(!preview.play_sound);
        }
        assert!(coordinator.active.is_empty());
    }

    #[test]
    fn motion_is_clamped_and_reduced_motion_settles_immediately() {
        let start = motion_frame(NotificationStyle::PrayerCard, -1.0, true);
        let settled = motion_frame(NotificationStyle::PrayerCard, 10.0, true);
        let reduced = motion_frame(NotificationStyle::ImmersiveRings, 0.0, false);
        assert_eq!(start.surface, 0.0);
        assert_eq!(settled.surface, 1.0);
        assert_eq!(settled.text, 1.0);
        assert_eq!(
            reduced,
            MotionFrame {
                surface: 1.0,
                text: 1.0,
                pulse: 0.5,
                effect: 1.0,
            }
        );
    }

    #[test]
    fn indicator_uses_one_restrained_pulse() {
        let start = motion_frame(NotificationStyle::Indicator, 0.0, true).pulse;
        let peak = motion_frame(NotificationStyle::Indicator, 0.425, true).pulse;
        let settled = motion_frame(NotificationStyle::Indicator, 0.90, true).pulse;
        assert_eq!(start, 0.5);
        assert!(peak > 0.99);
        assert_eq!(settled, 0.5);
    }

    #[test]
    fn alert_copy_covers_upcoming_due_and_late_states() {
        assert_eq!(AlertPhase::Upcoming { minutes: 5 }.supporting_copy(), "Begins in 5 minutes");
        assert_eq!(AlertPhase::OnTime.supporting_copy(), "Time to pray");
        assert_eq!(AlertPhase::Late { minutes: 5 }.supporting_copy(), "Began 5 minutes ago");
    }

    #[test]
    fn late_screen_wide_alerts_use_the_quiet_prayer_card() {
        let mut preferences = NotificationPreferences {
            default_style: NotificationStyle::ImmersiveRings,
            ..Default::default()
        };
        let late = Presentation::live(
            "late".to_owned(),
            Prayer::Asr,
            AlertPhase::Late { minutes: 5 },
            "13:43".to_owned(),
            2_000,
            &preferences,
        );
        assert_eq!(late.style, NotificationStyle::PrayerCard);

        preferences.default_style = NotificationStyle::AmbientWash;
        let due = Presentation::live(
            "due".to_owned(),
            Prayer::Asr,
            AlertPhase::OnTime,
            "13:43".to_owned(),
            2_000,
            &preferences,
        );
        assert_eq!(due.style, NotificationStyle::AmbientWash);
    }

    #[test]
    fn immersive_sweep_is_clamped_and_does_not_loop() {
        let start = immersive_effect_frame(-1.0, true);
        let peak = immersive_effect_frame(1.4, true);
        let done = immersive_effect_frame(10.0, true);
        assert_eq!(start.opacity, 0.0);
        assert!(peak.opacity > 0.7);
        assert_eq!(done.opacity, 0.0);
        assert_eq!(immersive_effect_frame(0.0, false).opacity, 0.34);
    }

    #[test]
    fn screen_wide_effects_settle_and_stop_moving() {
        for style in [NotificationStyle::AmbientWash, NotificationStyle::ImmersiveRings] {
            let end = animation_seconds(style);
            let settled = edge_glow(style, end, true);
            assert!((settled - edge_glow(style, end + 10.0, true)).abs() < 1e-6);
            assert!((settled - GLOW_HOLD).abs() < 1e-3);
            assert_eq!(edge_glow(style, 0.0, false), GLOW_HOLD);
            // Strong at its peak, so it is noticeable over a game.
            let peak = (0..60).map(|k| edge_glow(style, k as f64 * 0.05, true)).fold(0.0, f32::max);
            assert!(peak > 0.95);
        }
        for index in 0..RIPPLES {
            assert!(ripple(index, IMMERSIVE_SECONDS, true).is_none());
            assert!(ripple(index, 0.0, false).is_none());
        }
        assert!(ripple(0, 0.5, true).is_some());
        assert_eq!(entrance_flash(1.0, true), 0.0);
    }

    #[test]
    fn indicator_bell_and_edge_pulse_finish_within_the_entrance() {
        let start = bell_frame(0.0, true, false);
        assert!(start.ring > 0.99 && start.bell.abs() < 1e-4);
        let end = bell_frame(INDICATOR_SECONDS, true, false);
        assert_eq!(end.ring, 0.0);
        assert!((end.bell - 1.0).abs() < 1e-4);
        assert!(end.swing.abs() < 0.01);
        assert_eq!(bell_frame(0.0, false, false).bell, 1.0);
        assert!(edge_pulse(0.0, true, false).is_none());
        assert!(edge_pulse(INDICATOR_SECONDS, true, false).is_none());
        assert!(edge_pulse(1.0, false, true).is_none());
        // One lap goes all the way round and home.
        let mut last = 0.0;
        for k in 0..140 {
            if let Some((reach, opacity)) = edge_pulse(PULSE_START as f64 + k as f64 * 0.04, true, false) {
                assert!(reach >= last && reach <= 1.0);
                assert!((0.0..=1.0).contains(&opacity));
                last = reach;
            }
        }
        assert!(last > 0.99);
        // Held, it laps again; the bell rings as each lap comes home.
        assert!(edge_pulse(PULSE_START as f64 + LAP_PERIOD + 1.0, true, true).is_some());
        assert!(edge_pulse(PULSE_START as f64 + LAP_PERIOD + 1.0, true, false).is_none());
        let home = PULSE_START as f64 + LAP_PERIOD * 2.0 + LAP_SECONDS as f64 + 0.13;
        assert!(bell_frame(home, true, true).swing.abs() > 0.05);
        // Repeated Immersive bursts swell from, and settle back on, the hold.
        assert!((repeat_glow(0.0) - GLOW_HOLD).abs() < 1e-4);
        assert!((repeat_glow(IMMERSIVE_PERIOD) - GLOW_HOLD).abs() < 1e-4);
        assert!(IMMERSIVE_PERIOD > IMMERSIVE_SECONDS);
    }

    #[test]
    fn exit_alpha_is_clamped_and_reduced_motion_stays_static() {
        assert_eq!(presentation_alpha(-1.0, true), 0.0);
        assert!(presentation_alpha(0.11, true) > 0.8);
        assert_eq!(presentation_alpha(1.0, true), 1.0);
        assert_eq!(presentation_alpha(0.0, false), 1.0);
    }

    #[test]
    fn preview_uses_preferences_without_enabling_sound_or_delivery_state() {
        let preferences = NotificationPreferences {
            duration_seconds: 30,
            intensity: 76,
            animations: false,
            sound: true,
            monitor_target: MonitorTarget::Pointer,
            reduced_motion: ReducedMotion::Never,
            ..Default::default()
        };
        let preview = Presentation::preview_with_preferences(NotificationStyle::AmbientWash, &preferences);
        assert_eq!(preview.duration_seconds, 8);
        assert_eq!(preview.intensity, 76);
        assert_eq!(preview.monitor_target, MonitorTarget::Pointer);
        assert!(!preview.animate);
        assert!(!preview.play_sound);
        assert!(preview.event_id.is_none());
    }
}
