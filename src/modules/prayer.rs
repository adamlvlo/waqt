//! The Prayer Times panel and the reminders behind it.
//!
//! Times are worked out on this PC by crate::prayer::calc for the chosen
//! place and shown in that place's time zone; nothing is fetched.
//!
//! Every location uses the Moonsighting Committee method (as the Pillars app
//! does): 18 degrees for Fajr and Isha, bounded by seasonal minutes from
//! sunrise and sunset. People choose only their location and whether Asr is
//! the earlier (Shafi'i) or later (Hanafi) time. Each prayer can be nudged by
//! a few minutes to match a local mosque or calendar.

use std::collections::BTreeMap;

use crate::gfx::*;
use crate::modules::{Ctx, Module, Rel, Toast};
use crate::notification::{AlertPhase, NotificationCoordinator, NotificationPreferences, Presentation, PresentationDecision};
use crate::prayer::calc::{calculate, AsrRule, Calculation, CalculationMethod, Coordinates, Date};
use crate::prayer::cities::{self, City};
use crate::prayer::onboarding::{self, Draft, DraftLocation};
use crate::prayer::schedule::{self, DeliveryMode, DeliveryPolicy, DeliveryState, Event, EventKind, ScheduleConfig};
use crate::prayer::timezone::{self, LocalNow};
use crate::store::{self, Sound};
use crate::time::{unix_now, Now};
use crate::ui::Ui;

pub const ACCENT: Color = hex(0xC7F41A);
pub const MOON: &str = "\u{E708}";

/// Fajr, Sunrise, Dhuhr, Asr, Maghrib, Isha.
pub const NAMES: [&str; 6] = ["Fajr", "Sunrise", "Dhuhr", "Asr", "Maghrib", "Isha"];

const PRAYER_INDICES: [usize; 5] = [0, 2, 3, 4, 5];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NextPrayer {
    index: usize,
    at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PrayerInterval {
    previous: NextPrayer,
    next: NextPrayer,
    progress: f32,
}

fn select_next_prayer(now: i64, today: [Option<i64>; 6], tomorrow: [Option<i64>; 6]) -> Option<NextPrayer> {
    PRAYER_INDICES
        .iter()
        .flat_map(|&index| {
            [today[index], tomorrow[index]]
                .into_iter()
                .flatten()
                .map(move |at| NextPrayer { index, at })
        })
        .filter(|prayer| prayer.at > now)
        .min_by_key(|prayer| prayer.at)
}

fn select_prayer_interval(now: i64, days: &[[Option<i64>; 6]]) -> Option<PrayerInterval> {
    let mut previous = None;
    let mut next = None;
    for day in days {
        for &index in &PRAYER_INDICES {
            let Some(at) = day[index] else { continue };
            let prayer = NextPrayer { index, at };
            if at <= now && previous.map_or(true, |current: NextPrayer| at > current.at) {
                previous = Some(prayer);
            } else if at > now && next.map_or(true, |current: NextPrayer| at < current.at) {
                next = Some(prayer);
            }
        }
    }
    let (previous, next) = (previous?, next?);
    let span = next.at - previous.at;
    if span <= 0 {
        return None;
    }
    let progress = ((now - previous.at) as f64 / span as f64).clamp(0.0, 1.0) as f32;
    Some(PrayerInterval { previous, next, progress })
}

fn format_countdown(seconds: i64) -> String {
    let seconds = seconds.max(0);
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 60 * 60 {
        format!("{}m", seconds / 60)
    } else {
        format!("{}h {}m", seconds / (60 * 60), (seconds % (60 * 60)) / 60)
    }
}

fn resting_clock(local: LocalNow) -> String {
    let rounded_minutes = (local.hour * 60 + local.minute + u32::from(local.second >= 30)) % (24 * 60);
    crate::time::clock(rounded_minutes / 60, rounded_minutes % 60)
}

fn reminder_copy(
    mode: DeliveryMode,
    kind: EventKind,
    prayer: &str,
    scheduled: &str,
    place: &str,
    lateness_seconds: i64,
) -> (String, String) {
    match (mode, kind) {
        (DeliveryMode::QuietCatchUp, _) => (
            format!("{prayer} prayer"),
            format!(
                "Prayer time began {} min ago · Scheduled for {scheduled} · {place}",
                lateness_seconds / 60
            ),
        ),
        (DeliveryMode::OnTime, EventKind::PreReminder { minutes }) => {
            (format!("{prayer} in {minutes} minutes"), format!("At {scheduled} · {place}"))
        }
        (DeliveryMode::OnTime, EventKind::OnTime) => (prayer.to_owned(), format!("Time to pray · {scheduled} · {place}")),
    }
}

fn scheduled_prayer_at(event: &Event) -> i64 {
    match event.kind {
        EventKind::PreReminder { minutes } => event.at + i64::from(minutes) * 60,
        EventKind::OnTime => event.at,
    }
}

pub const METHODS: [(&str, &str, CalculationMethod); 1] =
    [("moonsighting", "Moonsighting Committee", CalculationMethod::MoonsightingCommittee)];
pub const BEFORE: [u32; 4] = [0, 5, 10, 15];

pub const A_SETTINGS: u32 = 1;
pub const A_DONE: u32 = 2;
const A_PAGE: u32 = 3; // + sub-page
const A_SEARCH: u32 = 10;
const A_RESULT: u32 = 20; // + visible result index
const A_MANUAL: u32 = 40;
const A_COORDINATES: u32 = 41;
const A_TIMEZONE: u32 = 42;
const A_SYSTEM_TIMEZONE: u32 = 43;
const A_CONFIRM_LOCATION: u32 = 44;
const A_CANCEL_LOCATION: u32 = 45;
pub const A_ASR: u32 = 60; // + 0 Shafi, 1 Hanafi
pub const A_BEFORE: u32 = 70; // + index
pub const A_LIVE: u32 = 80;
pub const A_BELL: u32 = 90; // + prayer
pub const A_MINUS: u32 = 100; // + prayer
pub const A_PLUS: u32 = 110; // + prayer
/// Show the Islamic date on the expanded notch, and move it by a day.
pub const A_HIJRI: u32 = 120;
pub const A_HIJRI_MINUS: u32 = 121;
pub const A_HIJRI_PLUS: u32 = 122;
/// The furthest a prayer can be moved from its calculated time, in minutes.
const OFFSET_LIMIT: i32 = 30;
/// How far the Hijri date can be moved to match a local moon sighting.
pub const HIJRI_ADJUST_MAX: i32 = 2;
/// What the notch shows for the next prayer: + 0 its time, + 1 a countdown.
pub const A_NEXT_SHOWS: u32 = 123;
/// The Sunrise row in the notch's list of times, on or off.
pub const A_SUNRISE: u32 = 125;
const A_T_OK: u32 = 200;
const A_NOTIFICATION_OPTIONS: u32 = 201;
const A_STOP_ADHAN: u32 = 202;
const S_BACK: u32 = 300;
const S_NEXT: u32 = 301;
const S_SEARCH: u32 = 302;
const S_RESULT: u32 = 310;
const S_ADVANCED: u32 = 320;
const S_COORDINATES: u32 = 321;
const S_TIMEZONE: u32 = 322;
const S_CONFIRM_LOCATION: u32 = 323;
const S_ASR: u32 = 340;
const S_BELL: u32 = 350;
const S_BEFORE: u32 = 360;
const S_SOUND: u32 = 370;
const S_REOPEN: u32 = 390;
/// A time of day in hours as "HH:MM", always on the 24-hour clock.
pub fn hhmm24(hours: f64) -> String {
    match minute_of_day(hours) {
        Some(m) => format!("{:02}:{:02}", m / 60, m % 60),
        None => "--:--".into(),
    }
}

/// A time of day in hours, on the clock the user picked.
pub fn hhmm(hours: f64) -> String {
    match minute_of_day(hours) {
        Some(m) => crate::time::clock_full(m / 60, m % 60),
        None => "--:--".into(),
    }
}

/// Hours (possibly past midnight or before it) to a minute of the day.
fn minute_of_day(hours: f64) -> Option<u32> {
    hours.is_finite().then(|| ((hours * 60.0).round() as i64).rem_euclid(24 * 60) as u32)
}

/// This PC's offset from UTC right now, in hours.
fn pc_utc_offset() -> f64 {
    let now = unix_now();
    timezone::system_name()
        .ok()
        .and_then(|zone| timezone::local_at(now, &zone).ok())
        .map(|local| {
            let local_minutes = local.minutes();
            let utc_minutes = (now / 60.0).rem_euclid(1440.0);
            let diff = (local_minutes - utc_minutes + 720.0).rem_euclid(1440.0) - 720.0;
            (diff / 15.0).round() * 15.0 / 60.0
        })
        .unwrap_or(0.0)
}

fn valid_coordinates(latitude: f64, longitude: f64) -> bool {
    latitude.is_finite() && longitude.is_finite() && (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude)
}

/// A read-only snapshot of the prayer settings for the settings window.
/// Changes never go through this: they use `Module::action` with the
/// `A_*` ids above, so `Prayer` stays the single writer of `prayer.txt`.
#[derive(Clone, Debug, Default)]
pub struct PrayerView {
    /// Today's times in hours, offsets applied (NaN when unavailable).
    pub times: [f64; 6],
    pub bells: [bool; 6],
    pub offsets: [i32; 6],
    pub method: usize,
    pub hanafi: bool,
    /// Today's Asr by the earlier (standard) and later (Hanafi) rule, with
    /// the Asr nudge applied, for the two choices in settings.
    pub asr_times: [f64; 2],
    /// The expanded notch shows the Islamic date instead of the Gregorian.
    pub hijri_on: bool,
    pub hijri_adjust: i32,
    /// "6 Rajab 1448" for right now (the day turns at Maghrib).
    pub hijri_today: String,
    /// The notch leads with a countdown to the next prayer, not its time.
    pub countdown: bool,
    /// The notch lists Sunrise between Fajr and Dhuhr.
    pub sunrise_row: bool,
    pub before: u32,
    pub live_on: bool,
    pub place: String,
    pub coordinates: String,
    pub timezone: String,
    /// Next salah: (index into NAMES, "6:05 AM"), already tomorrow's Fajr
    /// after Isha.
    pub next: Option<(usize, String)>,
    /// Seconds until that salah begins.
    pub next_in: Option<i64>,
    /// Share of the current prayer interval that has passed (0..1).
    pub progress: Option<f32>,
    /// Local day of `next` relative to today: 0 today, 1 tomorrow.
    pub next_day: i32,
    /// The current interval drawn as a sky arc on the Overview hero.
    pub sky: Option<SkySpan>,
}

/// One end of the sky arc: a prayer, its clock and its local day
/// relative to today (-1 yesterday, 0 today, 1 tomorrow).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkyEnd {
    pub index: usize,
    pub clock: String,
    pub day: i32,
}

/// The interval from the previous prayer to the next one. The sun shows
/// from Fajr until Maghrib, the moon from Maghrib until the next Fajr.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkySpan {
    pub from: SkyEnd,
    pub to: SkyEnd,
    pub progress: f32,
    pub sun: bool,
}

/// Sun from Fajr (0), through Dhuhr (2) and Asr (3); moon after Maghrib (4)
/// and Isha (5). The switch happens exactly as Fajr or Maghrib begins.
pub fn sun_after(previous: usize) -> bool {
    previous < 4
}

// ------------------------------------------------------------------ module

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Main,
    Location,
    Reminders,
    Adjust,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum LocationMode {
    City,
    Manual,
}

#[derive(Clone)]
enum Editing {
    Search(String),
    Coordinates(String),
    Timezone(String),
}

#[derive(Clone)]
enum SetupEditing {
    Search,
    Coordinates,
    Timezone,
}

#[derive(Clone, Debug)]
struct LocationChoice {
    city_id: Option<u32>,
    name: String,
    latitude: f64,
    longitude: f64,
    timezone: String,
}

impl LocationChoice {
    fn city(city: City) -> Self {
        Self {
            city_id: Some(city.id),
            name: city.label(),
            latitude: city.latitude,
            longitude: city.longitude,
            timezone: city.timezone.to_owned(),
        }
    }

    fn manual(latitude: f64, longitude: f64, timezone: String) -> Option<Self> {
        (valid_coordinates(latitude, longitude) && (timezone == "system" || timezone::valid_name(&timezone))).then(|| Self {
            city_id: None,
            name: "Manual location".to_owned(),
            latitude,
            longitude,
            timezone,
        })
    }
}

#[derive(Clone)]
struct SetupWizard {
    draft: Draft,
    /// A highlighted choice that is not part of the onboarding draft until
    /// the user explicitly confirms it.
    pending_location: Option<DraftLocation>,
    required: bool,
    sound_seeded: bool,
    advanced: bool,
    search: String,
    results: Vec<City>,
    cursor: usize,
    coordinates: String,
    timezone: String,
    editing: Option<SetupEditing>,
    error: Option<String>,
}

impl SetupWizard {
    fn fresh() -> Self {
        Self {
            draft: Draft::fresh(Sound::Chime),
            pending_location: None,
            required: true,
            sound_seeded: false,
            advanced: false,
            search: String::new(),
            results: Vec::new(),
            cursor: 0,
            coordinates: String::new(),
            timezone: String::new(),
            editing: None,
            error: None,
        }
    }
}

#[derive(Clone)]
struct ScheduleCache {
    config_id: u64,
    local_date: Date,
    events: Vec<Event>,
}

