//! Pure geometry for Waqt's four resting notch styles.
//!
//! Rendering remains in Direct2D, while these helpers keep hit testing and
//! edge placement deterministic and independently testable.

use crate::gfx::Rect;
use crate::store::{Edge, NotchStyle};

pub const PILL_GAP: f32 = 6.0;
pub const PILL_DEPTH: f32 = 28.0;
pub const PILL_WIDTH: f32 = 148.0;
pub const HIDDEN_BAR_WIDTH: f32 = 64.0;
pub const HIDDEN_BAR_DEPTH: f32 = 5.0;
pub const MINIMAL_WIDTH: f32 = 56.0;
pub const MINIMAL_DEPTH: f32 = 24.0;
pub const MINIMAL_BASE_OVERHANG: f32 = 4.0;
pub const MINIMAL_RING_RADIUS: f32 = 6.0;
pub const MINIMAL_RING_EDGE_INSET: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestingShape {
    Connected,
    Triangle,
    Capsule,
    Hidden,
}

pub const fn shape_for(style: NotchStyle) -> RestingShape {
    match style {
        NotchStyle::Full => RestingShape::Connected,
        NotchStyle::Minimal => RestingShape::Triangle,
        NotchStyle::Pill => RestingShape::Capsule,
        NotchStyle::Hidden => RestingShape::Hidden,
    }
}

pub fn floating_rect(rect: Rect, edge: Edge, gap: f32) -> Rect {
    match edge {
        Edge::Top => Rect::new(rect.x, rect.y + gap, rect.w, rect.h),
        Edge::Bottom => Rect::new(rect.x, rect.y - gap, rect.w, rect.h),
        Edge::Left => Rect::new(rect.x + gap, rect.y, rect.w, rect.h),
        Edge::Right => Rect::new(rect.x - gap, rect.y, rect.w, rect.h),
    }
}

fn edge_local(rect: Rect, edge: Edge, x: f32, y: f32) -> (f32, f32, f32, f32) {
    match edge {
        Edge::Top => (x - rect.x, y - rect.y, rect.w, rect.h),
        Edge::Bottom => (x - rect.x, rect.b() - y, rect.w, rect.h),
        Edge::Left => (y - rect.y, x - rect.x, rect.h, rect.w),
        Edge::Right => (y - rect.y, rect.r() - x, rect.h, rect.w),
    }
}

fn pointed_contains(rect: Rect, edge: Edge, x: f32, y: f32) -> bool {
    let (along, depth, len, dep) = edge_local(rect, edge, x, y);
    if along < 0.0 || along > len || depth < 0.0 || depth > dep {
        return false;
    }
    // A conservative triangular bound follows the curved silhouette while
    // keeping the small rounded tip easy to acquire with a pointer.
    let allowed = len / 2.0 * (1.0 - depth / dep.max(0.1)) + 1.5;
    (along - len / 2.0).abs() <= allowed
}

/// Centre of the minimal ring in edge-local geometry. It sits near the tip,
/// while retaining enough triangular width for the complete circumference.
pub fn minimal_ring_center(rect: Rect, edge: Edge) -> (f32, f32) {
    match edge {
        Edge::Top => (rect.cx(), rect.y + MINIMAL_RING_EDGE_INSET),
        Edge::Bottom => (rect.cx(), rect.b() - MINIMAL_RING_EDGE_INSET),
        Edge::Left => (rect.x + MINIMAL_RING_EDGE_INSET, rect.cy()),
        Edge::Right => (rect.r() - MINIMAL_RING_EDGE_INSET, rect.cy()),
    }
}

/// Direct2D's arc helper uses positive clockwise sweeps from 12 o'clock.
/// Every countdown ring in Waqt (triangle, pill, timers) fills clockwise from
/// that origin, so the notch styles always agree.
pub fn progress_sweep(progress: f32) -> f32 {
    std::f32::consts::TAU * progress.clamp(0.0, 1.0)
}

