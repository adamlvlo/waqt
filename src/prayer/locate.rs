//! "Use my current location": one position from Windows, asked for only
//! when the person presses the button.
//!
//! Windows decides how it finds the position (and may ask Microsoft's
//! location service); Waqt keeps only the city it maps to. The request runs
//! on its own thread because Windows can take several seconds to answer.

use std::sync::Mutex;

use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Located {
    At {
        latitude: f64,
        longitude: f64,
    },
    /// Location is switched off for this PC or for desktop apps.
    Denied,
    /// Windows could not work out a position.
    Unavailable,
}

/// The latest answer and the request it belongs to.
static ANSWER: Mutex<Option<(u64, Located)>> = Mutex::new(None);

/// Ask Windows where this PC is. When it answers, `msg` is posted to
/// `hwnd`; read the answer with `take(request)`.
pub fn request(request: u64, hwnd: HWND, msg: u32) {
    let target = hwnd.0 as isize;
    std::thread::spawn(move || {
        let found = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            ask()
        };
        if let Ok(mut answer) = ANSWER.lock() {
            *answer = Some((request, found));
        }
        unsafe {
            let _ = PostMessageW(HWND(target as _), msg, WPARAM(request as usize), LPARAM(0));
        }
    });
}

fn ask() -> Located {
    let allowed = Geolocator::RequestAccessAsync().and_then(|op| op.get());
    match allowed {
        Ok(status) if status == GeolocationAccessStatus::Allowed => {}
        Ok(_) => return Located::Denied,
        Err(_) => return Located::Unavailable,
    }
    let position = Geolocator::new()
        .and_then(|g| g.GetGeopositionAsync())
        .and_then(|op| op.get())
        .and_then(|p| p.Coordinate())
        .and_then(|c| c.Point())
        .and_then(|p| p.Position());
    match position {
        Ok(p) if super::onboarding::valid_coordinates(p.Latitude, p.Longitude) => Located::At {
            latitude: p.Latitude,
            longitude: p.Longitude,
        },
        _ => Located::Unavailable,
    }
}

/// The answer to `request`, if it has arrived. Older answers are dropped.
pub fn take(request: u64) -> Option<Located> {
    let mut answer = ANSWER.lock().ok()?;
    match *answer {
        Some((id, found)) if id == request => {
            *answer = None;
            Some(found)
        }
        _ => None,
    }
}
