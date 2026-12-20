//! Where the Windows taskbar is, so the notch can rest on the opposite edge.

use windows::core::w;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowRect};

use crate::store::Edge;

/// The edge a taskbar occupies on its monitor, judged by which side of the
/// monitor's middle the taskbar's centre falls on (this also works while
/// an auto-hidden taskbar is slid away). None for a vertical taskbar.
pub fn horizontal_edge(taskbar: RECT, monitor: RECT) -> Option<Edge> {
    let (width, height) = (taskbar.right - taskbar.left, taskbar.bottom - taskbar.top);
    if height <= 0 || width <= height {
        return None;
    }
    let taskbar_mid = (taskbar.top + taskbar.bottom) / 2;
    let monitor_mid = (monitor.top + monitor.bottom) / 2;
    Some(if taskbar_mid < monitor_mid { Edge::Top } else { Edge::Bottom })
}

fn monitor_rects(monitor: HMONITOR) -> Option<(RECT, RECT)> {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then_some((info.rcMonitor, info.rcWork))
}

/// Every taskbar window (the main one and those on other monitors).
fn taskbars() -> Vec<HWND> {
    let mut found = Vec::new();
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut after = HWND::default();
        while let Ok(h) = unsafe { FindWindowExW(None, after, class, None) } {
            if h.0.is_null() {
                break;
            }
            found.push(h);
            after = h;
        }
    }
    found
}

/// The top or bottom edge the taskbar takes on `monitor`.
///
/// A taskbar window on that monitor answers first. Failing that, the work
/// area tells: a strip missing at the top or bottom is the taskbar. None
/// when the taskbar is vertical or cannot be found.
pub fn edge_on(monitor: HMONITOR) -> Option<Edge> {
    let (full, work) = monitor_rects(monitor)?;
    for bar in taskbars() {
        if unsafe { MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST) } != monitor {
            continue;
        }
        let mut r = RECT::default();
        if unsafe { GetWindowRect(bar, &mut r) }.is_ok() {
            return horizontal_edge(r, full);
        }
    }
    if work.left > full.left || work.right < full.right {
        None
    } else if work.top > full.top {
        Some(Edge::Top)
    } else if work.bottom < full.bottom {
        Some(Edge::Bottom)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn a_taskbar_belongs_to_the_nearer_edge() {
        let screen = rect(0, 0, 1920, 1080);
        assert_eq!(horizontal_edge(rect(0, 1032, 1920, 1080), screen), Some(Edge::Bottom));
        assert_eq!(horizontal_edge(rect(0, 0, 1920, 48), screen), Some(Edge::Top));
        // Auto-hidden: only two pixels remain on screen.
        assert_eq!(horizontal_edge(rect(0, 1078, 1920, 1126), screen), Some(Edge::Bottom));
    }

    #[test]
    fn a_side_taskbar_has_no_horizontal_edge() {
        assert_eq!(horizontal_edge(rect(0, 0, 62, 1080), rect(0, 0, 1920, 1080)), None);
    }

    #[test]
    fn secondary_monitors_use_their_own_coordinates() {
        let screen = rect(1920, -200, 4480, 1240);
        assert_eq!(horizontal_edge(rect(1920, 1192, 4480, 1240), screen), Some(Edge::Bottom));
    }
}
