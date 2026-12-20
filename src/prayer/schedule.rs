//! Pure prayer reminder scheduling and recovery policy.
//!
//! Times produced here are regression-compatible with Waqt's astronomical
//! calculator. They are not an independent religious accuracy validation.
//! High-latitude fallback rules are intentionally not invented: an event whose
//! angle cannot be calculated is omitted. Time-zone transitions come from the
//! bundled IANA database; a running app should be updated when rules change.

use std::collections::HashSet;

use super::calc::{AsrRule, Calculation, CalculationMethod, Coordinates, Date};
use super::timezone;

pub const STATE_VERSION: u32 = 2;
const MAX_RECORDS: usize = 256;
const RECORD_RETENTION_SECONDS: i64 = 3 * 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Prayer {
    Fajr,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

impl Prayer {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fajr => "Fajr",
            Self::Dhuhr => "Dhuhr",
            Self::Asr => "Asr",
            Self::Maghrib => "Maghrib",
            Self::Isha => "Isha",
        }
    }

    fn calculation_index(self) -> usize {
        match self {
            Self::Fajr => 0,
            Self::Dhuhr => 2,
            Self::Asr => 3,
            Self::Maghrib => 4,
            Self::Isha => 5,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Fajr => "fajr",
            Self::Dhuhr => "dhuhr",
            Self::Asr => "asr",
            Self::Maghrib => "maghrib",
            Self::Isha => "isha",
        }
    }
}

const DAILY_PRAYERS: [Prayer; 5] = [Prayer::Fajr, Prayer::Dhuhr, Prayer::Asr, Prayer::Maghrib, Prayer::Isha];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EventKind {
    PreReminder { minutes: u32 },
    OnTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: String,
    pub local_date: Date,
    pub prayer: Prayer,
    pub kind: EventKind,
    pub at: i64,
    pub config_id: u64,
}

#[derive(Clone, Debug)]
pub struct ScheduleConfig {
    pub coordinates: Coordinates,
    pub timezone: String,
    pub method: CalculationMethod,
    pub asr_rule: AsrRule,
    pub minute_offsets: [i32; 6],
    pub enabled: [bool; 6],
    pub pre_reminder_minutes: u32,
}

impl ScheduleConfig {
    /// A stable identity for every setting that can alter delivery or timing.
    pub fn identity(&self) -> u64 {
        let mut hash = StableHash::new();
        hash.add(&self.coordinates.latitude.to_bits().to_le_bytes());
        hash.add(&self.coordinates.longitude.to_bits().to_le_bytes());
        hash.add(self.timezone.as_bytes());
        hash.add(&[method_key(self.method), asr_key(self.asr_rule)]);
        for offset in self.minute_offsets {
            hash.add(&offset.to_le_bytes());
        }
        for enabled in self.enabled {
            hash.add(&[enabled as u8]);
        }
        hash.add(&self.pre_reminder_minutes.to_le_bytes());
        hash.finish()
    }
}

struct StableHash(u64);

impl StableHash {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }

    fn add(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }

    fn finish(self) -> u64 {
        self.0
    }
}

fn method_key(method: CalculationMethod) -> u8 {
    match method {
        CalculationMethod::Karachi => 0,
        CalculationMethod::MuslimWorldLeague => 1,
        CalculationMethod::Isna => 2,
        CalculationMethod::Egypt => 3,
        CalculationMethod::Makkah => 4,
        CalculationMethod::MoonsightingCommittee => 5,
    }
}

fn asr_key(rule: AsrRule) -> u8 {
    match rule {
        AsrRule::Standard => 0,
        AsrRule::Hanafi => 1,
    }
}