fn capsule_contains(rect: Rect, edge: Edge, x: f32, y: f32) -> bool {
    let (along, depth, len, dep) = edge_local(rect, edge, x, y);
    if along < 0.0 || along > len || depth < 0.0 || depth > dep {
        return false;
    }
    let radius = dep.min(len) / 2.0;
    if along >= radius && along <= len - radius {
        return true;
    }
    let center = if along < radius { radius } else { len - radius };
    let dx = along - center;
    let dy = depth - dep / 2.0;
    dx * dx + dy * dy <= radius * radius
}

pub fn contains(style: NotchStyle, rect: Rect, edge: Edge, x: f32, y: f32) -> bool {
    match style {
        NotchStyle::Full => rect.contains(x, y),
        NotchStyle::Minimal => pointed_contains(rect, edge, x, y),
        NotchStyle::Pill => capsule_contains(rect, edge, x, y),
        NotchStyle::Hidden => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointed_hit_region_excludes_the_lower_corners() {
        let rect = Rect::new(100.0, 0.0, 100.0, 40.0);
        assert!(contains(NotchStyle::Minimal, rect, Edge::Top, 150.0, 39.0));
        assert!(contains(NotchStyle::Minimal, rect, Edge::Top, 125.0, 10.0));
        assert!(!contains(NotchStyle::Minimal, rect, Edge::Top, 110.0, 10.0));
        assert!(!contains(NotchStyle::Minimal, rect, Edge::Top, 110.0, 35.0));
    }

    #[test]
    fn capsule_hit_region_excludes_rounded_corners() {
        let rect = Rect::new(100.0, 6.0, 100.0, 20.0);
        assert!(contains(NotchStyle::Pill, rect, Edge::Top, 150.0, 16.0));
        assert!(!contains(NotchStyle::Pill, rect, Edge::Top, 100.0, 6.0));
    }

    #[test]
    fn hidden_has_no_resting_hit_region() {
        let rect = Rect::new(0.0, 0.0, 100.0, 20.0);
        assert!(!contains(NotchStyle::Hidden, rect, Edge::Top, 50.0, 10.0));
    }

    #[test]
    fn floating_gap_moves_away_from_each_screen_edge() {
        let rect = Rect::new(10.0, 10.0, 40.0, 20.0);
        assert_eq!(floating_rect(rect, Edge::Top, 6.0).y, 16.0);
        assert_eq!(floating_rect(rect, Edge::Bottom, 6.0).y, 4.0);
        assert_eq!(floating_rect(rect, Edge::Left, 6.0).x, 16.0);
        assert_eq!(floating_rect(rect, Edge::Right, 6.0).x, 4.0);
    }

    #[test]
    fn style_selects_distinct_resting_geometry() {
        assert_eq!(shape_for(NotchStyle::Full), RestingShape::Connected);
        assert_eq!(shape_for(NotchStyle::Minimal), RestingShape::Triangle);
        assert_eq!(shape_for(NotchStyle::Pill), RestingShape::Capsule);
        assert_eq!(shape_for(NotchStyle::Hidden), RestingShape::Hidden);
    }

    #[test]
    fn minimal_ring_tracks_the_tip_on_every_edge() {
        let horizontal = Rect::new(10.0, 20.0, MINIMAL_WIDTH, MINIMAL_DEPTH);
        assert_eq!(minimal_ring_center(horizontal, Edge::Top), (38.0, 30.0));
        assert_eq!(minimal_ring_center(horizontal, Edge::Bottom), (38.0, 34.0));

        let vertical = Rect::new(10.0, 20.0, MINIMAL_DEPTH, MINIMAL_WIDTH);
        assert_eq!(minimal_ring_center(vertical, Edge::Left), (20.0, 48.0));
        assert_eq!(minimal_ring_center(vertical, Edge::Right), (24.0, 48.0));
    }

    #[test]
    fn minimal_progress_starts_at_top_and_sweeps_anticlockwise() {
        assert_eq!(progress_sweep(-1.0), 0.0);
        assert!((progress_sweep(0.5) - std::f32::consts::PI).abs() < 0.000_001);
        assert!((progress_sweep(2.0) - std::f32::consts::TAU).abs() < 0.000_001);
    }
}
