//! Where the notch sits and the size it is heading for.
//!
//! The notch rests on the top or bottom edge, opposite the taskbar. Sizes
//! are "edge-local": (along the edge, away from it, corner radius).

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{expanded_module_size, App, CANVAS, PAD, TAB_H};
use crate::gfx::Rect;
use crate::notch;
use crate::notification::{MonitorTarget, NotificationStyle};
use crate::store::{Edge, NotchStyle};

/// The Time capsule reminder: its size and how far it drops off the edge.
pub(super) const CAPSULE: (f32, f32) = (236.0, 44.0);
/// Wider when it carries its "going to pray" button.
pub(super) const CAPSULE_PROMPT_W: f32 = 320.0;
pub(super) const CAPSULE_DROP: f32 = 12.0;
/// The card the Prayer card, Ambient and Immersive reminders show.
pub(super) const PRAYER_CARD: (f32, f32) = (236.0, 82.0);
/// The card with its button row under the prayer.
pub(super) const PRAYER_CARD_PROMPT: (f32, f32) = (264.0, 128.0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Resting,
    Reminder,
    Open,
}

pub(super) fn monitor_info(monitor: HMONITOR) -> MONITORINFO {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info
}

/// The canvas rect of a notch `along` x `depth` on a top or bottom edge,
/// centred on `anchor` but kept inside the canvas.
pub(super) fn rect_on_edge(edge: Edge, anchor: f32, along: f32, depth: f32) -> Rect {
    let half = along / 2.0;
    let centre = anchor.clamp(half, (CANVAS.0 - half).max(half));
    let y = if edge == Edge::Bottom { CANVAS.1 - depth } else { 0.0 };
    Rect::new(centre - half, y, along, depth)
}

impl App {
    pub(super) fn mode(&self) -> Mode {
        if self.open || self.keyboard.is_some() {
            Mode::Open
        } else if self.showing.is_some() {
            Mode::Reminder
        } else {
            Mode::Resting
        }
    }

    /// The presentation style of the reminder on screen, if any.
    pub(super) fn reminder_style(&self) -> Option<NotificationStyle> {
        self.showing.as_ref().and_then(|s| s.toast.presentation.as_ref()).map(|p| p.style)
    }

    /// The edge in use now: prayer reminders always come from the top.
    pub(super) fn edge(&self) -> Edge {
        if self.reminder_style().is_some() {
            Edge::Top
        } else {
            self.resting_edge()
        }
    }

    /// Opposite the taskbar; without a top or bottom taskbar, the saved
    /// edge if it is top or bottom, else the top.
    pub(super) fn resting_edge(&self) -> Edge {
        match self.taskbar_edge {
            Some(Edge::Bottom) => Edge::Top,
            Some(Edge::Top) => Edge::Bottom,
            _ if self.settings.edge == Edge::Bottom => Edge::Bottom,
            _ => Edge::Top,
        }
    }

    /// The resting look right now: the full notch thins to a pill while it
    /// makes room for a maximized window.
    pub(super) fn look(&self) -> NotchStyle {
        match self.settings.style {
            NotchStyle::Full if self.settings.make_room && self.maximized_under => NotchStyle::Pill,
            style => style,
        }
    }

