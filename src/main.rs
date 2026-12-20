#![windows_subsystem = "windows"]
// Drawing helpers and builder options exist for panels to use as needed.
#![allow(dead_code)]
//! Waqt: prayer times and gentle reminders for Windows.
//!
//!   app/              the notch window: layout, frames, drawing, input
//!   settings_window/  the settings window, its Anchor and Dock
//!   onboarding_window/ the first-run walkthrough
//!   modules/          the notch's panels: Prayer Times, Media, Water, Performance
//!   prayer/           prayer time calculation, cities, Hijri dates, reminders
//!   gfx/ ui.rs        Direct2D drawing and immediate-mode controls
//!   store.rs          settings files in %APPDATA%\Waqt

// Windows Waqt draws.
mod app;
mod notch;
mod overlay;
mod settings_window;
mod onboarding_window;
mod tray;
// Drawing.
mod design;
mod gfx;
mod ui;
// Panels and what they rest on.
mod modules;
mod notification;
mod prayer;
mod sound;
// Windows itself.
mod taskbar;
mod startup;
mod cleanup;
mod capture;
mod win;
mod http;
// Data, settings and identity.
mod store;
mod time;
mod packed;
mod notices;
mod identity;
mod log;

use std::path::PathBuf;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

use app::Pacing;

/// Seconds until just after the display's next refresh, from the
/// compositor's timing. None when it is not available.
fn until_next_refresh() -> Option<f64> {
    let mut timing = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let (mut now, mut freq) = (0i64, 0i64);
    unsafe {
        DwmGetCompositionTimingInfo(None, &mut timing).ok()?;
        QueryPerformanceCounter(&mut now).ok()?;
        QueryPerformanceFrequency(&mut freq).ok()?;
    }
    let (period, vblank) = (timing.qpcRefreshPeriod as i64, timing.qpcVBlank as i64);
    // Only believe refresh rates between 24 and 500 Hz.
    if freq <= 0 || period <= freq / 500 || period >= freq / 24 {
        return None;
    }
    let next = vblank + ((now - vblank).div_euclid(period) + 1) * period;
    Some((next - now) as f64 / freq as f64 + 0.0005)
}

/// A high-resolution waitable timer: plain Windows timers tick in ~16 ms
/// steps and drift, which makes motion stutter.
struct FrameTimer(Option<HANDLE>);

impl FrameTimer {
    fn new() -> FrameTimer {
        const ALL_ACCESS: u32 = 0x1F_0003;
        let timer = unsafe {
            CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, ALL_ACCESS)
                .or_else(|_| CreateWaitableTimerExW(None, PCWSTR::null(), 0, ALL_ACCESS))
                .ok()
        };
        FrameTimer(timer)
    }

    /// Wait up to `secs` or until a message arrives. True if the time ran out.
    fn wait(&self, secs: Option<f64>) -> bool {
        let handles: Vec<HANDLE> = match (self.0, secs) {
            (Some(timer), Some(secs)) => {
                let due = -((secs * 1e7) as i64).max(1);
                unsafe {
                    let _ = SetWaitableTimer(timer, &due, 0, None, None, false);
                }
                vec![timer]
            }
            _ => Vec::new(),
        };
        let timeout = match (&self.0, secs) {
            (None, Some(secs)) => (secs * 1000.0).ceil() as u32,
            _ => INFINITE,
        };
        let woke = unsafe { MsgWaitForMultipleObjectsEx(Some(&handles), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        (!handles.is_empty() && woke == WAIT_OBJECT_0) || woke == WAIT_TIMEOUT
    }
}

/// The message loop, which also paces frames: moving things draw once per
/// display refresh, slow ones on a precise timer, and an idle notch sleeps
/// until a message arrives.
fn run() {
    let timer = FrameTimer::new();
    let mut msg = MSG::default();
    loop {
        unsafe {
            // Drain everything queued before drawing; WM_QUIT ends the app.
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).into() {
                match msg.message {
                    WM_QUIT => return,
                    _ => {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
        match app::with_app(|a| a.pacing()) {
            Some(Pacing::Refresh) => {
                app::with_app(|a| a.pump());
                timer.wait(Some(until_next_refresh().unwrap_or(1.0 / 120.0)));
            }
            Some(Pacing::After(secs)) if secs < 0.001 => {
                app::with_app(|a| a.pump());
            }
            Some(Pacing::After(secs)) => {
                if timer.wait(Some(secs)) {
                    app::with_app(|a| a.pump());
                }
            }
            _ => {
                timer.wait(None);
            }
        }
    }
}

fn arg_after(args: &[String], flag: &str, default: &str) -> Option<PathBuf> {
    let at = args.iter().position(|a| a == flag)?;
    Some(PathBuf::from(args.get(at + 1).cloned().unwrap_or_else(|| default.to_owned())))
}

/// Run a windowless job against a hidden notch and exit.
fn hidden_run(job: impl FnOnce() -> String, out: PathBuf) -> ! {
    let report = match app::App::create(false) {
        Ok(()) => job(),
        Err(e) => format!("FAIL the notch could not be created: {e}\n"),
    };
    let _ = std::fs::write(out, report);
    app::shutdown();
    std::process::exit(0)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // The uninstaller: close a running Waqt and remove its startup entry.
    if args.iter().any(|a| a == "--cleanup") {
        std::process::exit(cleanup::run());
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }
    if args.iter().any(|a| a == "--selftest") {
        let out = std::env::var("WAQT_SELFTEST_OUT").unwrap_or_else(|_| "selftest.txt".into());
        hidden_run(
            || {
                let mut report = app::selftest();
                report += &format!("INFO data folder: {}\n", store::dir().display());
                report
            },
            out.into(),
        );
    }
    if let Some(dir) = arg_after(&args, "--render-motion", "motion-render") {
        let log = dir.join("render.log");
        hidden_run(move || app::render_motion(&dir), log);
    }
    if let Some(dir) = arg_after(&args, "--render-settings", "settings-render") {
        let log = dir.join("render.log");
        hidden_run(move || app::render_settings(&dir), log);
    }

    if let Some(dir) = arg_after(&args, "--render-onboarding", "onboarding-render") {
        let log = dir.join("render.log");
        hidden_run(move || app::render_onboarding(&dir), log);
    }

    let capture = arg_after(&args, "--dock-capture", "dock-capture");
    let mutex = unsafe { CreateMutexW(None, true, &HSTRING::from(identity::SINGLE_INSTANCE_MUTEX)) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS && capture.is_none() {
        // Already running: just bring its settings forward if asked.
        return;
    }
    if let Err(e) = app::App::create(true) {
        let text = HSTRING::from(format!("Waqt could not start:\n{e}"));
        unsafe {
            MessageBoxW(None, &text, windows::core::w!("Waqt"), MB_ICONERROR);
        }
        return;
    }
    if args.iter().any(|a| a == "--settings") || capture.is_some() {
        app::with_app(|a| a.open_settings_window(None));
    }
    if let Some(dir) = capture {
        match app::with_app(|a| a.settings_hwnd()).flatten() {
            Some(window) => {
                app::with_app(|a| a.close_notch_for_capture());
                capture::start(dir, window)
            }
            None => std::process::exit(2),
        }
    }
    run();
    app::shutdown();
    drop(mutex);
    // Exit at once: tearing COM down while worker threads still hold WinRT
    // objects can hang, and the OS frees everything anyway.
    std::process::exit(0);
}