#[derive(Clone)]
pub struct Prayer {
    location_mode: LocationMode,
    city_id: Option<u32>,
    city_name: String,
    lat: f64,
    lon: f64,
    /// IANA identifier, or "system" for the explicitly selected PC zone.
    timezone: String,
    method: usize,
    hanafi: bool,
    hijri_on: bool,
    hijri_adjust: i32,
    /// The notch header's Hijri label, kept for the minute it was made.
    hijri_cache: Option<(i64, String)>,
    /// The notch leads with a countdown to the next prayer, not its time.
    countdown: bool,
    /// The notch lists Sunrise between Fajr and Dhuhr.
    sunrise_row: bool,
    /// Per prayer, in `NAMES` order: minutes added to the calculated time,
    /// and whether it reminds at all.
    bells: [bool; 6],
    offsets: [i32; 6],
    /// Minutes before the time for the early chime; 0 is off.
    before: u32,
    /// The settings page on show.
    page: Page,
    /// The closed notch shows the countdown ring.
    live_on: bool,
    manual_view: bool,
    editing: Option<Editing>,
    search_results: Vec<City>,
    search_cursor: usize,
    search_query: String,
    pending_location: Option<LocationChoice>,
    location_error: Option<String>,
    delivery_state: DeliveryState,
    delivery_error: Option<String>,
    delivery_error_reported: bool,
    last_delivery_save: i64,
    schedule_cache: Option<ScheduleCache>,
    /// Prevents a durable event from being queued twice in this process and
    /// keeps fullscreen deferral separate from scheduler persistence.
    notification_coordinator: NotificationCoordinator,
    setup_version: u32,
    setup: Option<SetupWizard>,
    setup_opened: bool,
    /// Today's times (cached per day + settings).
    cache: Option<(String, [f64; 6])>,
}

