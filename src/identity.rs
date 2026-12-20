//! Waqt-owned Windows identity and small runtime policies.

use std::path::{Path, PathBuf};

pub const DISPLAY_NAME: &str = "Waqt";
pub const DATA_DIR_NAME: &str = "Waqt";
pub const DATA_OVERRIDE_ENV: &str = "WAQT_DATA_DIR";
/// Window class of the notch, also how other copies find a running one.
pub const NOTCH_CLASS: &str = "WaqtNotch";
/// Named mutex held while Waqt runs (the installer waits on it too).
pub const SINGLE_INSTANCE_MUTEX: &str = "Local\\Waqt.SingleInstance";
/// GitHub repository releases are published to.
pub const REPOSITORY: &str = "adamlvlo/waqt";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn data_dir(appdata: &Path, override_dir: Option<&str>) -> PathBuf {
    match override_dir.filter(|value| !value.trim().is_empty()) {
        Some(path) => PathBuf::from(path),
        None => appdata.join(DATA_DIR_NAME),
    }
}

pub fn accepts_background_output(panel_enabled: bool, background_service: bool) -> bool {
    panel_enabled || background_service
}

pub fn should_show_window(interactive: bool, fullscreen: bool, notch_enabled: bool, expanded: bool, notification_active: bool) -> bool {
    interactive && !fullscreen && (notch_enabled || expanded || notification_active)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_lives_in_the_waqt_folder() {
        let appdata = Path::new(r"C:\Users\Example\AppData\Roaming");
        assert_eq!(data_dir(appdata, None), appdata.join("Waqt"));
    }

    #[test]
    fn isolated_override_replaces_the_data_folder() {
        let appdata = Path::new(r"C:\real-appdata");
        assert_eq!(data_dir(appdata, Some(r"C:\temp\waqt-test")), PathBuf::from(r"C:\temp\waqt-test"));
        assert_eq!(data_dir(appdata, Some("  ")), appdata.join("Waqt"));
    }

    #[test]
    fn background_service_output_survives_hidden_panel() {
        assert!(accepts_background_output(false, true));
        assert!(!accepts_background_output(false, false));
    }

    #[test]
    fn tray_mode_hides_idle_notch_but_still_shows_ui_and_notifications() {
        assert!(!should_show_window(true, false, false, false, false));
        assert!(should_show_window(true, false, false, true, false));
        assert!(should_show_window(true, false, false, false, true));
        assert!(!should_show_window(true, true, false, false, true));
    }

    #[test]
    fn resting_notch_is_independent_of_notification_activity() {
        assert!(should_show_window(true, false, true, false, false));
        assert!(should_show_window(true, false, true, false, true));
        assert!(!should_show_window(true, false, false, false, false));
    }
}
