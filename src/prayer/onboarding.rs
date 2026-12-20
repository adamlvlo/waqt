//! Pure first-launch setup state and recoverable final persistence.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::json;

use super::calc::CalculationMethod;
use super::cities;
use super::timezone;
use crate::store::{self, Sound};

pub const SETUP_VERSION: u32 = 1;
pub const SETUP_KEY: &str = "waqt_setup_version";
const JOURNAL: &str = "waqt-setup-commit.json";

#[derive(Clone, Debug, PartialEq)]
pub enum DraftLocation {
    City(u32),
    Manual { latitude: f64, longitude: f64, timezone: String },
}

impl DraftLocation {
    pub fn details(&self) -> Option<(String, f64, f64, String)> {
        match self {
            Self::City(id) => {
                let city = cities::by_id(*id)?;
                Some((city.label(), city.latitude, city.longitude, city.timezone.to_owned()))
            }
            Self::Manual {
                latitude,
                longitude,
                timezone,
            } if valid_coordinates(*latitude, *longitude) && timezone::valid_name(timezone) => {
                Some(("Manual location".to_owned(), *latitude, *longitude, timezone.clone()))
            }
            Self::Manual { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub step: u8,
    pub location: Option<DraftLocation>,
    pub method: CalculationMethod,
    pub hanafi: bool,
    pub offsets: [i32; 6],
    pub reminders: [bool; 6],
    pub before: u32,
    pub sound: Sound,
}

impl Draft {
    pub fn fresh(sound: Sound) -> Self {
        Self {
            step: 0,
            location: None,
            method: CalculationMethod::MoonsightingCommittee,
            hanafi: true,
            offsets: [0; 6],
            reminders: [false; 6],
            before: 0,
            sound,
        }
    }

    pub fn location_valid(&self) -> bool {
        self.location.as_ref().and_then(DraftLocation::details).is_some()
    }

    pub fn next(&mut self) -> bool {
        if self.step == 0 && !self.location_valid() {
            return false;
        }
        self.step = (self.step + 1).min(2);
        true
    }

    pub fn back(&mut self) {
        self.step = self.step.saturating_sub(1);
    }
}

pub fn valid_coordinates(latitude: f64, longitude: f64) -> bool {
    latitude.is_finite() && longitude.is_finite() && (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude)
}

/// Existing users are recognized by a valid saved location and calculation
/// method, even when the new setup marker does not exist.
pub fn has_valid_existing_settings(kv: &BTreeMap<String, String>) -> bool {
    let method_valid = kv
        .get("method")
        .is_some_and(|method| ["moonsighting", "karachi", "mwl", "isna", "egypt", "makkah"].contains(&method.as_str()));
    let city_valid = kv
        .get("city_id")
        .and_then(|value| value.parse().ok())
        .and_then(cities::by_id)
        .is_some()
        || kv.get("city").is_some_and(|city| city != "custom" && !city.trim().is_empty());
    let manual_valid = kv
        .get("lat")
        .and_then(|value| value.parse::<f64>().ok())
        .zip(kv.get("lon").and_then(|value| value.parse::<f64>().ok()))
        .is_some_and(|(lat, lon)| valid_coordinates(lat, lon))
        && kv
            .get("timezone")
            .is_some_and(|zone| zone == "system" || timezone::valid_name(zone));
    method_valid && (city_valid || manual_valid)
}

pub fn should_start(raw_prayer_settings: &str, safe_preview: bool, pending_commit: bool) -> bool {
    if safe_preview || pending_commit {
        return true;
    }
    let kv = store::parse_kv(raw_prayer_settings);
    if kv
        .get(SETUP_KEY)
        .and_then(|value| value.parse::<u32>().ok())
        .is_some_and(|version| version >= SETUP_VERSION)
    {
        return false;
    }
    if has_valid_existing_settings(&kv) {
        return false;
    }
    // A non-empty but unrecognized file may still belong to a development
    // build. Protect it rather than treating a missing marker as permission
    // to replace it.
    raw_prayer_settings.trim().is_empty()
}

pub fn safe_preview_requested() -> bool {
    std::env::var("WAQT_PREVIEW_ONBOARDING").is_ok_and(|value| value == "1")
        && std::env::var("WAQT_DATA_DIR").is_ok_and(|value| !value.trim().is_empty())
}

pub fn commit(settings_text: &str, prayer_text: &str) -> Result<(), String> {
    commit_to_dir(&store::dir(), settings_text, prayer_text)
}

pub fn commit_to_dir(dir: &Path, settings_text: &str, prayer_text: &str) -> Result<(), String> {
    let journal = json!({
        "version": SETUP_VERSION,
        "settings": settings_text,
        "prayer": prayer_text,
    })
    .to_string();
    store::write_path_checked(&dir.join(JOURNAL), &journal).map_err(|error| format!("Could not prepare setup: {error}"))?;
    replay_in_dir(dir)
}

pub fn recover_pending() -> Result<(), String> {
    replay_in_dir(&store::dir())
}

pub fn has_pending_transaction() -> bool {
    store::dir().join(JOURNAL).exists()
}

fn replay_in_dir(dir: &Path) -> Result<(), String> {
    let path = dir.join(JOURNAL);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("Could not read unfinished setup: {error}")),
    };
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|error| format!("Invalid setup recovery file: {error}"))?;
    if value.get("version").and_then(|value| value.as_u64()) != Some(u64::from(SETUP_VERSION)) {
        return Err("Unsupported setup recovery version".to_owned());
    }
    let settings = value
        .get("settings")
        .and_then(|value| value.as_str())
        .ok_or("Setup recovery is missing settings")?;
    let prayer = value
        .get("prayer")
        .and_then(|value| value.as_str())
        .ok_or("Setup recovery is missing prayer settings")?;
    store::write_path_checked(&dir.join("settings.txt"), settings)
        .map_err(|error| format!("Could not save notification sound: {error}"))?;
    store::write_path_checked(&dir.join("prayer.txt"), prayer).map_err(|error| format!("Could not save prayer setup: {error}"))?;
    fs::remove_file(path).map_err(|error| format!("Setup was saved but cleanup failed: {error}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("waqt-onboarding-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn fresh_install_starts_but_missing_marker_alone_does_not() {
        assert!(should_start("", false, false));
        let existing = "city=Dhaka\nmethod=karachi\nlat=23.8103\nlon=90.4125\ntimezone=Asia/Dhaka\n";
        assert!(!should_start(existing, false, false));
        assert!(has_valid_existing_settings(&store::parse_kv(existing)));
    }

    #[test]
    fn completed_setup_does_not_repeat() {
        assert!(!should_start("waqt_setup_version=1\n", false, false));
    }

    #[test]
    fn pending_commit_reopens_setup_even_for_an_existing_user() {
        let existing = "city=Dhaka\nmethod=karachi\n";
        assert!(should_start(existing, false, true));
    }

    #[test]
    fn invalid_location_blocks_continue() {
        let mut draft = Draft::fresh(Sound::Chime);
        assert!(!draft.next());
        assert_eq!(draft.step, 0);
    }

    #[test]
    fn city_and_manual_locations_validate() {
        let mut draft = Draft::fresh(Sound::Chime);
        draft.location = Some(DraftLocation::City(2_643_743));
        assert!(draft.location_valid());
        draft.location = Some(DraftLocation::Manual {
            latitude: 51.5,
            longitude: -0.1,
            timezone: "Europe/London".to_owned(),
        });
        assert!(draft.location_valid());
        draft.location = Some(DraftLocation::Manual {
            latitude: 100.0,
            longitude: 0.0,
            timezone: "Europe/London".to_owned(),
        });
        assert!(!draft.location_valid());
    }

    #[test]
    fn back_navigation_keeps_draft_choices() {
        let mut draft = Draft::fresh(Sound::Bell);
        draft.location = Some(DraftLocation::City(2_643_743));
        draft.method = CalculationMethod::Egypt;
        assert!(draft.next());
        draft.back();
        assert_eq!(draft.method, CalculationMethod::Egypt);
        assert_eq!(draft.sound, Sound::Bell);
    }

    #[test]
    fn transaction_commits_both_files_and_clears_journal() {
        let dir = temp_dir("commit");
        commit_to_dir(&dir, "sound=bell\n", "waqt_setup_version=1\n").unwrap();
        assert_eq!(fs::read_to_string(dir.join("settings.txt")).unwrap(), "sound=bell\n");
        assert_eq!(fs::read_to_string(dir.join("prayer.txt")).unwrap(), "waqt_setup_version=1\n");
        assert!(!dir.join(JOURNAL).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unfinished_transaction_is_recoverable_without_partial_draft_files() {
        let dir = temp_dir("recover");
        let journal = json!({ "version": 1, "settings": "sound=pop\n", "prayer": "waqt_setup_version=1\n" }).to_string();
        store::write_path_checked(&dir.join(JOURNAL), &journal).unwrap();
        replay_in_dir(&dir).unwrap();
        assert!(fs::read_to_string(dir.join("settings.txt")).unwrap().contains("sound=pop"));
        assert!(fs::read_to_string(dir.join("prayer.txt")).unwrap().contains(SETUP_KEY));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_transaction_does_not_claim_completion() {
        let dir = temp_dir("failure");
        fs::create_dir(dir.join("settings.txt")).unwrap();
        assert!(commit_to_dir(&dir, "sound=bell\n", "waqt_setup_version=1\n").is_err());
        assert!(!dir.join("prayer.txt").exists());
        assert!(dir.join(JOURNAL).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn abandoned_draft_does_not_write_partial_choices() {
        let dir = temp_dir("abandoned-draft");
        let mut draft = Draft::fresh(Sound::Chime);
        draft.location = Some(DraftLocation::City(2_643_743));
        draft.reminders[0] = true;
        drop(draft);

        assert!(!dir.join("settings.txt").exists());
        assert!(!dir.join("prayer.txt").exists());
        assert!(!dir.join(JOURNAL).exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
