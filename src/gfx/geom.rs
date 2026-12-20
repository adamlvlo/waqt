//! Rectangles and colours in device-independent pixels (DIPs).

/// An upright rectangle, as its top-left corner (`x`, `y`) and its width
/// and height (`w`, `h`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32, pub y: f32, // top-left corner
    pub w: f32, pub h: f32, // size
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// The x of the right-hand side.
    pub fn r(&self) -> f32 {
        self.w + self.x
    }

    /// The y of the bottom.
    pub fn b(&self) -> f32 {
        self.h + self.y
    }

    /// The centre point's x and y.
    pub fn cx(&self) -> f32 {
        (self.x + self.r()) / 2.0
    }
    pub fn cy(&self) -> f32 {
        (self.y + self.b()) / 2.0
    }

    /// Half-open: the left and top edges are inside, the right and bottom
    /// edges belong to the neighbour.
    pub fn contains(&self, px: f32, py: f32) -> bool {
        (self.x..self.r()).contains(&px) && (self.y..self.b()).contains(&py)
    }

    pub fn inset(&self, by: f32) -> Rect {
        self.inset_xy(by, by)
    }

    /// Shrink by `dx` on the left and right and `dy` on the top and bottom
    /// (negative values grow it). The size never drops below zero.
    pub fn inset_xy(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, (self.w - dx * 2.0).max(0.0), (self.h - dy * 2.0).max(0.0))
    }

    /// Take a strip `w` wide off the left side and return it; this rect
    /// keeps what is left after a further `gap`.
    pub fn cut_left(&mut self, w: f32, gap: f32) -> Rect {
        let taken = w.min(self.w);
        let strip = Rect::new(self.x, self.y, taken, self.h);
        self.x += w + gap;
        self.w = (self.w - w - gap).max(0.0);
        strip
    }

    pub fn cut_right(&mut self, w: f32, gap: f32) -> Rect {
        let taken = w.min(self.w);
        let strip = Rect::new(self.r() - taken, self.y, taken, self.h);
        self.w = (self.w - w - gap).max(0.0);
        strip
    }

    pub fn cut_top(&mut self, h: f32, gap: f32) -> Rect {
        let taken = h.min(self.h);
        let strip = Rect::new(self.x, self.y, self.w, taken);
        self.y += h + gap;
        self.h = (self.h - h - gap).max(0.0);
        strip
    }

    pub fn cut_bottom(&mut self, h: f32, gap: f32) -> Rect {
        let taken = h.min(self.h);
        let strip = Rect::new(self.x, self.b() - taken, self.w, taken);
        self.h = (self.h - h - gap).max(0.0);
        strip
    }

    /// A `w` by `h` rect sharing this one's centre.
    pub fn centered(&self, w: f32, h: f32) -> Rect {
        Rect::new(self.cx() - w * 0.5, self.cy() - h * 0.5, w, h)
    }

    /// `n` equal columns with `gap` between neighbours.
    pub fn columns(&self, n: usize, gap: f32) -> Vec<Rect> {
        let n = n.max(1);
        let each = (self.w - gap * (n - 1) as f32) / n as f32;
        (0..n).map(|i| Rect::new(self.x + i as f32 * (each + gap), self.y, each, self.h)).collect()
    }

    /// `n` equal rows with `gap` between neighbours.
    pub fn rows(&self, n: usize, gap: f32) -> Vec<Rect> {
        let n = n.max(1);
        let each = (self.h - gap * (n - 1) as f32) / n as f32;
        (0..n).map(|i| Rect::new(self.x, self.y + i as f32 * (each + gap), self.w, each)).collect()
    }
}

/// A straight (not premultiplied) RGBA colour, channels 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32, pub g: f32, pub b: f32, // red, green, blue
    pub a: f32, // opacity
}

/// An opaque colour from 0xRRGGBB.
pub const fn hex(rgb: u32) -> Color {
    Color {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

impl Color {
    /// The same colour with opacity `a`.
    pub const fn with_a(self, a: f32) -> Color {
        Color { r: self.r, g: self.g, b: self.b, a }
    }

    /// Scale the opacity by `k`.
    pub fn mul_a(self, k: f32) -> Color {
        self.with_a(self.a * k)
    }

    /// Blend toward `to`; `t` = 0 keeps this colour, 1 gives `to`.
    pub fn lerp(self, to: Color, t: f32) -> Color {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Color { r: mix(self.r, to.r), g: mix(self.g, to.g), b: mix(self.b, to.b), a: mix(self.a, to.a) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutting_strips_leaves_the_remainder() {
        let mut r = Rect::new(0.0, 0.0, 100.0, 40.0);
        let left = r.cut_left(30.0, 10.0);
        assert_eq!(left, Rect::new(0.0, 0.0, 30.0, 40.0));
        assert_eq!(r, Rect::new(40.0, 0.0, 60.0, 40.0));
        let right = r.cut_right(20.0, 5.0);
        assert_eq!(right, Rect::new(80.0, 0.0, 20.0, 40.0));
        assert_eq!(r.w, 35.0);
        let top = r.cut_top(100.0, 0.0);
        assert_eq!(top.h, 40.0);
        assert_eq!(r.h, 0.0);
    }

    #[test]
    fn columns_and_rows_share_the_space_evenly() {
        let cols = Rect::new(10.0, 0.0, 100.0, 20.0).columns(3, 5.0);
        assert_eq!(cols.len(), 3);
        assert!((cols[2].r() - 110.0).abs() < 1e-4);
        let rows = Rect::new(0.0, 0.0, 10.0, 50.0).rows(2, 10.0);
        assert_eq!(rows[1], Rect::new(0.0, 30.0, 10.0, 20.0));
    }

    #[test]
    fn containment_is_half_open() {
        let r = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(r.contains(0.0, 0.0));
        assert!(!r.contains(10.0, 5.0));
    }

    #[test]
    fn colours_parse_and_blend() {
        let c = hex(0xFF8000);
        assert_eq!((c.r, c.b), (1.0, 0.0));
        assert!((c.g - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(hex(0x000000).lerp(hex(0xFFFFFF), 0.5).r, 0.5);
        assert_eq!(c.with_a(0.5).mul_a(0.5).a, 0.25);
    }
}
