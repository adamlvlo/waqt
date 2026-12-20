//! Waqt's reusable visual-design tokens.
//!
//! Values are expressed in DIPs unless a name explicitly says otherwise.
//! The renderer keeps ownership of `Color`; this module is the source of
//! truth for raw brand and semantic colour values.

/// Exact colours from the supplied Waqt artwork.
pub mod brand {
    pub const DEEP_GREEN: u32 = 0x016F2E;
    pub const BLACK: u32 = 0x000000;
    pub const WHITE: u32 = 0xFFFFFF;
    pub const LIME: u32 = 0xC7F41A;
    /// Middle green of the locked icon, between lime and leaf green.
    pub const MID_GREEN: u32 = 0x81CE25;
    pub const LEAF_GREEN: u32 = 0x3BA831;
}

/// Dark neutral ramp and semantic roles for long-running native UI.
pub mod color {
    pub const CANVAS: u32 = 0x000000;
    pub const SURFACE: u32 = 0x0B100D;
    pub const SURFACE_RAISED: u32 = 0x121814;
    pub const SURFACE_ACTIVE: u32 = 0x1B221D;
    pub const TEXT_PRIMARY: u32 = 0xF5F7F5;
    pub const TEXT_SECONDARY: u32 = 0xB0B7B2;
    pub const TEXT_MUTED: u32 = 0x858C87;
    pub const NEGATIVE: u32 = 0xFF5A5F;
    pub const WARNING: u32 = 0xFFD65A;
}

pub mod type_size {
    pub const META: f32 = 12.0;
    pub const CAPTION: f32 = 13.0;
    pub const BODY: f32 = 14.0;
    pub const CONTROL: f32 = 14.0;
    pub const SECTION_TITLE: f32 = 18.0;
    pub const PAGE_TITLE: f32 = 28.0;
    pub const PRAYER_TIME: f32 = 32.0;
}

/// Four-DIP spacing grid.
pub mod space {
    pub const XXS: f32 = 4.0;
    pub const XS: f32 = 8.0;
    pub const SM: f32 = 12.0;
    pub const MD: f32 = 16.0;
    pub const LG: f32 = 20.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
    pub const XXXL: f32 = 40.0;
    pub const HUGE: f32 = 48.0;
}

pub mod radius {
    pub const SMALL: f32 = 4.0;
    pub const CONTROL: f32 = 8.0;
    pub const CARD: f32 = 12.0;
    pub const PANEL: f32 = 16.0;
    pub const WINDOW: f32 = 20.0;
}

pub mod size {
    pub const CONTROL_COMPACT: f32 = 32.0;
    pub const CONTROL: f32 = 40.0;
    pub const CONTROL_LARGE: f32 = 44.0;
    pub const HIT_TARGET: f32 = 40.0;
    pub const HIT_TARGET_MINIMUM: f32 = 32.0;
}

pub mod border {
    pub const HAIRLINE: f32 = 1.0;
    pub const HAIRLINE_ALPHA: f32 = 0.08;
    pub const ACTIVE_ALPHA: f32 = 0.14;
}

pub mod focus {
    pub const WIDTH: f32 = 2.0;
    pub const OUTSET: f32 = 2.0;
    pub const ALPHA: f32 = 0.95;
}

/// Shared interaction states for immediate-mode controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interaction {
    Normal,
    Hovered,
    Pressed,
    Disabled,
    Selected,
    Focused,
}

pub mod state {
    pub const NORMAL_ALPHA: f32 = 0.09;
    pub const HOVERED_ALPHA: f32 = 0.14;
    pub const PRESSED_ALPHA: f32 = 0.20;
    pub const DISABLED_CONTENT_ALPHA: f32 = 0.42;
    pub const SELECTED_ALPHA: f32 = 0.18;
}

#[cfg(test)]
mod tests {
    use super::brand;

    fn channel(v: u8) -> f64 {
        let value = v as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(rgb: u32) -> f64 {
        0.2126 * channel((rgb >> 16) as u8) + 0.7152 * channel((rgb >> 8) as u8) + 0.0722 * channel(rgb as u8)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (light, dark) = if luminance(a) > luminance(b) {
            (luminance(a), luminance(b))
        } else {
            (luminance(b), luminance(a))
        };
        (light + 0.05) / (dark + 0.05)
    }

    #[test]
    fn primary_fills_have_readable_text() {
        assert!(contrast(brand::DEEP_GREEN, brand::WHITE) >= 4.5);
        assert!(contrast(brand::LIME, brand::BLACK) >= 4.5);
        assert!(contrast(brand::LEAF_GREEN, brand::BLACK) >= 4.5);
    }
}