    /// Size and position the window on its monitor and edge.
    pub(super) fn place(&mut self) {
        let presentation = self.showing.as_ref().and_then(|s| s.toast.presentation.clone());
        let monitor = unsafe {
            match presentation.as_ref().map(|p| p.monitor_target) {
                Some(MonitorTarget::Primary) => MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
                Some(MonitorTarget::Pointer) => {
                    let mut at = POINT::default();
                    let _ = GetCursorPos(&mut at);
                    MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST)
                }
                _ => match self.settings.monitor {
                    Some((x, y)) => MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
                    None => MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
                },
            }
        };
        let info = monitor_info(monitor);
        // The self-test keeps the saved edge whatever this PC's taskbar does.
        self.taskbar_edge = if self.interactive { crate::taskbar::edge_on(monitor) } else { None };
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        unsafe {
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        }
        self.scale = dpi_x as f32 / 96.0;
        let (pw, ph) = ((CANVAS.0 * self.scale).ceil() as i32, (CANVAS.1 * self.scale).ceil() as i32);
        // Reminders use the whole monitor, centred; the resting notch the
        // work area at the saved position.
        let (area, pos) = match presentation {
            Some(_) => (info.rcMonitor, 0.5),
            None => (info.rcWork, self.settings.pos.clamp(0.0, 1.0)),
        };
        let centre = area.left + ((area.right - area.left) as f32 * pos) as i32;
        let x = (centre - pw / 2).clamp(area.left, (area.right - pw).max(area.left));
        let y = if self.edge() == Edge::Bottom { area.bottom - ph } else { area.top };
        self.origin = (x, y);
        self.anchor = (centre - x) as f32 / self.scale;
        let _ = self.gfx.resize(pw, ph);
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, pw, ph, SWP_NOACTIVATE);
        }
    }

    /// The size the notch is heading for.
    pub(super) fn target(&self) -> (f32, f32, f32) {
        match self.mode() {
            Mode::Open => {
                let (w, h) = expanded_module_size(self.modules[self.tab].size());
                let w = (w + 2.0 * PAD).clamp(380.0, CANVAS.0 - 40.0);
                let h = (h + TAB_H + PAD + 8.0).clamp(80.0, CANVAS.1 - 20.0);
                (w, h, 26.0)
            }
            Mode::Reminder => match (self.reminder_style(), self.showing.as_ref().is_some_and(|s| s.prompts())) {
                // The triangle stays as it is; its button hangs below it.
                (Some(NotificationStyle::Indicator), _) => (notch::MINIMAL_WIDTH, notch::MINIMAL_DEPTH, 8.0),
                // The pill grows into a capsule that names the prayer.
                (Some(NotificationStyle::TimeCapsule), false) => (CAPSULE.0, CAPSULE.1, CAPSULE.1 / 2.0),
                (Some(NotificationStyle::TimeCapsule), true) => (CAPSULE_PROMPT_W, CAPSULE.1, CAPSULE.1 / 2.0),
                // The screen-wide styles carry the card too, so the effect
                // always says which prayer it is.
                (Some(_), false) => (PRAYER_CARD.0, PRAYER_CARD.1, 18.0),
                (Some(_), true) => (PRAYER_CARD_PROMPT.0, PRAYER_CARD_PROMPT.1, 18.0),
                (None, _) => {
                    let buttons = self.showing.as_ref().is_some_and(|s| !s.toast.actions.is_empty());
                    (380.0, if buttons { 104.0 } else { 66.0 }, 24.0)
                }
            },
            Mode::Resting => {
                let live = self.live_module().is_some();
                match self.look() {
                    NotchStyle::Full if live => (300.0, 34.0, 13.0),
                    NotchStyle::Full => (200.0, 32.0, 12.0),
                    NotchStyle::Minimal => (notch::MINIMAL_WIDTH, notch::MINIMAL_DEPTH, notch::MINIMAL_RING_RADIUS),
                    NotchStyle::Pill => (notch::PILL_WIDTH, notch::PILL_DEPTH, notch::PILL_DEPTH / 2.0),
                    NotchStyle::Hidden => (notch::HIDDEN_BAR_WIDTH, notch::HIDDEN_BAR_DEPTH, notch::HIDDEN_BAR_DEPTH / 2.0),
                }
            }
        }
    }

    /// How far off the edge the notch floats: only the resting Pill, and
    /// the Time capsule while it names the prayer. Everything else (the
    /// triangle's bell included) stays joined to the edge.
    pub(super) fn float_target(&self) -> f32 {
        match self.mode() {
            Mode::Reminder if self.reminder_style() == Some(NotificationStyle::TimeCapsule) => CAPSULE_DROP,
            Mode::Resting if self.look() == NotchStyle::Pill => notch::PILL_GAP,
            _ => 0.0,
        }
    }

    pub(super) fn edge_rect(&self, along: f32, depth: f32) -> Rect {
        rect_on_edge(self.edge(), self.anchor, along, depth)
    }

    /// `goal` less `near` padding on the screen-edge side, `far` on the
    /// open side and `side` left and right.
    pub(super) fn inner(&self, goal: Rect, near: f32, far: f32, side: f32) -> Rect {
        let top = if self.edge() == Edge::Bottom { far } else { near };
        Rect::new(goal.x + side, goal.y + top, goal.w - 2.0 * side, goal.h - near - far)
    }

    /// The panel whose live wings fill the closed notch: Prayer Times while
    /// it is on, otherwise whatever panel ranks highest.
    pub(super) fn live_module(&self) -> Option<usize> {
        if self.settings.notch_enabled {
            if let Some(i) = self.prayer_index() {
                return Some(i);
            }
        }
        (0..self.modules.len())
            .filter(|&i| self.panel_on(i))
            .filter_map(|i| self.modules[i].live().map(|rank| (rank, i)))
            .max_by_key(|&(rank, _)| rank)
            .map(|(_, i)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notches_stay_inside_the_canvas_near_its_ends() {
        let r = rect_on_edge(Edge::Top, 5.0, 100.0, 30.0);
        assert_eq!((r.x, r.y), (0.0, 0.0));
        let r = rect_on_edge(Edge::Bottom, CANVAS.0, 100.0, 30.0);
        assert_eq!((r.r(), r.b()), (CANVAS.0, CANVAS.1));
        let r = rect_on_edge(Edge::Top, 390.0, 100.0, 30.0);
        assert_eq!(r.cx(), 390.0);
    }
}
