//! `waqt --dock-capture <dir>`: fold the settings window into the Dock and
//! open it again, twice, while recording the screen at every compositor
//! frame. Flicker that is too quick to see in a screenshot shows up here as
//! a frame that breaks the sequence. Writes contact sheets (`.raw`, see
//! tools/raw2png.ps1) and per-frame numbers in capture.txt, then exits.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::settings_window::{CAPTURE_COLLAPSE, CAPTURE_RESTORE, WM_APP_CAPTURE};

/// Frames are kept at 1/SHRINK of the screen's size.
const SHRINK: i32 = 3;

/// Start the recording on its own thread; it ends the process when done.
pub fn start(dir: PathBuf, settings: HWND) {
    let window = settings.0 as isize;
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        let log = run(&dir, HWND(window as _));
        let _ = std::fs::write(dir.join("capture.txt"), log);
        std::process::exit(0);
    });
}

struct Frame {
    at_ms: f64,
    px: Vec<u8>,
}

struct Grabber {
    screen: HDC,
    mem: HDC,
    bits: *mut u8,
    area: RECT,
    w: i32,
    h: i32,
}

impl Grabber {
    fn new(area: RECT) -> Option<Grabber> {
        let (w, h) = ((area.right - area.left) / SHRINK, (area.bottom - area.top) / SHRINK);
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(screen);
            let info = crate::gfx::bgra_bitmap_info(w, h);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            SelectObject(mem, bitmap);
            SetStretchBltMode(mem, COLORONCOLOR);
            Some(Grabber { screen, mem, bits: bits as *mut u8, area, w, h })
        }
    }

    fn grab(&self) -> Vec<u8> {
        let a = self.area;
        unsafe {
            let _ = StretchBlt(
                self.mem,
                0,
                0,
                self.w,
                self.h,
                self.screen,
                a.left,
                a.top,
                a.right - a.left,
                a.bottom - a.top,
                ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0),
            );
            let _ = GdiFlush();
            let mut px = std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize).to_vec();
            for p in px.chunks_exact_mut(4) {
                p[3] = 255;
            }
            px
        }
    }

    /// Grab every compositor frame for `ms` milliseconds.
    fn record(&self, ms: u64) -> Vec<Frame> {
        let start = Instant::now();
        let mut out = Vec::new();
        while start.elapsed() < Duration::from_millis(ms) {
            if unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(8));
            }
            let px = self.grab();
            out.push(Frame { at_ms: start.elapsed().as_secs_f64() * 1000.0, px });
        }
        out
    }
}

fn luma(px: &[u8]) -> f64 {
    let sum: u64 = px.chunks_exact(4).map(|p| (p[0] as u64 * 11 + p[1] as u64 * 59 + p[2] as u64 * 30) / 100).sum();
    sum as f64 / (px.len() / 4).max(1) as f64
}

fn diff(a: &[u8], b: &[u8]) -> f64 {
    let sum: u64 = a.iter().zip(b).enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, (x, y))| (*x as i32 - *y as i32).unsigned_abs() as u64).sum();
    sum as f64 / (a.len() / 4 * 3).max(1) as f64
}

/// Tile the frames into one picture, eight across.
fn sheet(frames: &[Frame], w: i32, h: i32, path: &Path) {
    let cols = 8.min(frames.len().max(1)) as i32;
    let rows = (frames.len() as i32 + cols - 1) / cols;
    let (sw, sh) = (cols * (w + 2), rows.max(1) * (h + 2));
    let mut out = vec![0u8; (sw * sh * 4) as usize];
    for p in out.chunks_exact_mut(4) {
        p.copy_from_slice(&[40, 40, 40, 255]);
    }
    for (i, f) in frames.iter().enumerate() {
        let (cx, cy) = ((i as i32 % cols) * (w + 2), (i as i32 / cols) * (h + 2));
        for y in 0..h {
            let src = &f.px[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
            let at = (((cy + y) * sw + cx) * 4) as usize;
            out[at..at + src.len()].copy_from_slice(src);
        }
    }
    let mut file = Vec::with_capacity(8 + out.len());
    file.extend_from_slice(&(sw as u32).to_le_bytes());
    file.extend_from_slice(&(sh as u32).to_le_bytes());
    file.extend_from_slice(&out);
    let _ = std::fs::write(path, file);
}

fn describe(name: &str, frames: &[Frame], log: &mut String) {
    let _ = writeln!(log, "== {name}: {} frames", frames.len());
    let mut prev: Option<&[u8]> = None;
    for (i, f) in frames.iter().enumerate() {
        let d = prev.map_or(0.0, |p| diff(p, &f.px));
        let _ = writeln!(log, "{name} {i:3} {:7.1} ms  luma {:6.2}  change {:6.2}", f.at_ms, luma(&f.px), d);
        prev = Some(&f.px);
    }
}

fn run(dir: &Path, window: HWND) -> String {
    let mut log = String::new();
    std::thread::sleep(Duration::from_millis(2500));
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    let work = info.rcWork;
    let _ = writeln!(log, "work area {}x{} at {},{}", work.right - work.left, work.bottom - work.top, work.left, work.top);
    let (ww, wh) = (work.right - work.left, work.bottom - work.top);
    for cycle in 0..2 {
        // A window the user has resized: a different size each round.
        let (w, h) = (ww * (70 + cycle * 8) / 100, wh * (78 - cycle * 6) / 100);
        unsafe {
            let _ = SetWindowPos(window, None, work.left + (ww - w) / 4, work.top + (wh - h) / 2, w, h, SWP_NOZORDER);
        }
        let _ = writeln!(log, "round {cycle}: window {w}x{h}");
        std::thread::sleep(Duration::from_millis(1200));
        // The window and the strip between it and the left edge, where
        // the Dock folds to.
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(window, &mut r);
        }
        let area = RECT { left: work.left, top: r.top, right: r.right, bottom: r.bottom };
        let Some(grabber) = Grabber::new(area) else {
            let _ = writeln!(log, "could not set up the screen capture");
            return log;
        };
        unsafe {
            let _ = PostMessageW(window, WM_APP_CAPTURE, WPARAM(CAPTURE_COLLAPSE), LPARAM(0));
        }
        let fold = grabber.record(1300);
        describe(&format!("fold{cycle}"), &fold, &mut log);
        sheet(&fold, grabber.w, grabber.h, &dir.join(format!("fold{cycle}.raw")));
        std::thread::sleep(Duration::from_millis(400));
        unsafe {
            let _ = PostMessageW(window, WM_APP_CAPTURE, WPARAM(CAPTURE_RESTORE), LPARAM(0));
        }
        let open = grabber.record(1500);
        describe(&format!("open{cycle}"), &open, &mut log);
        sheet(&open, grabber.w, grabber.h, &dir.join(format!("open{cycle}.raw")));
        std::thread::sleep(Duration::from_millis(600));
    }
    log
}
