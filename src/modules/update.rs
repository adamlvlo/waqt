//! Update check: once a day (when allowed in Settings > General) ask
//! GitHub whether Waqt's repository has a newer release, and say so on the
//! notch. Nothing is downloaded: the toast opens the release page.

use std::sync::{Arc, Mutex};

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL};

use crate::gfx::{col, glyph};
use crate::identity::{REPOSITORY, VERSION};
use crate::modules::{Ctx, Module, Rel, Toast};

pub const A_CHECK_NOW: u32 = 1;
const A_OPEN: u32 = 2;
const DAY: i64 = 86_400;
const LAST_CHECK: &str = "update_last_check";

#[derive(Clone, Debug, PartialEq)]
enum Outcome {
    UpToDate,
    Newer { version: String, page: String },
    Failed(String),
}

/// "v1.2.3" or "1.2" as numbers; anything after a '-' is ignored.
fn version_parts(text: &str) -> Option<Vec<u64>> {
    let core = text.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    core.split('.').map(|p| p.parse().ok()).collect()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    match (version_parts(candidate), version_parts(current)) {
        (Some(mut a), Some(mut b)) => {
            let n = a.len().max(b.len());
            a.resize(n, 0);
            b.resize(n, 0);
            a > b
        }
        _ => false,
    }
}

/// Read GitHub's "latest release" answer.
fn outcome_from(status: u32, body: &[u8]) -> Outcome {
    match status {
        200 => {
            let json: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
            let tag = json.get("tag_name").and_then(|v| v.as_str()).unwrap_or_default();
            let page = json.get("html_url").and_then(|v| v.as_str()).unwrap_or_default();
            if is_newer(tag, VERSION) {
                Outcome::Newer { version: tag.trim_start_matches(['v', 'V']).to_owned(), page: page.to_owned() }
            } else {
                Outcome::UpToDate
            }
        }
        // A repository with no public release (or a private one) answers 404.
        404 => Outcome::Failed("No public release to compare with yet".into()),
        403 | 429 => Outcome::Failed("GitHub asked to try later".into()),
        other => Outcome::Failed(format!("GitHub answered {other}")),
    }
}

fn check() -> Outcome {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    match crate::http::get(&url, &["Accept: application/vnd.github+json"], 10_000) {
        Ok(reply) => outcome_from(reply.status, &reply.body),
        Err(_) => Outcome::Failed("Could not reach GitHub".into()),
    }
}

pub struct Updates {
    hwnd: isize,
    /// Result of a check still to be shown, filled by the worker.
    result: Arc<Mutex<Option<Outcome>>>,
    running: bool,
    last: Option<Outcome>,
    /// Asked for from Settings or the tray: report even "up to date".
    asked: bool,
}

impl Updates {
    pub fn new(hwnd: HWND) -> Updates {
        Updates { hwnd: hwnd.0 as isize, result: Arc::new(Mutex::new(None)), running: false, last: None, asked: false }
    }

    /// One line for Settings > General.
    pub fn status(&self) -> String {
        match (&self.last, self.running) {
            (_, true) => "Checking\u{2026}".into(),
            (Some(Outcome::UpToDate), _) => format!("Waqt {VERSION} is the newest"),
            (Some(Outcome::Newer { version, .. }), _) => format!("Waqt {version} is out"),
            (Some(Outcome::Failed(why)), _) => why.clone(),
            (None, _) => String::new(),
        }
    }

    fn start(&mut self) {
        if self.running {
            return;
        }
        self.running = true;
        let (result, hwnd) = (self.result.clone(), self.hwnd);
        let _ = std::thread::Builder::new().name("update-check".into()).spawn(move || {
            let outcome = check();
            if let Ok(mut slot) = result.lock() {
                *slot = Some(outcome);
            }
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut _), crate::app::WM_APP_WAKE, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn release_page(&self) -> String {
        match &self.last {
            Some(Outcome::Newer { page, .. }) if page.starts_with("https://github.com/") => page.clone(),
            _ => format!("https://github.com/{REPOSITORY}/releases"),
        }
    }
}

impl Module for Updates {
    fn title(&self) -> &'static str {
        "Updates"
    }

    fn has_tab(&self) -> bool {
        false
    }

    fn background_service(&self) -> bool {
        true
    }

    fn as_updates(&mut self) -> Option<&mut Updates> {
        Some(self)
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        let finished = self.result.lock().ok().and_then(|mut slot| slot.take());
        if let Some(outcome) = finished {
            self.running = false;
            let asked = std::mem::take(&mut self.asked);
            match &outcome {
                Outcome::Newer { version, .. } => {
                    ctx.toast(Toast::new("update", glyph::DOWNLOAD, col::ACCENT, format!("Waqt {version} is out"), format!("You have {VERSION}")).action("See what's new", A_OPEN).secs(10.0));
                }
                Outcome::UpToDate if asked => ctx.toast(Toast::new("update", glyph::CHECK, col::ACCENT, "Waqt is up to date", format!("Version {VERSION}"))),
                Outcome::Failed(why) if asked => ctx.toast(Toast::new("update", glyph::DOWNLOAD, col::YELLOW, "Couldn't check for updates", why.clone())),
                _ => {}
            }
            self.last = Some(outcome);
            return;
        }
        let now = ctx.now.unix as i64;
        let last = ctx.settings.extra.get(LAST_CHECK).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        if ctx.settings.update_check && !self.running && now - last >= DAY {
            ctx.settings.extra.insert(LAST_CHECK.into(), now.to_string());
            ctx.settings.save();
            self.start();
        }
    }

    fn action(&mut self, id: u32, _rel: Rel, _ctx: &mut Ctx) {
        match id {
            A_CHECK_NOW => {
                self.asked = true;
                self.start();
            }
            A_OPEN => {
                let page = HSTRING::from(self.release_page());
                unsafe {
                    ShellExecuteW(None, w!("open"), &page, None, None, SW_SHOWNORMAL);
                }
            }
            _ => {}
        }
    }

    fn debug_state(&self) -> String {
        format!("version {VERSION}, repository {REPOSITORY}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("v0.2.0", "0.1.21"));
        assert!(is_newer("0.1.22", "0.1.21"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.1.21", "0.1.21"));
        assert!(!is_newer("0.1.3", "0.1.21"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert!(!is_newer("v0.1.21-beta", "0.1.21"));
    }

    #[test]
    fn release_answers_become_outcomes() {
        let newer = br#"{"tag_name":"v99.0.0","html_url":"https://github.com/adamlvlo/waqt/releases/tag/v99.0.0"}"#;
        assert!(matches!(outcome_from(200, newer), Outcome::Newer { ref version, .. } if version == "99.0.0"));
        let same = format!(r#"{{"tag_name":"v{VERSION}"}}"#);
        assert_eq!(outcome_from(200, same.as_bytes()), Outcome::UpToDate);
        assert!(matches!(outcome_from(404, b""), Outcome::Failed(_)));
    }
}