impl Prayer {
    pub fn load() -> Prayer {
        let raw = store::read_checked("prayer.txt");
        let text = raw.as_deref().unwrap_or("");
        let mut prayer = Self::from_kv(store::parse_kv(text));
        let fresh = match &raw {
            Ok(text) => onboarding::should_start(text, onboarding::safe_preview_requested(), onboarding::has_pending_transaction()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
            Err(error) => {
                prayer.location_error = Some(format!("Could not inspect prayer settings: {error}"));
                false
            }
        };
        if fresh {
            prayer.setup = Some(SetupWizard::fresh());
            if onboarding::has_pending_transaction() {
                prayer.setup.as_mut().unwrap().error = Some(
                    "An interrupted setup could not be recovered automatically. Review the choices and select Finish to retry.".to_owned(),
                );
            }
        }
        match store::read_checked("prayer-delivery.txt") {
            Ok(text) => match DeliveryState::decode(&text) {
                Ok(state) => prayer.delivery_state = state,
                Err(error) => prayer.delivery_error = Some(format!("Could not read reminder history: {error}")),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => prayer.delivery_error = Some(format!("Could not read reminder history: {error}")),
        }
        prayer
    }

    fn from_kv(kv: BTreeMap<String, String>) -> Prayer {
        let f = |k: &str| kv.get(k).and_then(|v| v.parse::<f64>().ok());
        // Until a place is chosen, Mecca (GeoNames 104515).
        let default = cities::by_id(104_515).expect("GeoNames data must contain Mecca");
        let legacy_name = kv.get("city").map(String::as_str);
        let legacy_coordinates = (default.latitude, default.longitude);
        let mut lat = f("lat").unwrap_or(legacy_coordinates.0);
        let mut lon = f("lon").unwrap_or(legacy_coordinates.1);
        if !valid_coordinates(lat, lon) {
            (lat, lon) = legacy_coordinates;
        }
        let explicit_mode = kv.get("location_mode").map(String::as_str);
        let location_mode = match explicit_mode {
            Some("manual") => LocationMode::Manual,
            Some("city") => LocationMode::City,
            _ if legacy_name == Some("custom") => LocationMode::Manual,
            _ => LocationMode::City,
        };
        let selected_city = if location_mode == LocationMode::City {
            kv.get("city_id")
                .and_then(|value| value.parse::<u32>().ok())
                .and_then(cities::by_id)
                .or_else(|| legacy_name.and_then(|name| cities::legacy_city(name, lat, lon)))
                .or(Some(default))
        } else {
            None
        };
        if let Some(city) = selected_city {
            lat = city.latitude;
            lon = city.longitude;
        }
        let timezone = selected_city.map(|city| city.timezone.to_string()).unwrap_or_else(|| {
            kv.get("timezone")
                .filter(|value| value.as_str() == "system" || timezone::valid_name(value))
                .cloned()
                .unwrap_or_else(|| "system".to_string())
        });
        let mut p = Prayer {
            location_mode,
            city_id: selected_city.map(|city| city.id),
            city_name: selected_city
                .map(City::label)
                .or_else(|| kv.get("city_name").cloned())
                .unwrap_or_else(|| "Manual location".to_string()),
            lat,
            lon,
            timezone,
            method: kv.get("method").and_then(|m| METHODS.iter().position(|x| x.0 == m)).unwrap_or(0),
            hanafi: kv.get("asr").map_or(true, |v| v != "shafi"),
            hijri_on: kv.get("hijri").is_some_and(|v| v == "1"),
            hijri_adjust: kv
                .get("hijri_adjust")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
                .clamp(-HIJRI_ADJUST_MAX, HIJRI_ADJUST_MAX),
            hijri_cache: None,
            countdown: kv.get("next_shows").is_some_and(|v| v == "countdown"),
            sunrise_row: kv.get("sunrise_row").map_or(true, |v| v != "0"),
            offsets: [0; 6],
            bells: [false; 6],
            before: kv
                .get("before")
                .and_then(|v| v.parse().ok())
                .filter(|b| BEFORE.contains(b))
                .unwrap_or(0),
            live_on: kv.get("live").map_or(false, |v| v == "1"),
            page: Page::Main,
            manual_view: location_mode == LocationMode::Manual,
            editing: None,
            search_results: Vec::new(),
            search_cursor: 0,
            search_query: String::new(),
            pending_location: None,
            location_error: None,
            delivery_state: DeliveryState::default(),
            delivery_error: None,
            delivery_error_reported: false,
            last_delivery_save: 0,
            schedule_cache: None,
            notification_coordinator: NotificationCoordinator::default(),
            setup_version: kv.get(onboarding::SETUP_KEY).and_then(|value| value.parse().ok()).unwrap_or(0),
            setup: None,
            setup_opened: false,
            cache: None,
        };
        // Each prayer's reminder and adjustment: bell_fajr, off_fajr, ...
        for (slot, name) in NAMES.iter().map(|n| n.to_lowercase()).enumerate() {
            p.bells[slot] = kv.get(&format!("bell_{name}")).map_or(p.bells[slot], |v| v == "1");
            p.offsets[slot] = kv.get(&format!("off_{name}")).and_then(|v| v.parse().ok()).unwrap_or(p.offsets[slot]);
        }
        p
    }

    fn to_kv(&self) -> BTreeMap<String, String> {
        let mut kv = BTreeMap::new();
        let city = self.city_id.and_then(cities::by_id);
        kv.insert(
            "location_mode".to_string(),
            if self.location_mode == LocationMode::City {
                "city"
            } else {
                "manual"
            }
            .to_string(),
        );
        kv.insert(
            "city".to_string(),
            city.map_or("custom".to_string(), |value| value.name.to_string()),
        );
        kv.insert("city_id".to_string(), self.city_id.map_or(String::new(), |id| id.to_string()));
        kv.insert("city_name".to_string(), self.city_name.clone());
        kv.insert("lat".to_string(), format!("{:.4}", self.lat));
        kv.insert("lon".to_string(), format!("{:.4}", self.lon));
        kv.insert("timezone".to_string(), self.timezone.clone());
        kv.insert("method".to_string(), METHODS[self.method].0.to_string());
        kv.insert("asr".to_string(), if self.hanafi { "hanafi" } else { "shafi" }.to_string());
        kv.insert("hijri".to_string(), (self.hijri_on as u8).to_string());
        kv.insert("hijri_adjust".to_string(), self.hijri_adjust.to_string());
        kv.insert("next_shows".to_string(), if self.countdown { "countdown" } else { "time" }.to_string());
        kv.insert("sunrise_row".to_string(), (self.sunrise_row as u8).to_string());
        kv.insert("before".to_string(), self.before.to_string());
        kv.insert("live".to_string(), (self.live_on as u8).to_string());
        if self.setup_version > 0 {
            kv.insert(onboarding::SETUP_KEY.to_owned(), self.setup_version.to_string());
        }
        for (slot, name) in NAMES.iter().map(|n| n.to_lowercase()).enumerate() {
            let bell = if self.bells[slot] { "1" } else { "0" };
            kv.insert(format!("bell_{name}"), bell.to_owned());
            kv.insert(format!("off_{name}"), format!("{}", self.offsets[slot]));
        }
        kv
    }

    fn save(&mut self) {
        self.cache = None;
        self.hijri_cache = None;
        self.schedule_cache = None;
        store::write("prayer.txt", &store::write_kv(&self.to_kv()));
    }

    fn start_setup_from_current(&mut self, sound: Sound) {
        let location = self.city_id.map(DraftLocation::City).or_else(|| {
            Some(DraftLocation::Manual {
                latitude: self.lat,
                longitude: self.lon,
                timezone: self.timezone.clone(),
            })
        });
        self.setup = Some(SetupWizard {
            draft: Draft {
                step: 0,
                location,
                method: METHODS[self.method].2,
                hanafi: self.hanafi,
                offsets: self.offsets,
                reminders: self.bells,
                before: self.before,
                sound,
            },
            pending_location: None,
            required: false,
            sound_seeded: true,
            advanced: false,
            search: String::new(),
            results: Vec::new(),
            cursor: 0,
            coordinates: format!("{:.4}, {:.4}", self.lat, self.lon),
            timezone: self.timezone.clone(),
            editing: None,
            error: None,
        });
        self.setup_opened = false;
    }

    fn setup_preview(wizard: &SetupWizard) -> [f64; 6] {
        let Some((_, latitude, longitude, zone)) = wizard.draft.location.as_ref().and_then(DraftLocation::details) else {
            return [f64::NAN; 6];
        };
        let Ok(local) = timezone::local_at(unix_now(), &zone) else {
            return [f64::NAN; 6];
        };
        timezone::calculate_in_zone(
            Calculation {
                date: local.date,
                coordinates: Coordinates { latitude, longitude },
                utc_offset: 0.0,
                method: wizard.draft.method,
                asr_rule: if wizard.draft.hanafi { AsrRule::Hanafi } else { AsrRule::Standard },
                minute_offsets: wizard.draft.offsets,
            },
            &zone,
        )
        .unwrap_or([f64::NAN; 6])
    }

    fn finish_setup(&mut self, ctx: &mut Ctx) {
        let Some(wizard) = self.setup.as_ref() else { return };
        let draft = wizard.draft.clone();
        let mut settings = ctx.settings.clone();
        settings.sound = draft.sound;
        match self.commit_draft(&draft, &settings) {
            Ok(()) => {
                *ctx.settings = settings;
                crate::sound::set(draft.sound);
                ctx.open_my_tab();
                ctx.toast(
                    Toast::new(
                        "waqt-setup",
                        MOON,
                        ACCENT,
                        "Prayer setup complete",
                        "You can change these choices anytime",
                    )
                    .secs(5.0),
                );
            }
            Err(error) => self.setup.as_mut().unwrap().error = Some(error),
        }
    }

    /// Save a finished setup draft together with `settings` (one
    /// recoverable transaction), then use it. On failure nothing changes.
    pub fn commit_draft(&mut self, draft: &Draft, settings: &crate::store::Settings) -> Result<(), String> {
        let Some((name, latitude, longitude, zone)) = draft.location.as_ref().and_then(DraftLocation::details) else {
            return Err("Choose a valid city or manual location first".to_owned());
        };
        let draft = draft.clone();
        let mut candidate = self.clone();
        candidate.location_mode = match &draft.location {
            Some(DraftLocation::City(_)) => LocationMode::City,
            _ => LocationMode::Manual,
        };
        candidate.city_id = match &draft.location {
            Some(DraftLocation::City(id)) => Some(*id),
            _ => None,
        };
        candidate.city_name = name;
        candidate.lat = latitude;
        candidate.lon = longitude;
        candidate.timezone = zone;
        candidate.method = METHODS.iter().position(|method| method.2 == draft.method).unwrap_or(0);
        candidate.hanafi = draft.hanafi;
        candidate.offsets = draft.offsets;
        candidate.bells = draft.reminders;
        candidate.bells[1] = false;
        candidate.before = draft.before;
        candidate.setup_version = onboarding::SETUP_VERSION;
        candidate.setup = None;
        candidate.setup_opened = false;
        candidate.cache = None;
        candidate.schedule_cache = None;

        let prayer_text = store::write_kv(&candidate.to_kv());
        onboarding::commit(&settings.encoded(), &prayer_text)?;
        *self = candidate;
        self.page = Page::Main;
        Ok(())
    }

    /// First run: true when the prayer setup still has to be done. The
    /// onboarding window then takes it over from the notch.
    pub fn needs_setup(&self) -> bool {
        self.setup.as_ref().is_some_and(|wizard| wizard.required)
    }

    /// Hand the first-run setup to the onboarding window: the notch stops
    /// opening itself on its own setup panel.
    pub fn hand_setup_to_window(&mut self) {
        if self.needs_setup() {
            self.setup = None;
        }
    }

    /// The onboarding window closed before it finished: the notch's own
    /// setup takes over again.
    pub fn take_setup_back(&mut self) {
        if self.setup_version == 0 && self.setup.is_none() {
            self.setup = Some(SetupWizard::fresh());
        }
    }

    /// A fresh first-run draft, with every salah reminded on time.
    pub fn onboarding_draft(sound: Sound) -> Draft {
        let mut draft = Draft::fresh(sound);
        for i in PRAYER_INDICES {
            draft.reminders[i] = true;
        }
        draft
    }

    /// Today's six times (hours, NaN when unknown) for a draft location.
    pub fn draft_times(draft: &Draft) -> [f64; 6] {
        let Some((_, latitude, longitude, zone)) = draft.location.as_ref().and_then(DraftLocation::details) else {
            return [f64::NAN; 6];
        };
        let Ok(local) = timezone::local_at(unix_now(), &zone) else {
            return [f64::NAN; 6];
        };
        timezone::calculate_in_zone(
            Calculation {
                date: local.date,
                coordinates: Coordinates { latitude, longitude },
                utc_offset: 0.0,
                method: draft.method,
                asr_rule: if draft.hanafi { AsrRule::Hanafi } else { AsrRule::Standard },
                minute_offsets: draft.offsets,
            },
            &zone,
        )
        .unwrap_or([f64::NAN; 6])
    }

    fn commit_setup_edit(&mut self) -> bool {
        let Some(wizard) = self.setup.as_mut() else { return false };
        let Some(editing) = wizard.editing.take() else { return false };
        match editing {
            SetupEditing::Search => {
                let Some(city) = wizard.results.get(wizard.cursor).copied() else {
                    wizard.error = Some("Choose a city from the search results".to_owned());
                    wizard.editing = Some(SetupEditing::Search);
                    return false;
                };
                wizard.pending_location = Some(DraftLocation::City(city.id));
                wizard.error = None;
            }
            SetupEditing::Coordinates | SetupEditing::Timezone => {
                let numbers: Vec<f64> = wizard
                    .coordinates
                    .split([',', ' '])
                    .filter_map(|part| part.trim().parse().ok())
                    .collect();
                let zone = wizard.timezone.trim();
                if numbers.len() != 2 || !onboarding::valid_coordinates(numbers[0], numbers[1]) || !timezone::valid_name(zone) {
                    wizard.error = Some("Enter valid coordinates and an IANA zone such as Europe/London".to_owned());
                    return false;
                }
                wizard.pending_location = Some(DraftLocation::Manual {
                    latitude: numbers[0],
                    longitude: numbers[1],
                    timezone: zone.to_owned(),
                });
                wizard.error = None;
            }
        }
        true
    }

    fn draw_setup(&mut self, ui: &mut Ui, mut r: Rect) {
        let Some(wizard) = self.setup.as_mut() else { return };
        let step = wizard.draft.step;
        let mut header = r.cut_top(28.0, 10.0);
        ui.text(
            &format!("Step {} of 3", step + 1),
            header.cut_left(90.0, 8.0),
            11.0,
            ACCENT,
            Weight::Semi,
            Align::Left,
        );

        let (mut r, mut nav) = Self::setup_layout(r);
        ui.text(
            ["Choose your location", "Prayer calculation", "Prayer reminders"][step as usize],
            header,
            18.0,
            col::TEXT,
            Weight::Semi,
            Align::Left,
        );

        match step {
            0 => {
                if wizard.advanced {
                    let mut row = r.cut_top(26.0, 8.0);
                    ui.text("Advanced manual location", row, 12.5, col::TEXT, Weight::Semi, Align::Left);
                    ui.chip(row.cut_right(112.0, 0.0), "Find a city", S_ADVANCED, false, ACCENT);
                    ui.text_field(
                        r.cut_top(28.0, 8.0),
                        &wizard.coordinates,
                        "latitude, longitude",
                        matches!(wizard.editing, Some(SetupEditing::Coordinates)),
                        S_COORDINATES,
                        ACCENT,
                    );
                    ui.text_field(
                        r.cut_top(28.0, 8.0),
                        &wizard.timezone,
                        "IANA timezone, e.g. Europe/London",
                        matches!(wizard.editing, Some(SetupEditing::Timezone)),
                        S_TIMEZONE,
                        ACCENT,
                    );
                    let note = r.cut_top(18.0, 0.0);
                    ui.text("Manual coordinates require an explicit IANA timezone.", note, 10.5, col::DIM, Weight::Regular, Align::Left);
                } else {
                    let mut row = r.cut_top(28.0, 8.0);
                    ui.chip(row.cut_right(116.0, 8.0), "Advanced", S_ADVANCED, false, ACCENT);
                    ui.text_field(
                        row,
                        &wizard.search,
                        "Search cities offline...",
                        matches!(wizard.editing, Some(SetupEditing::Search)),
                        S_SEARCH,
                        ACCENT,
                    );
                    for (index, city) in wizard.results.iter().enumerate() {
                        let row = r.cut_top(28.0, 4.0);
                        let selected = matches!(wizard.pending_location, Some(DraftLocation::City(id)) if id == city.id)
                            || matches!(wizard.draft.location, Some(DraftLocation::City(id)) if id == city.id);
                        if index == wizard.cursor || selected {
                            ui.fill_rr(row, 6.0, if selected { ACCENT.with_a(0.18) } else { col::BTN_HOVER });
                        }
                        let mut content = row.inset_xy(8.0, 0.0);
                        ui.text(
                            city.name,
                            content.cut_left(150.0, 8.0),
                            11.5,
                            if selected { ACCENT } else { col::TEXT },
                            Weight::Semi,
                            Align::Left,
                        );
                        let area = if city.region.is_empty() {
                            city.country.to_owned()
                        } else {
                            format!("{}, {}", city.region, city.country)
                        };
                        ui.text(&area, content, 10.5, col::DIM, Weight::Regular, Align::Left);
                        ui.hit(row, S_RESULT + index as u32);
                    }
                }
                let displayed = wizard.pending_location.as_ref().or(wizard.draft.location.as_ref());
                if let Some((name, lat, lon, zone)) = displayed.and_then(DraftLocation::details) {
                    ui.text(&name, r.cut_top(18.0, 2.0), 11.5, ACCENT, Weight::Semi, Align::Left);
                    ui.text(
                        &format!("{lat:.4}, {lon:.4}  ·  {zone}"),
                        r.cut_top(18.0, 0.0),
                        10.5,
                        col::FAINT,
                        Weight::Regular,
                        Align::Left,
                    );
                }
                ui.text(
                    "City data © GeoNames · CC BY 4.0",
                    r.cut_top(16.0, 0.0),
                    9.5,
                    col::FAINT,
                    Weight::Regular,
                    Align::Right,
                );
            }
            1 => {
                let mut row = r.cut_top(28.0, 10.0);
                ui.text("Asr", row.cut_left(70.0, 6.0), 11.5, col::DIM, Weight::Regular, Align::Left);
                for (index, (cell, label)) in row
                    .columns(2, 8.0)
                    .into_iter()
                    .zip(["Earlier (Shafi'i)", "Later (Hanafi)"])
                    .enumerate()
                {
                    ui.chip(cell, label, S_ASR + index as u32, wizard.draft.hanafi == (index == 1), ACCENT);
                }
                ui.text(
                    "Times follow the Moonsighting Committee. Choose when Asr starts for your school of thought.",
                    r.cut_top(30.0, 8.0),
                    10.5,
                    col::DIM,
                    Weight::Regular,
                    Align::Left,
                );
                let times = Self::setup_preview(wizard);
                for (index, cell) in r.cut_top(50.0, 8.0).columns(6, 5.0).into_iter().enumerate() {
                    ui.text(
                        NAMES[index],
                        cell,
                        9.5,
                        if index == 1 { col::FAINT } else { col::DIM },
                        Weight::Regular,
                        Align::Center,
                    );
                    ui.text(
                        &hhmm(times[index]),
                        Rect::new(cell.x, cell.y + 18.0, cell.w, cell.h - 18.0),
                        12.0,
                        col::TEXT,
                        Weight::Semi,
                        Align::Center,
                    );
                }
                ui.text(
                    "Times are a preview for the selected city. Your local mosque may use adjustments; existing minute adjustments are preserved.",
                    r.cut_top(30.0, 0.0),
                    10.5,
                    col::FAINT,
                    Weight::Regular,
                    Align::Left,
                );
            }
            _ => {
                ui.text(
                    "Choose reminders for the five obligatory salah.",
                    r.cut_top(18.0, 7.0),
                    11.0,
                    col::DIM,
                    Weight::Regular,
                    Align::Left,
                );
                let prayers = [(0, "Fajr"), (2, "Dhuhr"), (3, "Asr"), (4, "Maghrib"), (5, "Isha")];
                for (cell, (index, name)) in r.cut_top(30.0, 10.0).columns(5, 6.0).into_iter().zip(prayers) {
                    ui.chip(cell, name, S_BELL + index as u32, wizard.draft.reminders[index], ACCENT);
                }
                ui.text(
                    "Sunrise is informational and is not one of the five salah.",
                    r.cut_top(18.0, 8.0),
                    10.5,
                    col::FAINT,
                    Weight::Regular,
                    Align::Left,
                );
                let mut row = r.cut_top(28.0, 8.0);
                ui.text("Reminder", row.cut_left(70.0, 6.0), 11.0, col::DIM, Weight::Regular, Align::Left);
                for (index, cell) in row.columns(BEFORE.len(), 6.0).into_iter().enumerate() {
                    let label = if BEFORE[index] == 0 {
                        "On time".to_owned()
                    } else {
                        format!("{} min early", BEFORE[index])
                    };
                    ui.chip(cell, &label, S_BEFORE + index as u32, wizard.draft.before == BEFORE[index], ACCENT);
                }
                let mut row = r.cut_top(28.0, 8.0);
                ui.text("Sound", row.cut_left(70.0, 6.0), 11.0, col::DIM, Weight::Regular, Align::Left);
                for (index, cell) in row.columns(Sound::ALL.len(), 5.0).into_iter().enumerate() {
                    ui.chip(
                        cell,
                        Sound::ALL[index].label(),
                        S_SOUND + index as u32,
                        wizard.draft.sound == Sound::ALL[index],
                        ACCENT,
                    );
                }
                ui.text(
                    "Advanced reminder modes and Adhan playback are planned for later.",
                    r.cut_top(20.0, 0.0),
                    10.5,
                    col::FAINT,
                    Weight::Regular,
                    Align::Left,
                );
            }
        }

        if let Some(error) = &wizard.error {
            ui.text(error, r.cut_top(20.0, 4.0), 10.5, col::RED, Weight::Regular, Align::Left);
        }
        let next_label = if step == 2 { "Finish" } else { "Continue" };
        let primary = nav.cut_right(
            if step == 0 && wizard.pending_location.is_some() {
                132.0
            } else {
                96.0
            },
            8.0,
        );
        if step == 0 && wizard.pending_location.is_some() {
            ui.button_accent(primary, "Confirm location", S_CONFIRM_LOCATION, ACCENT);
        } else if step != 0 || wizard.draft.location_valid() {
            ui.button_accent(primary, next_label, S_NEXT, ACCENT);
        } else {
            ui.fill_rr(primary, primary.h / 2.0, col::BTN);
            ui.text(next_label, primary, 12.0, col::FAINT, Weight::Semi, Align::Center);
        }
        if step > 0 {
            ui.button(nav.cut_left(80.0, 0.0), "Back", S_BACK);
        } else if !wizard.required {
            ui.button(nav.cut_left(80.0, 0.0), "Close", S_BACK);
        }
    }

    fn setup_layout(mut r: Rect) -> (Rect, Rect) {
        let nav = r.cut_bottom(28.0, 8.0);
        (r, nav)
    }

    fn stage_setup_result(&mut self, index: usize) -> bool {
        let Some(wizard) = self.setup.as_mut() else { return false };
        let Some(city) = wizard.results.get(index).copied() else {
            return false;
        };
        wizard.pending_location = Some(DraftLocation::City(city.id));
        wizard.cursor = index;
        wizard.error = None;
        true
    }

    fn confirm_setup_location(&mut self) -> bool {
        let Some(wizard) = self.setup.as_mut() else { return false };
        let Some(location) = wizard.pending_location.take() else {
            return false;
        };
        wizard.draft.location = Some(location);
        wizard.error = None;
        true
    }

    fn setup_action(&mut self, id: u32, ctx: &mut Ctx) -> bool {
        if self.setup.is_none() && id != S_REOPEN {
            return false;
        }
        if id == S_REOPEN {
            self.start_setup_from_current(ctx.settings.sound);
            ctx.open_my_tab();
            return true;
        }
        match id {
            S_BACK => {
                let wizard = self.setup.as_mut().unwrap();
                if wizard.draft.step > 0 {
                    wizard.draft.back();
                    wizard.error = None;
                } else if !wizard.required {
                    self.setup = None;
                } else {
                    wizard.error = Some("Complete setup to start using prayer reminders".to_owned());
                }
            }
            S_NEXT => {
                if self.setup.as_ref().unwrap().editing.is_some() && !self.commit_setup_edit() {
                    return true;
                }
                if self.setup.as_ref().unwrap().pending_location.is_some() {
                    return true;
                }
                let step = self.setup.as_ref().unwrap().draft.step;
                if step == 2 {
                    self.finish_setup(ctx);
                } else if !self.setup.as_mut().unwrap().draft.next() {
                    self.setup.as_mut().unwrap().error = Some("Choose a valid location before continuing".to_owned());
                } else {
                    self.setup.as_mut().unwrap().error = None;
                    ctx.want_keyboard(false);
                }
            }
            S_SEARCH => {
                self.setup.as_mut().unwrap().editing = Some(SetupEditing::Search);
                ctx.want_keyboard(true);
            }
            i if (S_RESULT..S_RESULT + 3).contains(&i) => {
                if self.stage_setup_result((i - S_RESULT) as usize) {
                    let wizard = self.setup.as_mut().unwrap();
                    wizard.editing = None;
                    ctx.want_keyboard(false);
                }
            }
            S_CONFIRM_LOCATION => {
                self.confirm_setup_location();
            }
            S_ADVANCED => {
                let wizard = self.setup.as_mut().unwrap();
                wizard.advanced = !wizard.advanced;
                wizard.pending_location = None;
                wizard.editing = None;
                wizard.error = None;
                ctx.want_keyboard(false);
            }
            S_COORDINATES => {
                self.setup.as_mut().unwrap().editing = Some(SetupEditing::Coordinates);
                ctx.want_keyboard(true);
            }
            S_TIMEZONE => {
                self.setup.as_mut().unwrap().editing = Some(SetupEditing::Timezone);
                ctx.want_keyboard(true);
            }
            i if (S_ASR..S_ASR + 2).contains(&i) => {
                self.setup.as_mut().unwrap().draft.hanafi = i == S_ASR + 1;
            }
            i if (S_BELL..S_BELL + 6).contains(&i) => {
                let index = (i - S_BELL) as usize;
                if index != 1 {
                    let wizard = self.setup.as_mut().unwrap();
                    wizard.draft.reminders[index] = !wizard.draft.reminders[index];
                }
            }
            i if (S_BEFORE..S_BEFORE + BEFORE.len() as u32).contains(&i) => {
                self.setup.as_mut().unwrap().draft.before = BEFORE[(i - S_BEFORE) as usize];
            }
            i if (S_SOUND..S_SOUND + Sound::ALL.len() as u32).contains(&i) => {
                self.setup.as_mut().unwrap().draft.sound = Sound::ALL[(i - S_SOUND) as usize];
            }
            _ => return false,
        }
        true
    }

    fn schedule_config(&self, timezone: String) -> ScheduleConfig {
        ScheduleConfig {
            coordinates: Coordinates {
                latitude: self.lat,
                longitude: self.lon,
            },
            timezone,
            method: METHODS[self.method].2,
            asr_rule: if self.hanafi { AsrRule::Hanafi } else { AsrRule::Standard },
            minute_offsets: self.offsets,
            enabled: self.bells,
            pre_reminder_minutes: self.before,
        }
    }

    fn report_reminder_error(&mut self, ctx: &mut Ctx, error: String) {
        let changed = self.delivery_error.as_deref() != Some(error.as_str());
        self.delivery_error = Some(error.clone());
        if changed || !self.delivery_error_reported {
            ctx.toast(
                Toast::new("prayer-error", MOON, ACCENT, "Prayer reminders need attention", error)
                    .action("OK", A_T_OK)
                    .secs(20.0),
            );
            self.delivery_error_reported = true;
        }
    }

    fn reminder_tick(&mut self, ctx: &mut Ctx) {
        if !self.delivery_error_reported {
            if let Some(error) = self.delivery_error.clone() {
                self.report_reminder_error(ctx, error);
            }
        }
        let now = unix_now().round() as i64;
        let zone = match timezone::effective_name(&self.timezone) {
            Ok(zone) => zone,
            Err(error) => {
                self.report_reminder_error(ctx, format!("Could not resolve reminder time zone: {error}"));
                return;
            }
        };
        let local_date = match timezone::local_at(now as f64, &zone) {
            Ok(local) => local.date,
            Err(error) => {
                self.report_reminder_error(ctx, format!("Could not read reminder time: {error}"));
                return;
            }
        };
        let config = self.schedule_config(zone.clone());
        let config_id = config.identity();
        let rebuild = self
            .schedule_cache
            .as_ref()
            .map_or(true, |cache| cache.config_id != config_id || cache.local_date != local_date);
        if rebuild {
            match schedule::build_window(&config, now, DeliveryPolicy::default().recovery_window_seconds) {
                Ok(events) => {
                    self.schedule_cache = Some(ScheduleCache {
                        config_id,
                        local_date,
                        events,
                    });
                }
                Err(error) => {
                    self.report_reminder_error(ctx, format!("Could not build reminder schedule: {error}"));
                    return;
                }
            }
        }
        let evaluation = schedule::evaluate(
            &self.delivery_state,
            &self.schedule_cache.as_ref().unwrap().events,
            now,
            DeliveryPolicy::default(),
        );
        let must_save = self.delivery_state.last_check.is_none() || evaluation.crossed_events || now - self.last_delivery_save >= 60;
        let deliveries = if must_save {
            let fallback = evaluation.deliveries.clone();
            match evaluation.commit_with(|text| store::write_checked("prayer-delivery.txt", text).map_err(|error| error.to_string())) {
                Ok(deliveries) => {
                    self.delivery_state = evaluation.next_state;
                    self.last_delivery_save = now;
                    self.delivery_error = None;
                    self.delivery_error_reported = false;
                    deliveries
                }
                Err(error) => {
                    self.report_reminder_error(ctx, format!("Could not save reminder history: {error}"));
                    // Storage is unavailable, so exactly-once delivery is
                    // impossible. Prefer showing the reminder; the in-memory
                    // token prevents repeated presentation in this run.
                    fallback
                }
            }
        } else {
            self.delivery_state = evaluation.next_state;
            evaluation.deliveries
        };

        for delivery in deliveries {
            let preferences = NotificationPreferences::load();
            let deadline = delivery.event.at + DeliveryPolicy::default().recovery_window_seconds;
            let scheduled = timezone::local_at(scheduled_prayer_at(&delivery.event) as f64, &zone)
                .map(|local| crate::time::clock_full(local.hour, local.minute))
                .unwrap_or_else(|_| "--:--".to_owned());
            let phase = match (delivery.mode, delivery.event.kind) {
                (DeliveryMode::QuietCatchUp, _) => AlertPhase::Late {
                    minutes: (delivery.lateness_seconds / 60).max(1) as u32,
                },
                (DeliveryMode::OnTime, EventKind::PreReminder { minutes }) => AlertPhase::Upcoming { minutes },
                (DeliveryMode::OnTime, EventKind::OnTime) => AlertPhase::OnTime,
            };
            let mut presentation = Presentation::live(
                delivery.event.id.clone(),
                delivery.event.prayer,
                phase,
                scheduled.clone(),
                deadline,
                &preferences,
            );
            presentation.ends_at = self.prayer_ends_at(delivery.event.local_date, delivery.event.prayer, &zone);
            match self.notification_coordinator.decide(&presentation, now, ctx.hidden) {
                PresentationDecision::Present => {}
                PresentationDecision::Expired | PresentationDecision::Duplicate => continue,
            }
            let (title, sub) = reminder_copy(
                delivery.mode,
                delivery.event.kind,
                delivery.event.prayer.name(),
                &scheduled,
                &self.place(),
                delivery.lateness_seconds,
            );
            let token = delivery.event.id.clone();
            let toast = Toast::new(format!("prayer:{token}"), MOON, ACCENT, title, sub)
                .durable(token, deadline)
                .presentation(presentation.clone());
            ctx.toast(if delivery.mode == DeliveryMode::OnTime && presentation.play_sound {
                toast.chime()
            } else {
                toast
            });
        }
    }

    /// When a prayer's time runs out: Fajr at sunrise, Dhuhr at Asr, Asr
    /// at Maghrib, Maghrib at Isha. Isha lasts the night, so it has no
    /// warning (one at dawn would only wake people).
    fn prayer_ends_at(&self, date: Date, prayer: schedule::Prayer, zone: &str) -> Option<i64> {
        let next = match prayer {
            schedule::Prayer::Fajr => 1,
            schedule::Prayer::Dhuhr => 3,
            schedule::Prayer::Asr => 4,
            schedule::Prayer::Maghrib => 5,
            schedule::Prayer::Isha => return None,
        };
        timezone::calculate_timestamps(self.calculation(date, 0.0), zone).ok()?[next]
    }

    fn calculation(&self, date: Date, utc_offset: f64) -> Calculation {
        Calculation {
            date,
            coordinates: Coordinates {
                latitude: self.lat,
                longitude: self.lon,
            },
            utc_offset,
            method: METHODS[self.method].2,
            asr_rule: if self.hanafi { AsrRule::Hanafi } else { AsrRule::Standard },
            minute_offsets: self.offsets,
        }
    }

    /// Resolve the next actual salah as an absolute instant. Sunrise is not a
    /// prayer and tomorrow is calculated independently so midnight and DST
    /// boundaries cannot inherit today's wall-clock offset.
    fn next_prayer_at(&self, now: i64) -> Option<NextPrayer> {
        let zone = timezone::effective_name(&self.timezone).ok()?;
        let today_date = timezone::local_at(now as f64, &zone).ok()?.date;
        let today = timezone::calculate_timestamps(self.calculation(today_date, 0.0), &zone).ok()?;
        let tomorrow = timezone::calculate_timestamps(self.calculation(today_date.tomorrow(), 0.0), &zone).ok()?;
        select_next_prayer(now, today, tomorrow)
    }

    /// Today's prayer instants (unix seconds) on `now`'s local date.
    pub fn timestamps_on(&self, now: i64) -> Option<[Option<i64>; 6]> {
        let zone = timezone::effective_name(&self.timezone).ok()?;
        let date = timezone::local_at(now as f64, &zone).ok()?.date;
        timezone::calculate_timestamps(self.calculation(date, 0.0), &zone).ok()
    }

    fn current_prayer_at(&self, now: i64) -> Option<NextPrayer> {
        let zone = timezone::effective_name(&self.timezone).ok()?;
        let date = timezone::local_at(now as f64, &zone).ok()?.date;
        let today = timezone::calculate_timestamps(self.calculation(date, 0.0), &zone).ok()?;
        PRAYER_INDICES
            .iter()
            .filter_map(|&index| today[index].map(|at| NextPrayer { index, at }))
            .filter(|prayer| prayer.at <= now)
            .max_by_key(|prayer| prayer.at)
    }

    fn prayer_interval_at(&self, now: i64) -> Option<PrayerInterval> {
        let zone = timezone::effective_name(&self.timezone).ok()?;
        let today_date = timezone::local_at(now as f64, &zone).ok()?.date;
        // Subtracting one absolute day remains on the preceding local date
        // across ordinary DST transitions; each date is then calculated with
        // its own zone offset.
        let yesterday_date = timezone::local_at((now - 24 * 60 * 60) as f64, &zone).ok()?.date;
        let dates = [yesterday_date, today_date, today_date.tomorrow()];
        let mut days = [[None; 6]; 3];
        for (slot, date) in days.iter_mut().zip(dates) {
            *slot = timezone::calculate_timestamps(self.calculation(date, 0.0), &zone).ok()?;
        }
        select_prayer_interval(now, &days)
    }

    fn resting_prayer_at(&self, now: i64) -> Option<(usize, String)> {
        let next = self.next_prayer_at(now)?;
        let zone = timezone::effective_name(&self.timezone).ok()?;
        let local = timezone::local_at(next.at as f64, &zone).ok()?;
        Some((next.index, resting_clock(local)))
    }

    fn place(&self) -> String {
        if self.location_mode == LocationMode::City {
            self.city_name.clone()
        } else {
            // Typed coordinates stay private: Settings shows them only on
            // request, so nothing else names them.
            "Custom location".to_owned()
        }
    }

    fn local_now(&self) -> LocalNow {
        if self.timezone != "system" {
            if let Ok(now) = timezone::local_at(unix_now(), &self.timezone) {
                return now;
            }
        }
        let now = Now::get();
        LocalNow {
            date: Date {
                year: now.year as i32,
                month: now.month as i32,
                day: now.day as i32,
            },
            hour: now.hour as u32,
            minute: now.min as u32,
            second: now.sec as u32,
        }
    }

    /// Today's Asr by each rule, local hours with the Asr nudge applied.
    fn asr_times_at(&self, now: i64) -> [f64; 2] {
        let Ok(zone) = timezone::effective_name(&self.timezone) else {
            return [f64::NAN; 2];
        };
        let Ok(local) = timezone::local_at(now as f64, &zone) else {
            return [f64::NAN; 2];
        };
        [AsrRule::Standard, AsrRule::Hanafi].map(|asr_rule| {
            timezone::calculate_in_zone(
                Calculation {
                    asr_rule,
                    ..self.calculation(local.date, 0.0)
                },
                &zone,
            )
            .map_or(f64::NAN, |t| t[3])
        })
    }

    /// The Islamic date at `now`. Like the Islamic day itself it begins at
    /// Maghrib, so after sunset this is tomorrow's date.
    pub fn hijri_at(&self, now: i64) -> Option<String> {
        let zone = timezone::effective_name(&self.timezone).ok()?;
        let mut date = timezone::local_at(now as f64, &zone).ok()?.date;
        let maghrib = self.timestamps_on(now).and_then(|t| t[4]);
        if maghrib.is_some_and(|at| now >= at) {
            date = date.tomorrow();
        }
        Some(crate::prayer::hijri::from_gregorian(date, self.hijri_adjust).label())
    }

    /// The date for the expanded notch's header when the Islamic date is on,
    /// worked out at most once a minute.
    pub fn header_date(&mut self, now: i64) -> Option<String> {
        if !self.hijri_on {
            return None;
        }
        let minute = now.div_euclid(60);
        if let Some((m, label)) = &self.hijri_cache {
            if *m == minute {
                return Some(label.clone());
            }
        }
        let label = self.hijri_at(now)?;
        self.hijri_cache = Some((minute, label.clone()));
        Some(label)
    }

    /// Snapshot for the settings window.
    pub fn view(&mut self) -> PrayerView {
        self.view_at(unix_now().round() as i64)
    }

    /// A prayer's local clock and its day relative to `now`'s local date.
    fn sky_end(&self, p: NextPrayer, now: i64) -> Option<SkyEnd> {
        let zone = timezone::effective_name(&self.timezone).ok()?;
        let local = timezone::local_at(p.at as f64, &zone).ok()?;
        let today = timezone::local_at(now as f64, &zone).ok()?.date;
        let day = if local.date == today {
            0
        } else if p.at > now {
            1
        } else {
            -1
        };
        let m = (local.hour * 60 + local.minute + u32::from(local.second >= 30)) % (24 * 60);
        Some(SkyEnd {
            index: p.index,
            clock: crate::time::clock_full(m / 60, m % 60),
            day,
        })
    }

    /// Snapshot as it would be at `now` (unix seconds); used by renders.
    pub fn view_at(&mut self, now: i64) -> PrayerView {
        let interval = self.prayer_interval_at(now);
        let sky = interval.and_then(|i| {
            Some(SkySpan {
                from: self.sky_end(i.previous, now)?,
                to: self.sky_end(i.next, now)?,
                progress: i.progress,
                sun: sun_after(i.previous.index),
            })
        });
        PrayerView {
            next_day: self.next_prayer_at(now).and_then(|n| self.sky_end(n, now)).map_or(0, |e| e.day),
            sky,
            times: self.today(),
            bells: self.bells,
            offsets: self.offsets,
            method: self.method,
            hanafi: self.hanafi,
            asr_times: self.asr_times_at(now),
            hijri_on: self.hijri_on,
            hijri_adjust: self.hijri_adjust,
            hijri_today: self.hijri_at(now).unwrap_or_default(),
            countdown: self.countdown,
            sunrise_row: self.sunrise_row,
            before: self.before,
            live_on: self.live_on,
            place: self.place(),
            coordinates: format!("{:.4}, {:.4}", self.lat, self.lon),
            timezone: if self.timezone == "system" {
                "PC time zone".to_owned()
            } else {
                self.timezone.clone()
            },
            next: self.next_prayer_at(now).and_then(|next| {
                let zone = timezone::effective_name(&self.timezone).ok()?;
                let local = timezone::local_at(next.at as f64, &zone).ok()?;
                let m = (local.hour * 60 + local.minute + u32::from(local.second >= 30)) % (24 * 60);
                Some((next.index, crate::time::clock_full(m / 60, m % 60)))
            }),
            next_in: self.next_prayer_at(now).map(|n| (n.at - now).max(0)),
            progress: self.prayer_interval_at(now).map(|i| i.progress),
        }
    }

    /// Today's times in hours with the user's offsets applied.
    pub fn today(&mut self) -> [f64; 6] {
        let now = self.local_now();
        let day = format!("{}|{}", now.day_key(), self.timezone);
        if let Some((d, t)) = &self.cache {
            if *d == day {
                return *t;
            }
        }
        let calculation = self.calculation(now.date, pc_utc_offset());
        let t = if self.timezone == "system" {
            calculate(calculation)
        } else {
            timezone::calculate_in_zone(calculation, &self.timezone).unwrap_or([f64::NAN; 6])
        };
        self.cache = Some((day, t));
        t
    }

    fn refresh_search(&mut self) {
        let query = match &self.editing {
            Some(Editing::Search(query)) => query.clone(),
            _ => self.search_query.clone(),
        };
        self.search_query = query.clone();
        self.search_results = cities::search(&query, 3);
        self.search_cursor = self.search_cursor.min(self.search_results.len().saturating_sub(1));
    }

    fn apply_city(&mut self, city: City) {
        self.location_mode = LocationMode::City;
        self.city_id = Some(city.id);
        self.city_name = city.label();
        self.lat = city.latitude;
        self.lon = city.longitude;
        self.timezone = city.timezone.to_string();
        self.manual_view = false;
        self.location_error = None;
        self.cache = None;
    }

    fn apply_location_choice(&mut self, choice: &LocationChoice) {
        self.location_mode = if choice.city_id.is_some() {
            LocationMode::City
        } else {
            LocationMode::Manual
        };
        self.city_id = choice.city_id;
        self.city_name = choice.name.clone();
        self.lat = choice.latitude;
        self.lon = choice.longitude;
        self.timezone = choice.timezone.clone();
        self.manual_view = choice.city_id.is_none();
        self.location_error = None;
        self.cache = None;
        self.schedule_cache = None;
    }

    fn apply_manual_coordinates(&mut self, latitude: f64, longitude: f64) -> bool {
        if !valid_coordinates(latitude, longitude) {
            return false;
        }
        self.lat = latitude;
        self.lon = longitude;
        self.location_mode = LocationMode::Manual;
        self.city_id = None;
        self.city_name = "Manual location".to_string();
        self.cache = None;
        true
    }

    fn apply_manual_timezone(&mut self, name: &str) -> bool {
        if name != "system" && !timezone::valid_name(name) {
            return false;
        }
        self.timezone = name.to_string();
        self.location_mode = LocationMode::Manual;
        self.city_id = None;
        self.city_name = "Manual location".to_string();
        self.cache = None;
        true
    }

    fn select_search_result(&mut self, index: usize) -> bool {
        let Some(city) = self.search_results.get(index).copied() else {
            return false;
        };
        self.pending_location = Some(LocationChoice::city(city));
        self.search_cursor = index;
        self.location_error = None;
        true
    }

    fn pending_manual_base(&self) -> (f64, f64, String) {
        self.pending_location
            .as_ref()
            .filter(|choice| choice.city_id.is_none())
            .map(|choice| (choice.latitude, choice.longitude, choice.timezone.clone()))
            .unwrap_or((self.lat, self.lon, self.timezone.clone()))
    }

    fn confirmed_location_candidate(&self) -> Option<Self> {
        let choice = self.pending_location.as_ref()?;
        let mut candidate = self.clone();
        candidate.apply_location_choice(choice);
        candidate.pending_location = None;
        candidate.editing = None;
        candidate.search_results.clear();
        candidate.search_query.clear();
        Some(candidate)
    }

    fn cancel_pending_location(&mut self) {
        self.pending_location = None;
        self.location_error = None;
    }

    fn confirm_pending_location(&mut self, ctx: &mut Ctx) {
        let Some(candidate) = self.confirmed_location_candidate() else {
            return;
        };
        let text = store::write_kv(&candidate.to_kv());
        match store::write_checked("prayer.txt", &text) {
            Ok(()) => {
                let place = candidate.place();
                *self = candidate;
                ctx.want_keyboard(false);
                ctx.toast(Toast::new("prayer-location", MOON, ACCENT, "Prayer location updated", place).secs(4.0));
            }
            Err(error) => {
                self.location_error = Some(format!("Could not save location: {error}"));
            }
        }
    }

    fn commit_edit(&mut self) -> bool {
        let Some(editing) = self.editing.take() else { return false };
        match editing {
            Editing::Search(text) => {
                if self.select_search_result(self.search_cursor) {
                    return true;
                }
                self.editing = Some(Editing::Search(text));
                return false;
            }
            Editing::Coordinates(text) => {
                let numbers: Vec<f64> = text.split([',', ' ']).filter_map(|part| part.trim().parse().ok()).collect();
                if numbers.len() != 2 || !valid_coordinates(numbers[0], numbers[1]) {
                    self.location_error = Some("Enter latitude -90..90 and longitude -180..180".to_string());
                    self.editing = Some(Editing::Coordinates(text));
                    return false;
                }
                let (_, _, zone) = self.pending_manual_base();
                self.pending_location = LocationChoice::manual(numbers[0], numbers[1], zone);
            }
            Editing::Timezone(text) => {
                let text = text.trim();
                if !timezone::valid_name(text) {
                    self.location_error = Some("Enter a valid IANA zone, for example Europe/London".to_string());
                    self.editing = Some(Editing::Timezone(text.to_string()));
                    return false;
                }
                let (latitude, longitude, _) = self.pending_manual_base();
                self.pending_location = LocationChoice::manual(latitude, longitude, text.to_owned());
            }
        }
        self.location_error = None;
        true
    }

    fn draw_main(&mut self, ui: &mut Ui, mut r: Rect) {
        let t = self.today();
        let now = unix_now().round() as i64;
        let current = self.current_prayer_at(now);
        let next_prayer = self.next_prayer_at(now);
        let zone = timezone::effective_name(&self.timezone).ok();
        let local = |at: i64| zone.as_ref().and_then(|z| timezone::local_at(at as f64, z).ok());

        // The hero: the next prayer, as on the settings window's Overview.
        let hero = r.cut_left(212.0, 14.0);
        ui.hero(hero);
        let mut inner = hero.inset_xy(16.0, 13.0);
        let end = ui.eyebrow("Next prayer", inner.x, inner.y, 11.5, col::EYEBROW.lerp(col::TEXT, 0.25));
        let tomorrow = next_prayer
            .and_then(|n| Some(local(n.at)?.date != local(now)?.date))
            .unwrap_or(false);
        if tomorrow {
            ui.circle(end + 7.0, inner.y + 9.0, 1.5, col::EYEBROW);
            ui.eyebrow("Tomorrow", end + 13.0, inner.y, 11.5, ACCENT);
        }
        inner.cut_top(18.0, 0.0);
        match next_prayer {
            Some(next) => {
                ui.heading(NAMES[next.index], inner.cut_top(24.0, 0.0), 19.0, col::TEXT, Align::Left);
                let clock = local(next.at)
                    .map(|l| hhmm(l.hour as f64 + l.minute as f64 / 60.0))
                    .unwrap_or_else(|| "—".to_owned());
                let left = format_countdown(next.at - now);
                // Settings > Modules > Prayer Times picks which one leads.
                let (big, small) = if self.countdown {
                    (left, format!("at {clock}"))
                } else {
                    (clock, format!("{left} remaining"))
                };
                let row = inner.cut_top(46.0, 2.0);
                ui.clock_big(&big, row.x, row.y, 36.0, ACCENT);
                ui.text(
                    &small,
                    inner.cut_top(16.0, 8.0),
                    12.0,
                    hex(0xCDD9C3),
                    Weight::Regular,
                    Align::Left,
                );
            }
            None => {
                ui.heading("Unavailable", inner.cut_top(24.0, 4.0), 19.0, col::TEXT, Align::Left);
                ui.text_wrap(
                    "Check the location in Settings.",
                    inner.cut_top(34.0, 6.0),
                    11.5,
                    col::DIM,
                    Weight::Regular,
                    Align::Left,
                );
            }
        }
        let progress = match (current, next_prayer) {
            (Some(previous), Some(next)) if next.at > previous.at => {
                ((now - previous.at) as f64 / (next.at - previous.at) as f64).clamp(0.0, 1.0) as f32
            }
            _ => 0.0,
        };
        ui.progress(inner.cut_top(4.0, 0.0), progress, ACCENT, None);

        // Today's prayers: diamond bullets, the next one picked out in lime.
        // While the adhan plays the last line offers to stop it; otherwise it
        // names the place and method.
        let mut foot = r.cut_bottom(18.0, 4.0);
        if crate::sound::adhan_active() {
            ui.button_accent(foot.cut_right(86.0, 6.0).inset_xy(0.0, -2.0), "Stop adhan", A_STOP_ADHAN, ACCENT);
        }
        ui.text(
            &format!("{} · Asr {}", self.place(), if self.hanafi { "later" } else { "earlier" }),
            foot.inset_xy(10.0, 0.0),
            10.5,
            col::FAINT,
            Weight::Regular,
            Align::Left,
        );
        // Sunrise is not a salah; its row can be left out.
        let shown: Vec<usize> = (0..6).filter(|&i| i != 1 || self.sunrise_row).collect();
        for (&i, cell) in shown.iter().zip(r.rows(shown.len(), 2.0)) {
            let is_cur = current.is_some_and(|prayer| prayer.index == i);
            let is_next = next_prayer.is_some_and(|prayer| prayer.index == i);
            if is_next {
                ui.fill_rr(cell, 8.0, ACCENT.with_a(0.09));
            }
            let mut c = cell.inset_xy(10.0, 0.0);
            let mark = c.cut_left(10.0, 10.0);
            if is_next {
                ui.diamond(mark.cx(), mark.cy(), 4.0, Some(ACCENT), ACCENT, col::NOTCH);
            } else if is_cur {
                ui.diamond(mark.cx(), mark.cy(), 4.0, None, col::TEXT.with_a(0.7), col::NOTCH);
            } else {
                ui.diamond(mark.cx(), mark.cy(), 3.5, Some(col::MARKER), col::MARKER, col::NOTCH);
            }
            let bell = c.cut_right(14.0, 8.0);
            let color = if is_next {
                ACCENT
            } else if is_cur {
                col::TEXT
            } else {
                hex(0xC9D0C9)
            };
            ui.text(NAMES[i], c, 12.5, color, Weight::Regular, Align::Left);
            ui.text(&hhmm(t[i]), c, 12.5, color, Weight::Regular, Align::Right);
            // Whether this prayer reminds you (change it in Settings).
            if i != 1 {
                let on = self.bells[i];
                ui.icon(
                    if on { glyph::BELL } else { glyph::MUTE },
                    bell,
                    10.0,
                    if on { col::DIM } else { col::FAINT.with_a(0.6) },
                );
            }
        }
    }

    fn draw_nav(&self, ui: &mut Ui, r: &mut Rect) {
        let mut row = r.cut_top(24.0, 10.0);
        ui.button_accent(row.cut_right(64.0, 0.0), "Done", A_DONE, ACCENT);
        let pages = [
            (Page::Location, "Location"),
            (Page::Reminders, "Reminders"),
            (Page::Adjust, "Adjust"),
        ];
        let cells = row.columns(3, 6.0);
        for (slot, ((page, name), cell)) in pages.into_iter().zip(cells).enumerate() {
            ui.chip(cell, name, A_PAGE + slot as u32, page == self.page, ACCENT);
        }
    }

    /// Settings > Location: a city search, or coordinates typed by hand.
    fn draw_location(&mut self, ui: &mut Ui, mut r: Rect) {
        self.draw_nav(ui, &mut r);
        let (body, mut footer) = Self::location_layout(r);
        r = body;
        if self.manual_view {
            let mut top = r.cut_top(24.0, 7.0);
            ui.chip(top.cut_right(102.0, 8.0), "Find a city", A_MANUAL, false, ACCENT);
            ui.text("Advanced manual location", top, 12.0, col::TEXT, Weight::Semi, Align::Left);

            let (draft_latitude, draft_longitude, draft_timezone) = self.pending_manual_base();
            let coordinate_value = match &self.editing {
                Some(Editing::Coordinates(text)) => text.clone(),
                _ => format!("{draft_latitude:.4}, {draft_longitude:.4}"),
            };
            let editing_coordinates = matches!(self.editing, Some(Editing::Coordinates(_)));
            let mut coordinates = r.cut_top(24.0, 7.0);
            ui.text(
                "Coordinates",
                coordinates.cut_left(82.0, 8.0),
                11.5,
                col::DIM,
                Weight::Regular,
                Align::Left,
            );
            ui.text_field(
                coordinates,
                &coordinate_value,
                "latitude, longitude",
                editing_coordinates,
                A_COORDINATES,
                ACCENT,
            );

            let timezone_value = match &self.editing {
                Some(Editing::Timezone(text)) => text.clone(),
                _ if draft_timezone == "system" => String::new(),
                _ => draft_timezone.clone(),
            };
            let editing_timezone = matches!(self.editing, Some(Editing::Timezone(_)));
            let mut timezone_row = r.cut_top(24.0, 7.0);
            ui.text(
                "Time zone",
                timezone_row.cut_left(82.0, 8.0),
                11.5,
                col::DIM,
                Weight::Regular,
                Align::Left,
            );
            ui.chip(
                timezone_row.cut_right(106.0, 7.0),
                "Use PC zone",
                A_SYSTEM_TIMEZONE,
                draft_timezone == "system",
                ACCENT,
            );
            ui.text_field(timezone_row, &timezone_value, "Europe/London", editing_timezone, A_TIMEZONE, ACCENT);

            let message = self.location_error.as_deref().unwrap_or(if draft_timezone == "system" {
                "PC time zone explicitly selected; coordinates do not imply a zone"
            } else {
                "Manual coordinates use the named IANA time zone above"
            });
            ui.text(
                message,
                r.cut_top(18.0, 5.0),
                10.5,
                if self.location_error.is_some() { col::RED } else { col::FAINT },
                Weight::Regular,
                Align::Left,
            );
            ui.text(
                "City data © GeoNames · CC BY 4.0",
                r.cut_top(14.0, 0.0),
                9.5,
                col::FAINT,
                Weight::Regular,
                Align::Right,
            );
        } else {
            let mut search_row = r.cut_top(24.0, 6.0);
            ui.chip(search_row.cut_right(116.0, 8.0), "Advanced manual", A_MANUAL, false, ACCENT);
            let query = match &self.editing {
                Some(Editing::Search(text)) => text.as_str(),
                _ => self.search_query.as_str(),
            };
            ui.text_field(
                search_row,
                query,
                "Search cities offline...",
                matches!(self.editing, Some(Editing::Search(_))),
                A_SEARCH,
                ACCENT,
            );

            let displayed = self.pending_location.clone().unwrap_or_else(|| LocationChoice {
                city_id: self.city_id,
                name: self.place(),
                latitude: self.lat,
                longitude: self.lon,
                timezone: self.timezone.clone(),
            });
            let mut selected = r.cut_top(24.0, 5.0);
            ui.text(
                &displayed.name,
                selected.cut_left(selected.w * 0.52, 6.0),
                11.0,
                ACCENT,
                Weight::Semi,
                Align::Left,
            );
            ui.text(
                &format!("{:.4}, {:.4}  ·  {}", displayed.latitude, displayed.longitude, displayed.timezone),
                selected,
                10.0,
                col::FAINT,
                Weight::Regular,
                Align::Right,
            );

            if query.is_empty() {
                ui.text(
                    "Type a city name, then use ↑/↓ and Enter or click a result",
                    r.cut_top(24.0, 0.0),
                    11.0,
                    col::DIM,
                    Weight::Regular,
                    Align::Center,
                );
            } else if self.search_results.is_empty() {
                ui.text(
                    "No matching city. Try a wider spelling or use Advanced manual.",
                    r.cut_top(24.0, 0.0),
                    11.0,
                    col::DIM,
                    Weight::Regular,
                    Align::Center,
                );
            } else {
                for (index, city) in self.search_results.iter().enumerate() {
                    let row = r.cut_top(22.0, 2.0);
                    let selected = self.pending_location.as_ref().and_then(|choice| choice.city_id) == Some(city.id);
                    if index == self.search_cursor || selected {
                        ui.fill_rr(row, 6.0, if selected { ACCENT.with_a(0.18) } else { col::BTN_HOVER });
                    }
                    let mut content = row.inset_xy(8.0, 0.0);
                    ui.text(
                        city.name,
                        content.cut_left(content.w * 0.38, 4.0),
                        11.5,
                        if selected { ACCENT } else { col::TEXT },
                        Weight::Semi,
                        Align::Left,
                    );
                    let area = if city.region.is_empty() {
                        city.country.to_string()
                    } else {
                        format!("{}, {}", city.region, city.country)
                    };
                    ui.text(&area, content, 10.5, col::DIM, Weight::Regular, Align::Left);
                    ui.hit(row, A_RESULT + index as u32);
                }
            }
            ui.text(
                "City data © GeoNames · CC BY 4.0",
                r.cut_top(12.0, 0.0),
                9.0,
                col::FAINT,
                Weight::Regular,
                Align::Right,
            );
        }

        let confirm = footer.cut_right(132.0, 8.0);
        if self.pending_location.is_some() {
            ui.button_accent(confirm, "Confirm location", A_CONFIRM_LOCATION, ACCENT);
            ui.button(footer.cut_right(76.0, 0.0), "Cancel", A_CANCEL_LOCATION);
        } else {
            ui.fill_rr(confirm, confirm.h / 2.0, col::BTN);
            ui.text("Confirm location", confirm, 12.0, col::FAINT, Weight::Semi, Align::Center);
        }
    }

    fn location_layout(mut r: Rect) -> (Rect, Rect) {
        let footer = r.cut_bottom(28.0, 8.0);
        (r, footer)
    }

    fn draw_reminders(&mut self, ui: &mut Ui, mut r: Rect) {
        self.draw_nav(ui, &mut r);
        const LABEL_W: f32 = 74.0;
        let label = |ui: &mut Ui, row: &mut Rect, text: &str| {
            ui.text(text, row.cut_left(LABEL_W, 0.0), 12.0, col::DIM, Weight::Regular, Align::Left);
        };

        // Asr: Shafi'i (shadow equal to height) or Hanafi (twice the height).
        let mut row = r.cut_top(24.0, 6.0);
        label(ui, &mut row, "Asr");
        let choices = row.cut_left(row.w * 0.5, 0.0).columns(2, 6.0);
        ui.chip(choices[0], "Shafi", A_ASR, !self.hanafi, ACCENT);
        ui.chip(choices[1], "Hanafi", A_ASR + 1, self.hanafi, ACCENT);
        let mut row = r.cut_top(24.0, 6.0);
        label(ui, &mut row, "Remind");
        for (i, cell) in row.columns(BEFORE.len(), 6.0).into_iter().enumerate() {
            let label = if BEFORE[i] == 0 {
                "On time".to_string()
            } else {
                format!("{} min before", BEFORE[i])
            };
            ui.chip(cell, &label, A_BEFORE + i as u32, self.before == BEFORE[i], ACCENT);
        }
        ui.toggle(
            r.cut_top(26.0, 0.0),
            "Countdown in the notch 15 minutes before",
            self.live_on,
            A_LIVE,
            ACCENT,
        );
        ui.button(r.cut_top(24.0, 0.0), "Run the three-step setup wizard", S_REOPEN);
    }

    fn draw_adjust(&mut self, ui: &mut Ui, mut r: Rect) {
        self.draw_nav(ui, &mut r);
        let t = self.today();
        let intro = r.cut_top(16.0, 8.0);
        ui.text("Nudge a time to match your mosque or calendar", intro, 11.0, col::DIM, Weight::Regular, Align::Left);
        // Two columns of three: Fajr, Sunrise, Dhuhr down the left, then
        // Asr, Maghrib, Isha down the right.
        let rows = r.rows(3, 8.0);
        let cells = rows.iter().flat_map(|row| row.columns(2, 16.0).into_iter().enumerate());
        for (slot, (column, mut c)) in cells.enumerate() {
            let i = column * 3 + slot / 2;
            let (name, time) = (c.cut_left(62.0, 0.0), c.cut_left(60.0, 6.0));
            ui.text(NAMES[i], name, 12.0, col::TEXT, Weight::Regular, Align::Left);
            ui.text(&hhmm(t[i]), time, 12.0, col::DIM, Weight::Regular, Align::Left);
            // [-] +3 [+]
            let (minus, value, plus) = (c.cut_left(24.0, 4.0), c.cut_left(32.0, 4.0), c.cut_left(24.0, 0.0));
            let offset = self.offsets[i];
            let (shown, ink) = match offset {
                0 => ("0".to_owned(), col::DIM),
                _ => (format!("{offset:+}"), ACCENT),
            };
            ui.icon_btn(minus, glyph::REMOVE, A_MINUS + i as u32, 10.0, col::TEXT, Some(col::BTN), "A minute earlier");
            ui.text(&shown, value, 12.0, ink, Weight::Semi, Align::Center);
            ui.icon_btn(plus, glyph::ADD, A_PLUS + i as u32, 10.0, col::TEXT, Some(col::BTN), "A minute later");
        }
    }
}

impl Prayer {
    /// Applies a click on one of the panel's preference controls. Returns
    /// false when `id` is not one of them, or the click changed nothing.
    fn change_preference(&mut self, id: u32) -> bool {
        /// Which of `count` consecutive ids starting at `first` was hit.
        fn slot(id: u32, first: u32, count: usize) -> Option<usize> {
            id.checked_sub(first).map(|k| k as usize).filter(|&k| k < count)
        }
        if let Some(k) = slot(id, A_MINUS, 6) {
            self.offsets[k] = (self.offsets[k] - 1).max(-OFFSET_LIMIT);
        } else if let Some(k) = slot(id, A_PLUS, 6) {
            self.offsets[k] = (self.offsets[k] + 1).min(OFFSET_LIMIT);
        } else if let Some(k) = slot(id, A_BELL, 6) {
            // Sunrise (slot 1) is not a prayer and has no reminder.
            if k == 1 {
                return false;
            }
            self.bells[k] ^= true;
        } else if let Some(k) = slot(id, A_BEFORE, BEFORE.len()) {
            self.before = BEFORE[k];
        } else if let Some(k) = slot(id, A_ASR, 2) {
            self.hanafi = k == 1;
        } else if let Some(k) = slot(id, A_NEXT_SHOWS, 2) {
            self.countdown = k == 1;
        } else if id == A_HIJRI_MINUS || id == A_HIJRI_PLUS {
            let step = if id == A_HIJRI_MINUS { -1 } else { 1 };
            self.hijri_adjust = (self.hijri_adjust + step).clamp(-HIJRI_ADJUST_MAX, HIJRI_ADJUST_MAX);
        } else {
            let flag = match id {
                A_LIVE => &mut self.live_on,
                A_HIJRI => &mut self.hijri_on,
                A_SUNRISE => &mut self.sunrise_row,
                _ => return false,
            };
            *flag = !*flag;
        }
        true
    }
}

impl Module for Prayer {
    fn as_prayer(&mut self) -> Option<&mut Prayer> {
        Some(self)
    }

    fn background_service(&self) -> bool {
        true
    }

    fn resting_notch(&self) -> bool {
        self.setup.is_none() && self.setup_version > 0
    }

    fn tip(&self, id: u32) -> &'static str {
        match id {
            A_DONE => "Back to today's times",
            A_SETTINGS => "Location, calculation method and minute adjustments",
            i if (A_PAGE..A_PAGE + 5).contains(&i) => "Switch settings page",
            A_SEARCH => "Search the bundled offline city database",
            i if (A_RESULT..A_RESULT + 3).contains(&i) => "Use this city's coordinates and time zone",
            A_MANUAL => "Switch between city search and advanced manual location",
            A_COORDINATES => "Enter latitude and longitude manually",
            A_TIMEZONE => "Enter an IANA time-zone identifier",
            A_SYSTEM_TIMEZONE => "Explicitly use this PC's time zone",
            A_CONFIRM_LOCATION => "Save the selected prayer location",
            A_CANCEL_LOCATION => "Discard the pending location change",
            A_ASR => "Earlier Asr: Shafi'i, Maliki and Hanbali",
            i if i == A_ASR + 1 => "Later Asr: Hanafi",
            i if (A_BEFORE..A_BEFORE + 10).contains(&i) => "How early the reminder comes",
            A_LIVE => "Count down on the closed notch 15 minutes before",
            A_HIJRI => "Show the Islamic date on the expanded notch",
            A_HIJRI_MINUS => "Move the Islamic date a day earlier",
            A_HIJRI_PLUS => "Move the Islamic date a day later",
            i if (A_BELL..A_BELL + 6).contains(&i) && i != A_BELL + 1 => "Reminder for this prayer on or off",
            i if (A_MINUS..A_MINUS + 6).contains(&i) => "One minute earlier",
            i if (A_PLUS..A_PLUS + 6).contains(&i) => "One minute later",
            A_T_OK => "Close this reminder",
            A_NOTIFICATION_OPTIONS => "Prayer notification appearance and previews",
            A_STOP_ADHAN => "Stop the adhan that is playing",
            _ => "",
        }
    }

    fn title(&self) -> &'static str {
        "Prayer Times"
    }

