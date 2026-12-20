//! Named colours and icon glyphs, built from the design tokens.

/// Colours by role. Change `design` to re-theme everything.
pub mod col {
    use crate::design::{border, brand, color, focus, state};
    use crate::gfx::{hex, Color};

    const WHITE: Color = hex(brand::WHITE);

    /// The notch itself: pure black, so it reads as part of the bezel.
    pub const NOTCH: Color = hex(color::CANVAS);
    pub const SURFACE: Color = hex(color::SURFACE);
    pub const SURFACE_RAISED: Color = hex(color::SURFACE_RAISED);
    pub const SURFACE_ACTIVE: Color = hex(color::SURFACE_ACTIVE);
    pub const CARD: Color = hex(color::SURFACE_RAISED);
    /// Recessed wells such as text fields.
    pub const WELL: Color = hex(0x070A08);

    pub const TEXT: Color = hex(color::TEXT_PRIMARY);
    pub const DIM: Color = hex(color::TEXT_SECONDARY);
    pub const FAINT: Color = hex(color::TEXT_MUTED);
    /// Small caps labels such as "NEXT PRAYER".
    pub const EYEBROW: Color = hex(0x8E9B8C);
    /// Bullets and quiet markers.
    pub const MARKER: Color = hex(0x5F6B60);

    pub const HAIRLINE: Color = WHITE.with_a(border::HAIRLINE_ALPHA);
    pub const BTN: Color = WHITE.with_a(state::NORMAL_ALPHA);
    pub const BTN_HOVER: Color = WHITE.with_a(state::HOVERED_ALPHA);
    pub const BTN_PRESSED: Color = WHITE.with_a(state::PRESSED_ALPHA);

    pub const ACCENT: Color = hex(brand::LIME);
    pub const PRIMARY: Color = hex(brand::DEEP_GREEN);
    pub const MID: Color = hex(brand::MID_GREEN);
    pub const GREEN: Color = hex(brand::LEAF_GREEN);
    pub const FOCUS: Color = hex(brand::LIME).with_a(focus::ALPHA);

    pub const RED: Color = hex(color::NEGATIVE);
    pub const YELLOW: Color = hex(color::WARNING);
    /// Water.
    pub const BLUE: Color = hex(0x3FA9F5);
    pub const CYAN: Color = hex(0x7FD8F2);
}

/// Codepoints in Segoe Fluent Icons (Windows 11) / Segoe MDL2 Assets.
pub mod glyph {
    // Alphabetical.
    pub const ADD: &str = "\u{E710}";
    pub const ALARM: &str = "\u{E823}";
    pub const BACK: &str = "\u{E72B}";
    pub const BELL: &str = "\u{EA8F}";
    pub const CHECK: &str = "\u{E73E}";
    pub const CHEVRON_RIGHT: &str = "\u{E76C}";
    pub const CLOSE: &str = "\u{E711}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const DROP: &str = "\u{EB42}";
    pub const MEDIA: &str = "\u{E8D6}";
    pub const MUTE: &str = "\u{E74F}";
    pub const NEXT: &str = "\u{E893}";
    pub const PAUSE: &str = "\u{E769}";
    pub const PLAY: &str = "\u{E768}";
    pub const PREV: &str = "\u{E892}";
    /// Refill (Segoe "Refresh").
    pub const REFILL: &str = "\u{E72C}";
    pub const REMOVE: &str = "\u{E738}";
    pub const REPEAT_ALL: &str = "\u{E8EE}";
    pub const REPEAT_ONE: &str = "\u{E8ED}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const SHUFFLE: &str = "\u{E8B1}";
    pub const SNOOZE: &str = "\u{E708}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const VOLUME: &str = "\u{E767}";
}