fn date_key(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

fn event_id(date: Date, prayer: Prayer, kind: EventKind, config_id: u64) -> String {
    let kind = match kind {
        EventKind::PreReminder { minutes } => format!("pre-{minutes}"),
        EventKind::OnTime => "on-time".to_owned(),
    };
    format!("{}|{}|{}|{:016x}", date_key(date), prayer.key(), kind, config_id)
}

pub fn build_for_dates(config: &ScheduleConfig, dates: &[Date]) -> Result<Vec<Event>, String> {
    let config_id = config.identity();
    let mut events = Vec::new();
    for &date in dates {
        let timestamps = timezone::calculate_timestamps(
            Calculation {
                date,
                coordinates: config.coordinates,
                utc_offset: 0.0,
                method: config.method,
                asr_rule: config.asr_rule,
                minute_offsets: config.minute_offsets,
            },
            &config.timezone,
        )?;
        for prayer in DAILY_PRAYERS {
            let index = prayer.calculation_index();
            if !config.enabled[index] {
                continue;
            }
            let Some(at) = timestamps[index] else {
                continue;
            };
            if config.pre_reminder_minutes > 0 {
                let kind = EventKind::PreReminder {
                    minutes: config.pre_reminder_minutes,
                };
                events.push(Event {
                    id: event_id(date, prayer, kind, config_id),
                    local_date: date,
                    prayer,
                    kind,
                    at: at - i64::from(config.pre_reminder_minutes) * 60,
                    config_id,
                });
            }
            let kind = EventKind::OnTime;
            events.push(Event {
                id: event_id(date, prayer, kind, config_id),
                local_date: date,
                prayer,
                kind,
                at,
                config_id,
            });
        }
    }
    events.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    Ok(events)
}

/// Build enough dates for recovery near midnight plus tomorrow's real Fajr.
pub fn build_window(config: &ScheduleConfig, now: i64, recovery_seconds: i64) -> Result<Vec<Event>, String> {
    let earlier = timezone::local_at((now - recovery_seconds) as f64, &config.timezone)?.date;
    let today = timezone::local_at(now as f64, &config.timezone)?.date;
    let tomorrow = today.tomorrow();
    let mut dates = vec![earlier];
    if today != earlier {
        dates.push(today);
    }
    dates.push(tomorrow);
    build_for_dates(config, &dates)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryRecord {
    pub id: String,
    pub delivered_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRecord {
    pub event: Event,
    pub pending_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeliveryState {
    pub last_check: Option<i64>,
    pub delivered: Vec<DeliveryRecord>,
    pub pending: Vec<PendingRecord>,
}

impl DeliveryState {
    pub fn encode(&self) -> String {
        let mut output = format!("version={STATE_VERSION}\n");
        if let Some(last_check) = self.last_check {
            output.push_str(&format!("last_check={last_check}\n"));
        }
        for record in &self.delivered {
            output.push_str(&format!("delivered={}|{}\n", record.delivered_at, record.id));
        }
        for record in &self.pending {
            let event = &record.event;
            output.push_str(&format!(
                "pending={}~{}~{}~{}~{}~{:016x}~{}\n",
                record.pending_at,
                event.at,
                date_key(event.local_date),
                event.prayer.key(),
                kind_key(event.kind),
                event.config_id,
                event.id
            ));
        }
        output
    }

    pub fn decode(input: &str) -> Result<Self, String> {
        let mut state = Self::default();
        let mut version = None;
        for line in input.lines() {
            if let Some(value) = line.strip_prefix("version=") {
                version = Some(value.parse::<u32>().map_err(|_| "invalid delivery-state version")?);
            } else if let Some(value) = line.strip_prefix("last_check=") {
                state.last_check = Some(value.parse().map_err(|_| "invalid last_check")?);
            } else if let Some(value) = line.strip_prefix("delivered=") {
                let (timestamp, id) = value.split_once('|').ok_or("invalid delivery record")?;
                if id.is_empty() {
                    return Err("empty delivery identity".to_owned());
                }
                state.delivered.push(DeliveryRecord {
                    id: id.to_owned(),
                    delivered_at: timestamp.parse().map_err(|_| "invalid delivery timestamp")?,
                });
            } else if let Some(value) = line.strip_prefix("pending=") {
                let fields: Vec<&str> = value.splitn(7, '~').collect();
                if fields.len() != 7 {
                    return Err("invalid pending delivery record".to_owned());
                }
                state.pending.push(PendingRecord {
                    pending_at: fields[0].parse().map_err(|_| "invalid pending timestamp")?,
                    event: Event {
                        at: fields[1].parse().map_err(|_| "invalid event timestamp")?,
                        local_date: parse_date(fields[2])?,
                        prayer: parse_prayer(fields[3])?,
                        kind: parse_kind(fields[4])?,
                        config_id: u64::from_str_radix(fields[5], 16).map_err(|_| "invalid schedule identity")?,
                        id: fields[6].to_owned(),
                    },
                });
            }
        }
        if !matches!(version, Some(1 | STATE_VERSION)) {
            return Err("unsupported delivery-state version".to_owned());
        }
        if state.delivered.len() > MAX_RECORDS {
            state.delivered.drain(..state.delivered.len() - MAX_RECORDS);
        }
        Ok(state)
    }

    /// Move a pending event to the durable acknowledged set. This is called
    /// only after the toast completes its first rendered frame.
    pub fn acknowledge(&mut self, id: &str, now: i64) -> bool {
        self.finish_pending(id, now)
    }

    /// Finalize a queued event that reached its recovery deadline unseen.
    pub fn expire(&mut self, id: &str, now: i64) -> bool {
        self.finish_pending(id, now)
    }

    fn finish_pending(&mut self, id: &str, now: i64) -> bool {
        let Some(index) = self.pending.iter().position(|record| record.event.id == id) else {
            return false;
        };
        self.pending.remove(index);
        if !self.delivered.iter().any(|record| record.id == id) {
            self.delivered.push(DeliveryRecord {
                id: id.to_owned(),
                delivered_at: now,
            });
        }
        prune(self, now);
        true
    }
}

fn kind_key(kind: EventKind) -> String {
    match kind {
        EventKind::OnTime => "on-time".to_owned(),
        EventKind::PreReminder { minutes } => format!("pre-{minutes}"),
    }
}

fn parse_kind(value: &str) -> Result<EventKind, String> {
    if value == "on-time" {
        Ok(EventKind::OnTime)
    } else if let Some(minutes) = value.strip_prefix("pre-") {
        Ok(EventKind::PreReminder {
            minutes: minutes.parse().map_err(|_| "invalid pre-reminder minutes")?,
        })
    } else {
        Err("invalid event kind".to_owned())
    }
}

fn parse_prayer(value: &str) -> Result<Prayer, String> {
    DAILY_PRAYERS
        .into_iter()
        .find(|prayer| prayer.key() == value)
        .ok_or_else(|| "invalid prayer identity".to_owned())
}

fn parse_date(value: &str) -> Result<Date, String> {
    let mut parts = value.split('-');
    let date = Date {
        year: parts.next().ok_or("missing year")?.parse().map_err(|_| "invalid year")?,
        month: parts.next().ok_or("missing month")?.parse().map_err(|_| "invalid month")?,
        day: parts.next().ok_or("missing day")?.parse().map_err(|_| "invalid day")?,
    };
    if parts.next().is_some() {
        return Err("invalid local prayer date".to_owned());
    }
    Ok(date)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryMode {
    OnTime,
    QuietCatchUp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub event: Event,
    pub mode: DeliveryMode,
    pub lateness_seconds: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct DeliveryPolicy {
    pub on_time_grace_seconds: i64,
    pub recovery_window_seconds: i64,
}

impl Default for DeliveryPolicy {
    fn default() -> Self {
        Self {
            on_time_grace_seconds: 120,
            recovery_window_seconds: 15 * 60,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Evaluation {
    pub next_state: DeliveryState,
    pub deliveries: Vec<Delivery>,
    /// True even if every crossed event was too old. Persisting this advances
    /// the checkpoint and ensures an expired event stays expired after restart.
    pub crossed_events: bool,
}

impl Evaluation {
    /// Persistence is deliberately completed before any delivery is returned.
    pub fn commit_with<F>(&self, save: F) -> Result<Vec<Delivery>, String>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        save(&self.next_state.encode())?;
        Ok(self.deliveries.clone())
    }
}

pub fn evaluate(state: &DeliveryState, events: &[Event], now: i64, policy: DeliveryPolicy) -> Evaluation {
    let mut next = state.clone();
    let first_run = state.last_check.is_none();
    let last_check = state.last_check.unwrap_or(now);
    let clock_moved_back = now < last_check;

    let delivered: HashSet<&str> = state.delivered.iter().map(|record| record.id.as_str()).collect();
    let pending: HashSet<&str> = state.pending.iter().map(|record| record.event.id.as_str()).collect();
    let mut crossed: Vec<&Event> = events
        .iter()
        .filter(|event| {
            !first_run
                && !clock_moved_back
                && event.at > last_check
                && event.at <= now
                && !delivered.contains(event.id.as_str())
                && !pending.contains(event.id.as_str())
        })
        .collect();
    crossed.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));

    // If recovery crosses both a pre-reminder and its on-time event, the
    // on-time event supersedes the stale pre-reminder.
    let on_time: HashSet<(Date, Prayer, u64)> = crossed
        .iter()
        .copied()
        .chain(state.pending.iter().map(|record| &record.event))
        .filter(|event| event.kind == EventKind::OnTime)
        .map(|event| (event.local_date, event.prayer, event.config_id))
        .collect();
    let mut changed = false;
    let mut kept_pending = Vec::new();
    for record in next.pending.drain(..) {
        let event = &record.event;
        let superseded =
            matches!(event.kind, EventKind::PreReminder { .. }) && on_time.contains(&(event.local_date, event.prayer, event.config_id));
        if superseded || now - event.at > policy.recovery_window_seconds {
            next.delivered.push(DeliveryRecord {
                id: event.id.clone(),
                delivered_at: now,
            });
            changed = true;
        } else {
            kept_pending.push(record);
        }
    }
    next.pending = kept_pending;

    for event in &crossed {
        let superseded =
            matches!(event.kind, EventKind::PreReminder { .. }) && on_time.contains(&(event.local_date, event.prayer, event.config_id));
        let lateness = now - event.at;
        if superseded || lateness > policy.recovery_window_seconds {
            next.delivered.push(DeliveryRecord {
                id: event.id.clone(),
                delivered_at: now,
            });
            continue;
        }
        next.pending.push(PendingRecord {
            event: (*event).clone(),
            pending_at: now,
        });
        changed = true;
    }

    let mut deliveries: Vec<Delivery> = next
        .pending
        .iter()
        .filter(|record| record.event.at <= now && now - record.event.at <= policy.recovery_window_seconds)
        .map(|record| {
            let lateness_seconds = now - record.event.at;
            Delivery {
                event: record.event.clone(),
                mode: if lateness_seconds <= policy.on_time_grace_seconds {
                    DeliveryMode::OnTime
                } else {
                    DeliveryMode::QuietCatchUp
                },
                lateness_seconds,
            }
        })
        .collect();
    deliveries.sort_by(|a, b| (a.event.at, &a.event.id).cmp(&(b.event.at, &b.event.id)));
    next.last_check = Some(now);
    prune(&mut next, now);
    Evaluation {
        next_state: next,
        deliveries,
        crossed_events: changed || !crossed.is_empty() || first_run || clock_moved_back,
    }
}

fn prune(state: &mut DeliveryState, now: i64) {
    state
        .delivered
        .retain(|record| now - record.delivered_at <= RECORD_RETENTION_SECONDS);
    if state.delivered.len() > MAX_RECORDS {
        state.delivered.drain(..state.delivered.len() - MAX_RECORDS);
    }
    if state.pending.len() > MAX_RECORDS {
        state.pending.drain(..state.pending.len() - MAX_RECORDS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(at: i64, prayer: Prayer, kind: EventKind) -> Event {
        Event {
            id: event_id(
                Date {
                    year: 2026,
                    month: 1,
                    day: 2,
                },
                prayer,
                kind,
                7,
            ),
            local_date: Date {
                year: 2026,
                month: 1,
                day: 2,
            },
            prayer,
            kind,
            at,
            config_id: 7,
        }
    }

    fn checked(at: i64) -> DeliveryState {
        DeliveryState {
            last_check: Some(at),
            delivered: Vec::new(),
            pending: Vec::new(),
        }
    }

    fn config() -> ScheduleConfig {
        ScheduleConfig {
            coordinates: Coordinates {
                latitude: 51.5074,
                longitude: -0.1278,
            },
            timezone: "Europe/London".to_owned(),
            method: CalculationMethod::MuslimWorldLeague,
            asr_rule: AsrRule::Standard,
            minute_offsets: [0; 6],
            enabled: [true; 6],
            pre_reminder_minutes: 10,
        }
    }

    #[test]
    fn normal_on_time_prayer() {
        let result = evaluate(
            &checked(999),
            &[event(1000, Prayer::Fajr, EventKind::OnTime)],
            1000,
            DeliveryPolicy::default(),
        );
        assert_eq!(result.deliveries[0].mode, DeliveryMode::OnTime);
    }

    #[test]
    fn pre_reminder_and_on_time_are_distinct() {
        let pre = event(1000, Prayer::Fajr, EventKind::PreReminder { minutes: 10 });
        let on = event(1600, Prayer::Fajr, EventKind::OnTime);
        let first = evaluate(&checked(999), &[pre.clone(), on.clone()], 1000, DeliveryPolicy::default());
        let second = evaluate(&first.next_state, &[pre, on], 1600, DeliveryPolicy::default());
        assert_eq!(first.deliveries[0].event.kind, EventKind::PreReminder { minutes: 10 });
        assert_eq!(second.deliveries[0].event.kind, EventKind::OnTime);
    }

    #[test]
    fn five_minutes_late_is_quiet_catch_up() {
        let result = evaluate(
            &checked(999),
            &[event(1000, Prayer::Dhuhr, EventKind::OnTime)],
            1300,
            DeliveryPolicy::default(),
        );
        assert_eq!(result.deliveries[0].mode, DeliveryMode::QuietCatchUp);
    }

    #[test]
    fn forty_five_minutes_late_is_not_delivered() {
        let result = evaluate(
            &checked(999),
            &[event(1000, Prayer::Asr, EventKind::OnTime)],
            3700,
            DeliveryPolicy::default(),
        );
        assert!(result.deliveries.is_empty());
        assert!(result.crossed_events);
    }

    #[test]
    fn restart_after_acknowledged_delivery_does_not_duplicate() {
        let prayer = event(1000, Prayer::Maghrib, EventKind::OnTime);
        let first = evaluate(&checked(999), &[prayer.clone()], 1000, DeliveryPolicy::default());
        let mut acknowledged = first.next_state;
        assert!(acknowledged.acknowledge(&prayer.id, 1000));
        let restored = DeliveryState::decode(&acknowledged.encode()).unwrap();
        let second = evaluate(&restored, &[prayer], 1001, DeliveryPolicy::default());
        assert!(second.deliveries.is_empty());
    }

    #[test]
    fn crash_after_pending_persisted_retries_after_restart() {
        let prayer = event(1000, Prayer::Maghrib, EventKind::OnTime);
        let first = evaluate(&checked(999), &[prayer.clone()], 1000, DeliveryPolicy::default());
        assert_eq!(first.next_state.pending.len(), 1);
        let restored = DeliveryState::decode(&first.next_state.encode()).unwrap();
        let recovered = evaluate(&restored, &[prayer], 1001, DeliveryPolicy::default());
        assert_eq!(recovered.deliveries.len(), 1);
        assert_eq!(recovered.next_state.pending.len(), 1);
    }

    #[test]
    fn clock_moving_back_resets_checkpoint_without_delivery() {
        let prayer = event(1500, Prayer::Isha, EventKind::OnTime);
        let delivered = evaluate(&checked(1499), &[prayer.clone()], 1500, DeliveryPolicy::default());
        let mut acknowledged = delivered.next_state;
        assert!(acknowledged.acknowledge(&prayer.id, 1500));
        let backwards = evaluate(&acknowledged, &[prayer.clone()], 1000, DeliveryPolicy::default());
        assert!(backwards.deliveries.is_empty());
        assert_eq!(backwards.next_state.last_check, Some(1000));
        let forwards = evaluate(&backwards.next_state, &[prayer], 1500, DeliveryPolicy::default());
        assert!(forwards.deliveries.is_empty());
    }

    #[test]
    fn clock_jump_forward_uses_recovery_policy() {
        let result = evaluate(
            &checked(999),
            &[event(1000, Prayer::Isha, EventKind::OnTime)],
            1300,
            DeliveryPolicy::default(),
        );
        assert_eq!(result.deliveries[0].mode, DeliveryMode::QuietCatchUp);
    }

    #[test]
    fn midnight_window_contains_tomorrows_calculated_fajr() {
        let now = "2026-01-01T23:58:00Z".parse::<jiff::Timestamp>().unwrap().as_second();
        let events = build_window(&config(), now, 900).unwrap();
        assert!(events.iter().any(|event| event.local_date
            == Date {
                year: 2026,
                month: 1,
                day: 2
            }
            && event.prayer == Prayer::Fajr));
    }

    #[test]
    fn uk_dst_dates_are_absolute_and_use_date_specific_offsets() {
        let dates = [
            Date {
                year: 2026,
                month: 3,
                day: 28,
            },
            Date {
                year: 2026,
                month: 3,
                day: 29,
            },
        ];
        let events = build_for_dates(&config(), &dates).unwrap();
        let dhuhr: Vec<_> = events
            .iter()
            .filter(|event| event.prayer == Prayer::Dhuhr && event.kind == EventKind::OnTime)
            .collect();
        assert_eq!(dhuhr.len(), 2);
        let elapsed = dhuhr[1].at - dhuhr[0].at;
        assert!((85_000..87_000).contains(&elapsed), "elapsed={elapsed}");
        let before = timezone::local_at(dhuhr[0].at as f64, "Europe/London").unwrap();
        let after = timezone::local_at(dhuhr[1].at as f64, "Europe/London").unwrap();
        let wall_clock_change = i64::from(after.hour * 60 + after.minute) - i64::from(before.hour * 60 + before.minute);
        assert!((50..70).contains(&wall_clock_change), "wall-clock change={wall_clock_change}");
    }

    #[test]
    fn selected_city_zone_is_independent_of_pc_zone() {
        // At this instant it is already 1 January in London (the PC-zone
        // example), but still 31 December in the selected city. Only the
        // selected city's IANA zone determines the schedule's local date.
        let now = "2026-01-01T02:00:00Z".parse::<jiff::Timestamp>().unwrap().as_second();
        let mut selected_city = config();
        selected_city.coordinates = Coordinates {
            latitude: 43.6532,
            longitude: -79.3832,
        };
        selected_city.timezone = "America/Toronto".to_owned();
        let events = build_window(&selected_city, now, 900).unwrap();
        assert!(events.iter().any(|event| event.local_date
            == Date {
                year: 2025,
                month: 12,
                day: 31
            }));
    }

    #[test]
    fn method_or_location_change_changes_identity() {
        let original = config();
        let mut changed = config();
        changed.method = CalculationMethod::Karachi;
        assert_ne!(original.identity(), changed.identity());
        changed = config();
        changed.coordinates.latitude += 1.0;
        assert_ne!(original.identity(), changed.identity());
    }

    #[test]
    fn disabled_prayer_is_absent() {
        let mut settings = config();
        settings.enabled[3] = false;
        let events = build_for_dates(
            &settings,
            &[Date {
                year: 2026,
                month: 1,
                day: 2,
            }],
        )
        .unwrap();
        assert!(!events.iter().any(|event| event.prayer == Prayer::Asr));
    }

    #[test]
    fn overdue_events_are_deterministic_and_stale_pre_is_superseded() {
        let pre = event(1000, Prayer::Fajr, EventKind::PreReminder { minutes: 10 });
        let on = event(1100, Prayer::Fajr, EventKind::OnTime);
        let dhuhr = event(1200, Prayer::Dhuhr, EventKind::OnTime);
        let result = evaluate(&checked(999), &[dhuhr, on, pre], 1300, DeliveryPolicy::default());
        assert_eq!(result.deliveries.len(), 2);
        assert_eq!(result.deliveries[0].event.prayer, Prayer::Fajr);
        assert_eq!(result.deliveries[1].event.prayer, Prayer::Dhuhr);
    }

    #[test]
    fn sunrise_is_informational_not_a_salah_event() {
        let events = build_for_dates(
            &config(),
            &[Date {
                year: 2026,
                month: 1,
                day: 2,
            }],
        )
        .unwrap();
        assert_eq!(events.len(), 10);
        assert!(!events.iter().any(|event| event.id.contains("sunrise")));
    }

    #[test]
    fn persistence_failure_keeps_delivery_available_for_fallback_and_retry() {
        let state = checked(999);
        let prayer = event(1000, Prayer::Fajr, EventKind::OnTime);
        let result = evaluate(&state, &[prayer.clone()], 1000, DeliveryPolicy::default());
        assert!(result.commit_with(|_| Err("disk full".to_owned())).is_err());
        assert_eq!(result.deliveries.len(), 1);
        assert!(state.pending.is_empty());
        let retry = evaluate(&state, &[prayer], 1000, DeliveryPolicy::default());
        assert_eq!(retry.deliveries.len(), 1);
    }

    #[test]
    fn multiple_evaluations_keep_only_one_pending_record() {
        let prayer = event(1000, Prayer::Fajr, EventKind::OnTime);
        let first = evaluate(&checked(999), &[prayer.clone()], 1000, DeliveryPolicy::default());
        let second = evaluate(&first.next_state, &[prayer], 1001, DeliveryPolicy::default());
        assert_eq!(first.next_state.pending.len(), 1);
        assert_eq!(second.next_state.pending.len(), 1);
        assert_eq!(second.deliveries.len(), 1);
    }

    #[test]
    fn pending_event_expires_after_fullscreen_delay() {
        let prayer = event(1000, Prayer::Fajr, EventKind::OnTime);
        let due = evaluate(&checked(999), &[prayer.clone()], 1000, DeliveryPolicy::default());
        let late = evaluate(&due.next_state, &[prayer], 1901, DeliveryPolicy::default());
        assert!(late.deliveries.is_empty());
        assert!(late.next_state.pending.is_empty());
        assert_eq!(late.next_state.delivered.len(), 1);
    }

    #[test]
    fn first_run_does_not_replay_history() {
        let result = evaluate(
            &DeliveryState::default(),
            &[event(1000, Prayer::Fajr, EventKind::OnTime)],
            1100,
            DeliveryPolicy::default(),
        );
        assert!(result.deliveries.is_empty());
        assert_eq!(result.next_state.last_check, Some(1100));
    }
}