    fn accent(&self) -> Color {
        ACCENT
    }

    fn icon(&self) -> &'static str {
        MOON
    }

    /// The setup wizard and the location page need more room than a
    /// normal tab.
    fn size(&self) -> (f32, f32) {
        if self.setup.is_some() {
            (580.0, 360.0)
        } else if self.page == Page::Location {
            (520.0, 270.0)
        } else {
            crate::modules::PANEL
        }
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        if let Some(wizard) = self.setup.as_mut() {
            if !wizard.sound_seeded {
                wizard.draft.sound = ctx.settings.sound;
                wizard.sound_seeded = true;
            }
            if wizard.required || !self.setup_opened {
                ctx.open_my_tab();
                self.setup_opened = true;
            }
        }
        self.reminder_tick(ctx);
    }

    fn toast_presented(&mut self, token: &str, ctx: &mut Ctx) {
        let mut next = self.delivery_state.clone();
        if !next.acknowledge(token, unix_now().round() as i64) {
            return;
        }
        match store::write_checked("prayer-delivery.txt", &next.encode()) {
            Ok(()) => {
                self.delivery_state = next;
                self.notification_coordinator.complete(token);
                self.last_delivery_save = unix_now().round() as i64;
                self.delivery_error = None;
                self.delivery_error_reported = false;
            }
            Err(error) => self.report_reminder_error(
                ctx,
                format!("Reminder was shown but its acknowledgment could not be saved: {error}"),
            ),
        }
    }

    fn toast_expired(&mut self, token: &str, ctx: &mut Ctx) {
        let mut next = self.delivery_state.clone();
        if !next.expire(token, unix_now().round() as i64) {
            return;
        }
        match store::write_checked("prayer-delivery.txt", &next.encode()) {
            Ok(()) => {
                self.delivery_state = next;
                self.notification_coordinator.complete(token);
                self.last_delivery_save = unix_now().round() as i64;
            }
            Err(error) => self.report_reminder_error(ctx, format!("An expired reminder could not be removed from storage: {error}")),
        }
    }

    fn draw(&mut self, ui: &mut Ui, r: Rect) {
        if self.setup.is_some() {
            self.draw_setup(ui, r);
            return;
        }
        match self.page {
            Page::Main => self.draw_main(ui, r),
            Page::Location => self.draw_location(ui, r),
            Page::Reminders => self.draw_reminders(ui, r),
            Page::Adjust => self.draw_adjust(ui, r),
        }
    }

    fn action(&mut self, id: u32, _rel: Rel, ctx: &mut Ctx) {
        if self.setup_action(id, ctx) {
            return;
        }
        if self.editing.is_some() && !matches!(id, A_SEARCH | A_COORDINATES | A_TIMEZONE) {
            self.editing = None;
            ctx.want_keyboard(false);
        }
        match id {
            A_NOTIFICATION_OPTIONS => ctx.show_tray_menu(),
            A_STOP_ADHAN => crate::sound::stop_adhan(),
            A_SETTINGS => {
                self.page = Page::Location;
                self.manual_view = self.location_mode == LocationMode::Manual;
                self.pending_location = None;
                self.search_query.clear();
                self.search_results.clear();
            }
            A_DONE => {
                self.pending_location = None;
                self.page = Page::Main;
            }
            i if (A_PAGE..A_PAGE + 3).contains(&i) => {
                self.pending_location = None;
                self.page = [Page::Location, Page::Reminders, Page::Adjust][(i - A_PAGE) as usize];
            }
            A_SEARCH => {
                if !matches!(self.editing, Some(Editing::Search(_))) {
                    self.editing = Some(Editing::Search(self.search_query.clone()));
                    self.refresh_search();
                    self.search_cursor = 0;
                }
                ctx.want_keyboard(true);
            }
            i if (A_RESULT..A_RESULT + 3).contains(&i) => {
                self.select_search_result((i - A_RESULT) as usize);
                ctx.want_keyboard(false);
            }
            A_CONFIRM_LOCATION => self.confirm_pending_location(ctx),
            A_CANCEL_LOCATION => {
                self.cancel_pending_location();
            }
            A_MANUAL => {
                self.manual_view = !self.manual_view;
                self.editing = None;
                self.pending_location = None;
                self.location_error = None;
                ctx.want_keyboard(false);
            }
            A_COORDINATES => {
                let (latitude, longitude, _) = self.pending_manual_base();
                self.editing = Some(Editing::Coordinates(format!("{latitude:.4}, {longitude:.4}")));
                ctx.want_keyboard(true);
            }
            A_TIMEZONE => {
                let (_, _, zone) = self.pending_manual_base();
                self.editing = Some(Editing::Timezone(if zone == "system" { String::new() } else { zone }));
                ctx.want_keyboard(true);
            }
            A_SYSTEM_TIMEZONE => {
                let (latitude, longitude, _) = self.pending_manual_base();
                self.pending_location = LocationChoice::manual(latitude, longitude, "system".to_owned());
                self.location_error = None;
            }
            other => {
                if self.change_preference(other) {
                    self.save();
                }
            }
        }
    }

    fn key(&mut self, vk: u16, _ctrl: bool, ctx: &mut Ctx) -> bool {
        if self.setup.is_some() {
            match vk {
                0x0D => {
                    if self.setup.as_ref().unwrap().editing.is_some() {
                        // Keep capture after staging so Enter can confirm the
                        // highlighted choice, then continue on the next press.
                        self.commit_setup_edit();
                    } else if self.setup.as_ref().unwrap().pending_location.is_some() {
                        self.confirm_setup_location();
                    } else {
                        self.setup_action(S_NEXT, ctx);
                    }
                }
                0x1B => {
                    let wizard = self.setup.as_mut().unwrap();
                    if wizard.editing.take().is_some() {
                        ctx.want_keyboard(false);
                    } else if wizard.required {
                        wizard.error = Some("Setup is still incomplete; your existing settings have not been changed".to_owned());
                    } else {
                        self.setup = None;
                    }
                }
                0x26 if matches!(self.setup.as_ref().unwrap().editing, Some(SetupEditing::Search)) => {
                    let wizard = self.setup.as_mut().unwrap();
                    wizard.cursor = wizard.cursor.saturating_sub(1);
                }
                0x28 if matches!(self.setup.as_ref().unwrap().editing, Some(SetupEditing::Search)) => {
                    let wizard = self.setup.as_mut().unwrap();
                    wizard.cursor = (wizard.cursor + 1).min(wizard.results.len().saturating_sub(1));
                }
                0x08 => {
                    let wizard = self.setup.as_mut().unwrap();
                    match wizard.editing {
                        Some(SetupEditing::Search) => {
                            wizard.search.pop();
                            wizard.results = cities::search(&wizard.search, 3);
                            wizard.pending_location = None;
                        }
                        Some(SetupEditing::Coordinates) => {
                            wizard.coordinates.pop();
                        }
                        Some(SetupEditing::Timezone) => {
                            wizard.timezone.pop();
                        }
                        None => return false,
                    }
                }
                _ => return false,
            }
            return true;
        }
        if self.editing.is_none() && vk == 0x0D && self.page == Page::Location && self.pending_location.is_some() {
            self.confirm_pending_location(ctx);
            return true;
        }
        if self.editing.is_none() && vk == 0x1B && self.page == Page::Location && self.pending_location.is_some() {
            self.cancel_pending_location();
            return true;
        }
        if self.editing.is_none() {
            return false;
        }
        match vk {
            0x0D => {
                // Keep capture while the staged location awaits confirmation.
                // confirm_pending_location releases it after a successful save.
                self.commit_edit();
            }
            0x1B => {
                self.editing = None;
                ctx.want_keyboard(false);
            }
            0x26 if matches!(self.editing, Some(Editing::Search(_))) => {
                self.search_cursor = self.search_cursor.saturating_sub(1);
            }
            0x28 if matches!(self.editing, Some(Editing::Search(_))) => {
                self.search_cursor = (self.search_cursor + 1).min(self.search_results.len().saturating_sub(1));
            }
            0x08 => {
                match &mut self.editing {
                    Some(Editing::Search(text)) | Some(Editing::Coordinates(text)) | Some(Editing::Timezone(text)) => {
                        text.pop();
                    }
                    None => {}
                }
                self.refresh_search();
            }
            _ => return false,
        }
        true
    }

    fn chr(&mut self, c: char, _ctx: &mut Ctx) -> bool {
        if let Some(wizard) = self.setup.as_mut() {
            let accepted = match wizard.editing {
                Some(SetupEditing::Search) if !c.is_control() && wizard.search.len() < 64 => {
                    wizard.search.push(c);
                    wizard.results = cities::search(&wizard.search, 3);
                    wizard.cursor = 0;
                    wizard.pending_location = None;
                    true
                }
                Some(SetupEditing::Coordinates)
                    if (c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | ' ')) && wizard.coordinates.len() < 40 =>
                {
                    wizard.coordinates.push(c);
                    true
                }
                Some(SetupEditing::Timezone)
                    if (c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+')) && wizard.timezone.len() < 64 =>
                {
                    wizard.timezone.push(c);
                    true
                }
                _ => false,
            };
            return accepted;
        }
        let accepted = match &mut self.editing {
            Some(Editing::Search(text)) if !c.is_control() && text.len() < 64 => {
                text.push(c);
                true
            }
            Some(Editing::Coordinates(text)) if (c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | ' ')) && text.len() < 40 => {
                text.push(c);
                true
            }
            Some(Editing::Timezone(text)) if (c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+')) && text.len() < 64 => {
                text.push(c);
                true
            }
            _ => false,
        };
        if accepted {
            self.refresh_search();
        }
        accepted
    }

    fn blur(&mut self) {
        if let Some(wizard) = self.setup.as_mut() {
            wizard.editing = None;
        }
        self.editing = None;
    }

    fn live(&self) -> Option<u8> {
        if self.setup.is_some() || !self.live_on {
            return None;
        }
        let mut me = self.clone();
        me.schedule_cache = None;
        me.editing = None;
        me.page = Page::Main;
        let now = unix_now().round() as i64;
        me.next_prayer_at(now).filter(|next| next.at - now <= 15 * 60).map(|_| 55)
    }

    fn live_color(&self) -> Color {
        ACCENT
    }

    fn draw_live(&mut self, ui: &mut Ui, left: Rect, right: Rect) {
        let now = unix_now().round() as i64;
        if let Some((index, clock)) = self.resting_prayer_at(now) {
            let shown = match self.next_prayer_at(now) {
                Some(next) if self.countdown => format_countdown(next.at - now),
                _ => clock,
            };
            ui.text(NAMES[index], left, 12.0, col::TEXT, Weight::Semi, Align::Left);
            ui.digits(&shown, right, 13.0, ACCENT, Align::Right);
        } else {
            ui.text("Prayer", left, 12.0, col::TEXT, Weight::Semi, Align::Left);
            ui.text("Unavailable", right, 11.0, col::DIM, Weight::Regular, Align::Right);
        }
    }

    fn live_progress(&self) -> Option<f32> {
        self.prayer_interval_at(unix_now().round() as i64).map(|interval| interval.progress)
    }

    fn animating(&self) -> bool {
        self.editing.is_some()
    }

    fn debug_state(&self) -> String {
        let mut me = self.clone();
        me.schedule_cache = None;
        me.editing = None;
        me.page = Page::Main;
        let t = me.today();
        format!(
            "{} ({:.4}, {:.4}) {} {} tz {} : {}",
            me.place(),
            self.lat,
            self.lon,
            METHODS[self.method].1,
            if self.hanafi { "Hanafi" } else { "Shafi" },
            self.timezone,
            t.iter().map(|h| hhmm24(*h)).collect::<Vec<_>>().join(" ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(text: &str) -> Prayer {
        Prayer::from_kv(store::parse_kv(text))
    }

    #[test]
    fn countdown_uses_human_duration_units() {
        assert_eq!(format_countdown(28), "28s");
        assert_eq!(format_countdown(42 * 60), "42m");
        assert_eq!(format_countdown(5 * 60 * 60 + 46 * 60), "5h 46m");
        assert_eq!(format_countdown(-1), "0s");
    }

    #[test]
    fn next_prayer_changes_at_the_exact_event_boundary() {
        let today = [Some(1_000), Some(1_100), Some(2_000), None, None, None];
        let tomorrow = [Some(90_000), None, None, None, None, None];

        assert_eq!(select_next_prayer(999, today, tomorrow), Some(NextPrayer { index: 0, at: 1_000 }));
        assert_eq!(select_next_prayer(1_000, today, tomorrow), Some(NextPrayer { index: 2, at: 2_000 }));
    }

    #[test]
    fn after_isha_uses_tomorrows_real_fajr() {
        let today = [Some(1_000), Some(2_000), Some(3_000), Some(4_000), Some(5_000), Some(6_000)];
        let tomorrow = [Some(80_000), Some(81_000), Some(82_000), Some(83_000), Some(84_000), Some(85_000)];

        assert_eq!(
            select_next_prayer(6_001, today, tomorrow),
            Some(NextPrayer { index: 0, at: 80_000 })
        );
    }

    #[test]
    fn interval_progress_uses_previous_and_next_prayer_starts() {
        let day = [Some(100), Some(200), Some(300), Some(400), Some(500), Some(600)];
        let interval = select_prayer_interval(350, &[day]).expect("Dhuhr to Asr interval");
        assert_eq!(interval.previous, NextPrayer { index: 2, at: 300 });
        assert_eq!(interval.next, NextPrayer { index: 3, at: 400 });
        assert!((interval.progress - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn after_isha_progress_continues_across_midnight_to_tomorrows_fajr() {
        let yesterday = [None, None, None, None, None, Some(6_000)];
        let today = [Some(80_000), None, Some(90_000), None, None, None];
        let interval = select_prayer_interval(40_000, &[yesterday, today]).expect("Isha to Fajr interval");
        assert_eq!(interval.previous, NextPrayer { index: 5, at: 6_000 });
        assert_eq!(interval.next, NextPrayer { index: 0, at: 80_000 });
        let expected = (40_000.0 - 6_000.0) / (80_000.0 - 6_000.0);
        assert!((interval.progress - expected).abs() < 0.000_001);
    }

    #[test]
    fn invalid_high_latitude_events_are_skipped_without_panicking() {
        let today = [None, Some(2_000), Some(3_000), Some(4_000), Some(5_000), None];
        let tomorrow = [None; 6];

        assert_eq!(select_next_prayer(2_500, today, tomorrow), Some(NextPrayer { index: 2, at: 3_000 }));
        assert_eq!(select_next_prayer(6_000, [None; 6], [None; 6]), None);
    }

    #[test]
    fn selected_city_timezone_drives_dst_safe_next_prayer() {
        let mut prayer = settings("");
        prayer.apply_city(cities::by_id(2_643_743).unwrap());
        let now = "2026-03-29T00:30:00Z".parse::<jiff::Timestamp>().unwrap().as_second();

        let next = prayer.next_prayer_at(now).expect("London should have a next prayer");
        let local = timezone::local_at(next.at as f64, "Europe/London").unwrap();
        assert_eq!(next.index, 0);
        assert_eq!(
            local.date,
            Date {
                year: 2026,
                month: 3,
                day: 29
            }
        );
        assert!(next.at > now);

        let (index, clock) = prayer.resting_prayer_at(now).expect("resting prayer content");
        assert_eq!(index, next.index);
        assert_eq!(clock, resting_clock(local));
        assert_ne!(clock, format_countdown(next.at - now));

        let interval = prayer.prayer_interval_at(now).expect("DST-safe prayer interval");
        assert!(interval.previous.at <= now);
        assert!(interval.next.at > now);
        assert!((0.0..=1.0).contains(&interval.progress));
    }

    #[test]
    fn resting_clock_uses_the_selected_city_not_pc_wall_time() {
        let mut prayer = settings("");
        prayer.apply_city(cities::by_id(1_185_241).unwrap());
        let now = "2026-01-01T00:30:00Z".parse::<jiff::Timestamp>().unwrap().as_second();
        let next = prayer.next_prayer_at(now).unwrap();
        let local = timezone::local_at(next.at as f64, "Asia/Dhaka").unwrap();
        let (_, clock) = prayer.resting_prayer_at(now).unwrap();
        assert_eq!(clock, resting_clock(local));
        assert!(clock.contains(':'));
    }

    #[test]
    fn notch_panel_choices_default_and_survive_a_round_trip() {
        let fresh = settings("");
        assert!(!fresh.countdown);
        assert!(fresh.sunrise_row);
        let mut prayer = settings("next_shows=countdown\nsunrise_row=0\n");
        assert!(prayer.countdown);
        assert!(!prayer.sunrise_row);
        let back = Prayer::from_kv(prayer.to_kv());
        assert!(back.countdown);
        assert!(!back.sunrise_row);
        let view = prayer.view();
        assert!(view.countdown && !view.sunrise_row);
    }

    #[test]
    fn legacy_settings_migrate_without_losing_prayer_preferences() {
        let prayer = settings("city=Dhaka\nlat=23.8103\nlon=90.4125\nmethod=mwl\nasr=shafi\noff_fajr=4\nbell_fajr=1\nbefore=10\nlive=1\n");
        assert_eq!(prayer.location_mode, LocationMode::City);
        assert_eq!(prayer.city_id, Some(1_185_241));
        assert_eq!(prayer.timezone, "Asia/Dhaka");
        // Every saved method (mwl, karachi, ...) now loads as Moonsighting Committee.
        assert_eq!(prayer.method, 0);
        assert!(!prayer.hanafi);
        assert_eq!(prayer.offsets[0], 4);
        assert!(prayer.bells[0]);
        assert_eq!(prayer.before, 10);
        assert!(prayer.live_on);
    }

    #[test]
    fn prayer_reminders_are_a_background_service() {
        let prayer = settings("");
        assert!(<Prayer as Module>::background_service(&prayer));
        assert!(crate::identity::accepts_background_output(false, prayer.background_service()));
    }

    #[test]
    fn pre_reminder_card_shows_the_prayer_time_not_the_alert_time() {
        let event = Event {
            id: "asr-pre".to_owned(),
            local_date: Date {
                year: 2026,
                month: 12,
                day: 2,
            },
            prayer: schedule::Prayer::Asr,
            kind: EventKind::PreReminder { minutes: 5 },
            at: 10_000,
            config_id: 1,
        };
        assert_eq!(scheduled_prayer_at(&event), 10_300);
    }

    #[test]
    fn late_quiet_catch_up_uses_distinct_wording() {
        let (title, detail) = reminder_copy(
            DeliveryMode::QuietCatchUp,
            EventKind::OnTime,
            "Asr",
            "16:24",
            "London, United Kingdom",
            5 * 60,
        );
        assert_eq!(title, "Asr prayer");
        assert!(detail.contains("Prayer time began 5 min ago"));
        assert!(detail.contains("Scheduled for 16:24"));
        assert!(!detail.contains("Time to pray"));
        assert!(!title.starts_with("Time for"));
    }

    #[test]
    fn new_city_settings_round_trip_all_location_fields() {
        let mut prayer = settings("");
        prayer.apply_city(cities::by_id(2_643_743).unwrap());
        let loaded = Prayer::from_kv(prayer.to_kv());
        assert_eq!(loaded.location_mode, LocationMode::City);
        assert_eq!(loaded.city_id, Some(2_643_743));
        assert_eq!(loaded.city_name, "London, England, United Kingdom");
        assert_eq!(loaded.timezone, "Europe/London");
        assert!((loaded.lat - 51.50853).abs() < 0.001);
    }

    #[test]
    fn legacy_manual_coordinates_explicitly_fall_back_to_system_zone() {
        let prayer = settings("city=custom\nlat=40.7128\nlon=-74.0060\n");
        assert_eq!(prayer.location_mode, LocationMode::Manual);
        assert_eq!(prayer.city_id, None);
        assert_eq!(prayer.timezone, "system");
        assert_eq!(prayer.lat, 40.7128);
        assert_eq!(prayer.lon, -74.0060);
    }

    #[test]
    fn invalid_manual_values_are_rejected_or_migrated_safely() {
        assert!(!valid_coordinates(91.0, 0.0));
        assert!(!valid_coordinates(0.0, -181.0));
        let mut prayer = settings("location_mode=manual\ncity=custom\nlat=51.5\nlon=-0.1\ntimezone=Not/AZone\n");
        assert_eq!(prayer.timezone, "system");
        assert!(!prayer.apply_manual_coordinates(100.0, 10.0));
        assert!(!prayer.apply_manual_timezone("Invalid/Zone"));
    }

    #[test]
    fn city_and_timezone_changes_invalidate_cached_times() {
        let mut prayer = settings("");
        prayer.cache = Some(("old".to_string(), [1.0; 6]));
        prayer.apply_city(cities::by_id(2_643_743).unwrap());
        assert!(prayer.cache.is_none());
        prayer.cache = Some(("old".to_string(), [1.0; 6]));
        assert!(prayer.apply_manual_timezone("America/Toronto"));
        assert!(prayer.cache.is_none());
    }

    #[test]
    fn onboarding_method_changes_the_selected_city_preview() {
        let mut wizard = SetupWizard::fresh();
        wizard.draft.location = Some(DraftLocation::City(2_643_743));
        wizard.draft.method = CalculationMethod::MuslimWorldLeague;
        let mwl = Prayer::setup_preview(&wizard);
        wizard.draft.method = CalculationMethod::Isna;
        let isna = Prayer::setup_preview(&wizard);
        assert_ne!(hhmm24(mwl[0]), hhmm24(isna[0]));
    }

    #[test]
    fn onboarding_asr_and_reminder_choices_round_trip_in_existing_format() {
        let mut prayer = settings("");
        prayer.hanafi = false;
        prayer.bells = [true, false, true, false, true, false];
        prayer.before = 10;
        prayer.setup_version = onboarding::SETUP_VERSION;
        let loaded = Prayer::from_kv(prayer.to_kv());
        assert!(!loaded.hanafi);
        assert_eq!(loaded.bells, prayer.bells);
        assert_eq!(loaded.before, 10);
        assert_eq!(loaded.setup_version, onboarding::SETUP_VERSION);
    }

    #[test]
    fn reopening_setup_does_not_change_saved_prayer_preferences() {
        let mut prayer = settings("city_id=2643743\ncity=London\nmethod=mwl\nasr=shafi\nbell_fajr=1\nbefore=5\n");
        let before = prayer.to_kv();
        prayer.start_setup_from_current(Sound::Pop);
        assert_eq!(prayer.to_kv(), before);
        assert!(prayer.setup.is_some());
    }

    fn london(country_code: &str) -> City {
        cities::search("London", 50)
            .into_iter()
            .find(|city| city.country_code == country_code)
            .expect("bundled city data should include this London")
    }

    #[test]
    fn mouse_result_selection_is_pending_until_confirmed() {
        let mut prayer = settings("city_id=1185241\ncity=Dhaka\n");
        let original = prayer.city_id;
        prayer.search_results = vec![london("GB")];

        assert!(prayer.select_search_result(0));
        assert_eq!(prayer.city_id, original);
        assert_eq!(prayer.pending_location.as_ref().and_then(|choice| choice.city_id), Some(2_643_743));
    }

    #[test]
    fn keyboard_result_selection_stages_the_highlighted_city() {
        let mut prayer = settings("city_id=1185241\ncity=Dhaka\n");
        prayer.search_results = vec![london("GB")];
        prayer.search_cursor = 0;
        prayer.editing = Some(Editing::Search("London".to_owned()));

        assert!(prayer.commit_edit());
        assert_eq!(prayer.city_id, Some(1_185_241));
        assert_eq!(prayer.pending_location.as_ref().and_then(|choice| choice.city_id), Some(2_643_743));
    }

    #[test]
    fn confirmed_location_persists_and_refreshes_calculations_and_schedule() {
        let mut prayer = settings("city_id=1185241\ncity=Dhaka\n");
        prayer.cache = Some(("old".to_owned(), [1.0; 6]));
        prayer.schedule_cache = Some(ScheduleCache {
            config_id: 1,
            local_date: Date {
                year: 2026,
                month: 1,
                day: 1,
            },
            events: Vec::new(),
        });
        prayer.pending_location = Some(LocationChoice::city(london("GB")));

        let confirmed = prayer.confirmed_location_candidate().unwrap();
        assert_eq!(confirmed.city_id, Some(2_643_743));
        assert_eq!(confirmed.timezone, "Europe/London");
        assert!(confirmed.cache.is_none());
        assert!(confirmed.schedule_cache.is_none());
        let dir = std::env::temp_dir().join(format!("waqt-location-confirm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prayer.txt");
        store::write_path_checked(&path, &store::write_kv(&confirmed.to_kv())).unwrap();
        let reloaded = Prayer::from_kv(store::parse_kv(&std::fs::read_to_string(path).unwrap()));
        assert_eq!(reloaded.city_id, Some(2_643_743));
        assert_eq!(reloaded.timezone, "Europe/London");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn can_switch_from_london_uk_to_london_ontario() {
        let mut prayer = settings("");
        prayer.apply_city(london("GB"));
        prayer.pending_location = Some(LocationChoice::city(london("CA")));

        let confirmed = prayer.confirmed_location_candidate().unwrap();
        assert_eq!(confirmed.city_name, "London, Ontario, Canada");
        assert_eq!(confirmed.timezone, "America/Toronto");
    }

    #[test]
    fn canceling_pending_location_keeps_saved_location() {
        let mut prayer = settings("");
        prayer.apply_city(london("GB"));
        prayer.pending_location = Some(LocationChoice::city(london("CA")));
        prayer.cancel_pending_location();

        assert!(prayer.pending_location.is_none());
        assert_eq!(prayer.city_id, Some(2_643_743));
        assert_eq!(prayer.timezone, "Europe/London");
    }

    #[test]
    fn manual_location_requires_valid_coordinates_and_timezone() {
        assert!(LocationChoice::manual(51.5, -0.1, "Europe/London".to_owned()).is_some());
        assert!(LocationChoice::manual(91.0, -0.1, "Europe/London".to_owned()).is_none());
        assert!(LocationChoice::manual(51.5, -0.1, "Not/AZone".to_owned()).is_none());
    }

    #[test]
    fn onboarding_city_selection_remains_draft_only_before_finish() {
        let prayer = settings("city_id=1185241\ncity=Dhaka\nmethod=karachi\n");
        let before = prayer.to_kv();
        let mut wizard = SetupWizard::fresh();
        wizard.draft.location = Some(DraftLocation::City(london("GB").id));

        assert_eq!(prayer.to_kv(), before);
        assert_eq!(wizard.draft.location, Some(DraftLocation::City(2_643_743)));
    }

    #[test]
    fn onboarding_mouse_selection_stages_first_second_and_third_results() {
        let results = cities::search("London", 3);
        assert_eq!(results.len(), 3);
        assert_eq!(results[1].country_code, "CA", "London, Ontario should be the second result");

        for index in 0..3 {
            let mut prayer = settings("");
            prayer.setup = Some(SetupWizard::fresh());
            prayer.setup.as_mut().unwrap().results = results.clone();

            assert!(prayer.stage_setup_result(index));
            let wizard = prayer.setup.as_ref().unwrap();
            assert_eq!(wizard.pending_location, Some(DraftLocation::City(results[index].id)));
            assert!(wizard.draft.location.is_none(), "selection must remain unconfirmed");

            assert!(prayer.confirm_setup_location());
            let wizard = prayer.setup.as_ref().unwrap();
            assert_eq!(wizard.draft.location, Some(DraftLocation::City(results[index].id)));
            assert!(wizard.pending_location.is_none());
        }
    }

    #[test]
    fn onboarding_keyboard_selection_stages_london_ontario_before_confirmation() {
        let mut prayer = settings("");
        prayer.setup = Some(SetupWizard::fresh());
        let wizard = prayer.setup.as_mut().unwrap();
        wizard.search = "London".to_owned();
        wizard.results = cities::search("London", 3);
        wizard.cursor = 1;
        wizard.editing = Some(SetupEditing::Search);

        assert!(prayer.commit_setup_edit());
        let wizard = prayer.setup.as_ref().unwrap();
        assert_eq!(wizard.pending_location, Some(DraftLocation::City(london("CA").id)));
        assert!(wizard.draft.location.is_none());

        assert!(prayer.confirm_setup_location());
        assert_eq!(
            prayer.setup.as_ref().unwrap().draft.location,
            Some(DraftLocation::City(london("CA").id))
        );
    }

    #[test]
    fn onboarding_footer_is_fixed_for_zero_to_three_results() {
        let requested = crate::app::expanded_module_size((580.0, 360.0));
        assert_eq!(requested, (580.0, 360.0));

        // 280 DIPs is the usable top/bottom-edge content height after the
        // 360-DIP canvas cap, padding and tab bar are applied.
        for result_count in 0..=3 {
            let mut panel = Rect::new(0.0, 0.0, requested.0, 280.0);
            panel.cut_top(28.0, 10.0);
            let (body, footer) = Prayer::setup_layout(panel);
            let rows_height = result_count as f32 * 32.0;
            let required = 36.0 + rows_height + 38.0 + 16.0;

            assert_eq!(footer.h, 28.0);
            assert_eq!(footer.b(), 280.0);
            assert!(body.b() <= footer.y);
            assert!(
                body.h >= required,
                "{result_count} result rows must fit above onboarding navigation"
            );
        }
    }

    #[test]
    fn location_footer_remains_visible_below_three_results() {
        let mut prayer = settings("");
        prayer.page = Page::Location;
        let (_, height) = crate::app::expanded_module_size(<Prayer as Module>::size(&prayer));
        let mut body = Rect::new(0.0, 0.0, 520.0, height);
        body.cut_top(24.0, 10.0);
        let (body, footer) = Prayer::location_layout(body);

        assert_eq!(footer.h, 28.0);
        assert_eq!(footer.b(), height);
        assert!(body.h >= 143.0, "search, selection and three result rows must fit above the footer");
    }
}
