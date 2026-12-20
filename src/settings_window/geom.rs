//! Monitor, DPI and docking geometry for the settings window, kept free of
//! window state so the window, the Anchor and the Dock can share it.
//!
//! The settings window docks to the left or right edge of a monitor's work
//! area only. Unlike the notch's `move_to_point()`, nothing here forces the
//! window onto an edge: `magnet` attaches inside a small threshold and
//! otherwise returns the free position unchanged.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;

#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub full: RECT,
    pub work: RECT,
    pub scale: f32,
}

fn describe(handle: HMONITOR) -> Option<Monitor> {
    if handle.is_invalid() {
        return None;
    }
    unsafe {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(handle, &mut info).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        Some(Monitor {
            full: info.rcMonitor,
            work: info.rcWork,
            scale: dx.max(96) as f32 / 96.0,
        })
    }
}

fn fallback() -> Monitor {
    let r = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    Monitor {
        full: r,
        work: r,
        scale: 1.0,
    }
}

/// The monitor under a screen point (nearest if the point is off-screen).
pub fn monitor_at(p: POINT) -> Monitor {
    unsafe { describe(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)) }.unwrap_or_else(fallback)
}

/// The monitor holding most of `r`; `None` if `r` is on no monitor at all
/// (for example after the monitor it was on was disconnected).
pub fn monitor_of_rect(r: &RECT) -> Option<Monitor> {
    unsafe { describe(MonitorFromRect(r, MONITOR_DEFAULTTONULL)) }
}

pub fn nearest_monitor(r: &RECT) -> Monitor {
    unsafe { describe(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST)) }.unwrap_or_else(fallback)
}

pub fn w(r: &RECT) -> i32 {
    r.right - r.left
}

pub fn h(r: &RECT) -> i32 {
    r.bottom - r.top
}

pub fn at(r: &RECT, x: i32, y: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w(r),
        bottom: y + h(r),
    }
}

pub fn contains(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

/// The screen edge the window is docked to: left, right, or none.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Side {
    #[default]
    None,
    Left,
    Right,
}

impl Side {
    pub fn docked(self) -> bool {
        self != Side::None
    }
}

/// Attach `r` to the left or right edge of `work` when it comes within
/// `threshold` px of it, or is pushed past it (the pointer stops at the
/// screen edge, so the window usually overshoots); leave it exactly where
/// it is otherwise. Top and bottom never attract the window. `work` is the
/// monitor under the pointer, so moving the pointer onto the next monitor
/// still carries the window across.
pub fn magnet(r: RECT, work: RECT, threshold: i32) -> (RECT, Side) {
    if r.left <= work.left + threshold {
        (at(&r, work.left, r.top), Side::Left)
    } else if r.right >= work.right - threshold {
        (at(&r, work.right - w(&r), r.top), Side::Right)
    } else {
        (r, Side::None)
    }
}

/// The side edge `r` currently sits flush against.
pub fn attach_of(r: &RECT, work: &RECT) -> Side {
    if (r.left - work.left).abs() <= 1 {
        Side::Left
    } else if (r.right - work.right).abs() <= 1 {
        Side::Right
    } else {
        Side::None
    }
}

/// Only for an explicit "collapse" of a floating window: push it flush with
/// the nearer side edge first, so the indicator has an edge to live on.
pub fn flush_to_nearest_side(r: RECT, work: RECT) -> (RECT, Side) {
    if (r.left - work.left).abs() <= (work.right - r.right).abs() {
        (at(&r, work.left, r.top), Side::Left)
    } else {
        (at(&r, work.right - w(&r), r.top), Side::Right)
    }
}

/// Keep `r` fully inside `work`, shrinking it if it is larger.
pub fn clamp_into(r: RECT, work: RECT) -> RECT {
    let ww = w(&r).min(w(&work));
    let hh = h(&r).min(h(&work));
    let x = r.left.clamp(work.left, work.right - ww);
    let y = r.top.clamp(work.top, work.bottom - hh);
    RECT {
        left: x,
        top: y,
        right: x + ww,
        bottom: y + hh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
        RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        }
    }

    const WORK: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    #[test]
    fn free_movement_is_untouched_outside_the_threshold() {
        let r = rc(500, 300, 1300, 800);
        let (m, a) = magnet(r, WORK, 30);
        assert_eq!((m.left, m.top), (500, 300));
        assert!(!a.docked());
    }

    #[test]
    fn attaches_to_a_side_edge_within_the_threshold() {
        let (m, a) = magnet(rc(1095, 300, 1895, 800), WORK, 30);
        assert_eq!((m.right, m.top), (1920, 300));
        assert_eq!(a, Side::Right);
        let (m, a) = magnet(rc(12, 300, 812, 800), WORK, 30);
        assert_eq!((m.left, m.top), (0, 300));
        assert_eq!(a, Side::Left);
    }

    #[test]
    fn pushing_past_a_side_edge_still_attaches() {
        // Dragged by the title strip, the window overshoots the edge by
        // the grab offset once the pointer stops at the screen edge.
        let (m, a) = magnet(rc(-420, 300, 380, 800), WORK, 30);
        assert_eq!((m.left, m.right, a), (0, 800, Side::Left));
        let (m, a) = magnet(rc(1600, 300, 2400, 800), WORK, 30);
        assert_eq!((m.left, m.right, a), (1120, 1920, Side::Right));
    }

    #[test]
    fn top_and_bottom_never_attract() {
        let (m, a) = magnet(rc(500, 8, 1300, 508), WORK, 30);
        assert_eq!((m.left, m.top), (500, 8));
        assert_eq!(a, Side::None);
        let (m, a) = magnet(rc(500, 1040 - 500 - 9, 1300, 1040 - 9), WORK, 30);
        assert_eq!(m.bottom, 1031);
        assert_eq!(a, Side::None);
    }

    #[test]
    fn a_corner_only_attaches_sideways() {
        let (m, a) = magnet(rc(12, 1040 - 500 - 9, 812, 1040 - 9), WORK, 30);
        assert_eq!((m.left, m.bottom), (0, 1031));
        assert_eq!(a, Side::Left);
    }

    #[test]
    fn attach_of_reads_flush_side_edges() {
        assert_eq!(attach_of(&rc(0, 0, 800, 500), &WORK), Side::Left);
        assert_eq!(attach_of(&rc(1120, 40, 1920, 540), &WORK), Side::Right);
        assert_eq!(attach_of(&rc(10, 0, 810, 500), &WORK), Side::None);
    }

    #[test]
    fn collapse_flushes_to_the_nearer_side_only() {
        let (r, s) = flush_to_nearest_side(rc(1000, 0, 1800, 500), WORK);
        assert_eq!((r.right, r.top, s), (1920, 0, Side::Right));
        let (r, s) = flush_to_nearest_side(rc(100, 1, 900, 501), WORK);
        assert_eq!((r.left, r.top, s), (0, 1, Side::Left));
    }

    #[test]
    fn clamp_brings_an_orphaned_rect_back() {
        let r = clamp_into(rc(2500, 100, 3300, 600), WORK);
        assert_eq!((r.left, r.right), (1120, 1920));
    }
}
