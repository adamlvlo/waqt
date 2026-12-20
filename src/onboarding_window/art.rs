//! The onboarding pictures.
//!
//! The soft, blended scenery (the waves, the mosque at night, the globe's
//! light and the minaret's plaza) is painted ahead of time from the design
//! mockup into `assets/onboarding` (see `tools/onboarding_art`), and drawn
//! here as bitmaps decoded at the window's exact scale. What moves is drawn
//! live on top: the land turning on the globe, the pin, and the minaret's
//! shadow.

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use crate::design::brand;
use crate::gfx::*;

const LIME: Color = hex(brand::LIME);

/// A painted layer and where it sits in the window, in DIPs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Welcome,
    Done,
    Mosque,
    GlobeUnder,
    GlobeOver,
    Plaza,
    Minaret,
}

const LAYERS: usize = 7;

impl Layer {
    fn bytes(self) -> &'static [u8] {
        match self {
            Layer::Welcome => include_bytes!("../../assets/onboarding/welcome.png"),
            Layer::Done => include_bytes!("../../assets/onboarding/done.png"),
            Layer::Mosque => include_bytes!("../../assets/onboarding/mosque.png"),
            Layer::GlobeUnder => include_bytes!("../../assets/onboarding/globe_under.png"),
            Layer::GlobeOver => include_bytes!("../../assets/onboarding/globe_over.png"),
            Layer::Plaza => include_bytes!("../../assets/onboarding/plaza.png"),
            Layer::Minaret => include_bytes!("../../assets/onboarding/minaret.png"),
        }
    }

    /// Where the layer sits: (x, y, width, height).
    pub fn rect(self) -> Rect {
        let (x, y, w, h) = match self {
            Layer::Welcome | Layer::Done => (0.0, 0.0, 880.0, 580.0),
            Layer::Mosque => (471.0, 76.0, 409.0, 504.0),
            Layer::GlobeUnder => (509.0, 0.0, 371.0, 525.0),
            Layer::GlobeOver => (579.0, 69.0, 301.0, 383.0),
            Layer::Plaza => (585.0, 105.0, 295.0, 390.0),
            Layer::Minaret => (679.0, 205.0, 46.0, 163.0),
        };
        Rect::new(x, y, w, h)
    }
}

/// The layers as bitmaps for the current render target and scale, each
/// decoded the first time it is drawn.
pub struct Cache {
    gen: u32,
    scale: f32,
    maps: [Option<ID2D1Bitmap>; LAYERS],
    tried: [bool; LAYERS],
}

impl Cache {
    pub fn new() -> Cache {
        Cache {
            gen: u32::MAX,
            scale: 0.0,
            maps: Default::default(),
            tried: [false; LAYERS],
        }
    }

    /// Draw `layer` shifted `dx` sideways.
    pub fn draw(&mut self, g: &mut Gfx, layer: Layer, dx: f32) {
        if self.gen != g.gen || self.scale != g.scale {
            *self = Cache {
                gen: g.gen,
                scale: g.scale,
                ..Cache::new()
            };
        }
        let i = layer as usize;
        let r = layer.rect();
        if !self.tried[i] {
            self.tried[i] = true;
            let (pw, ph) = ((r.w * g.scale).round() as u32, (r.h * g.scale).round() as u32);
            self.maps[i] = decode_image(layer.bytes(), pw, ph).and_then(|px| g.make_bitmap(pw, ph, &px));
        }
        if let Some(bitmap) = &self.maps[i] {
            // Whole pixels, so the picture stays sharp at rest.
            let s = g.scale;
            let x = ((r.x + dx) * s).round() / s;
            let y = (r.y * s).round() / s;
            g.image_rr(bitmap, Rect::new(x, y, r.w, r.h), 0.0);
        }
    }
}

// ------------------------------------------------------------- the globe

/// The globe's centre and radius in the window.
pub const GLOBE: (f32, f32, f32) = (772.0, 262.0, 182.0);

/// Natural Earth's land at 1:110m, as rings of (longitude, latitude).
fn land() -> &'static [Vec<(f32, f32)>] {
    static LAND: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();
    LAND.get_or_init(|| {
        const BIN: &[u8] = include_bytes!("../../assets/onboarding/land.bin");
        let u32_at = |o: usize| BIN.get(o..o + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])) as usize;
        let i16_at = |o: usize| BIN.get(o..o + 2).map_or(0, |b| i16::from_le_bytes([b[0], b[1]])) as f32 / 100.0;
        let mut rings = Vec::new();
        let mut o = 4;
        for _ in 0..u32_at(0) {
            let n = u32_at(o);
            o += 4;
            rings.push((0..n).map(|i| (i16_at(o + i * 4), i16_at(o + i * 4 + 2))).collect());
            o += n * 4;
        }
        rings
    })
}

/// Orthographic projection onto a globe of radius `r` at (cx, cy) facing
/// (lat0, lon0), in degrees. Points on the far side come back on the rim,
/// with false.
fn project(cx: f32, cy: f32, r: f32, lat0: f32, lon0: f32, lat: f32, lon: f32) -> ((f32, f32), bool) {
    let (p0, p) = (lat0.to_radians(), lat.to_radians());
    let dl = (lon - lon0).to_radians();
    let cos_c = p0.sin() * p.sin() + p0.cos() * p.cos() * dl.cos();
    let x = p.cos() * dl.sin();
    let y = p0.cos() * p.sin() - p0.sin() * p.cos() * dl.cos();
    if cos_c >= 0.0 {
        ((cx + r * x, cy - r * y), true)
    } else {
        let len = (x * x + y * y).sqrt().max(1e-6);
        ((cx + r * x / len, cy - r * y / len), false)
    }
}

/// A projected ring without the runs of near-identical points that the
/// far side leaves on the rim, which some renderers stroke as spikes.
fn tidy(pts: impl Iterator<Item = (f32, f32)>) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    for p in pts {
        if out.last().map_or(true, |q| (p.0 - q.0).abs() + (p.1 - q.1).abs() > 0.3) {
            out.push(p);
        }
    }
    out
}

/// The land that faces the viewer, projected.
fn land_rings(cx: f32, cy: f32, r: f32, lat0: f32, lon0: f32) -> Vec<Vec<(f32, f32)>> {
    land()
        .iter()
        .filter_map(|ring| {
            let pts: Vec<((f32, f32), bool)> = ring.iter().map(|&(lon, lat)| project(cx, cy, r, lat0, lon0, lat, lon)).collect();
            pts.iter().any(|p| p.1).then(|| tidy(pts.into_iter().map(|p| p.0)))
        })
        .collect()
}

/// Lines of latitude and longitude every 15 degrees, as path data, only
/// where they face the viewer.
fn graticule(cx: f32, cy: f32, r: f32, lat0: f32, lon0: f32) -> String {
    let mut out = String::new();
    let mut line = |pts: &mut dyn Iterator<Item = (f32, f32)>| {
        let mut pen = false;
        for (lat, lon) in pts {
            let ((x, y), front) = project(cx, cy, r, lat0, lon0, lat, lon);
            if front {
                out.push_str(&format!("{}{x:.1} {y:.1}", if pen { "L" } else { "M" }));
            }
            pen = front;
        }
    };
    for k in (-180..180).step_by(15) {
        line(&mut (-80..=80).step_by(4).map(|lat| (lat as f32, k as f32)));
    }
    for k in (-75..=75).step_by(15) {
        line(&mut (-180..=180).step_by(4).map(|lon| (k as f32, lon as f32)));
    }
    out
}

/// A circle as path data.
fn circle_path(cx: f32, cy: f32, r: f32) -> String {
    format!(
        "M{} {}A{r} {r} 0 1 0 {} {}A{r} {r} 0 1 0 {} {}Z",
        cx - r,
        cy,
        cx + r,
        cy,
        cx - r,
        cy
    )
}

/// The globe facing (lat0, lon0), with a pin at `pin` (lat, lon).
pub fn globe(g: &mut Gfx, art: &mut Cache, dx: f32, lat0: f32, lon0: f32, pin: Option<(f32, f32)>) {
    let (cx, cy, r) = GLOBE;
    let cx = cx + dx;
    art.draw(g, Layer::GlobeUnder, dx);
    let clip = g.svg_path(&circle_path(cx, cy, r), 0.0, 0.0, 1.0);
    g.push_layer(clip.as_ref(), 1.0);

    // Lines of latitude and longitude, faintly.
    if let Some(geo) = g.svg_path(&graticule(cx, cy, r, lat0, lon0), 0.0, 0.0, 1.0) {
        g.stroke_soft(&geo, LIME.with_a(0.06), 0.7);
    }

    // The land: a lighter copy a little up and to the left lights the
    // coasts that face the light, then the land itself.
    let rings = land_rings(cx, cy, r, lat0, lon0);
    let lit: Vec<Vec<(f32, f32)>> = rings
        .iter()
        .map(|ring| ring.iter().map(|&(x, y)| (x - 0.7, y - 0.7)).collect())
        .collect();
    if let Some(geo) = g.rings_geometry(&lit) {
        g.fill_geometry(&geo, hex(0xAAE65A).with_a(0.4));
    }
    if let Some(geo) = g.rings_geometry(&rings) {
        g.fill_geometry_linear(
            &geo,
            (cx - r, cy - r),
            (cx + r, cy + r),
            &[(0.0, hex(0x3E7A2C)), (0.6, hex(0x21431D)), (1.0, hex(0x14261A))],
        );
    }
    g.pop_layer();

    // Light, shade and the rim, painted.
    art.draw(g, Layer::GlobeOver, dx);

    if let Some((lat, lon)) = pin {
        let ((px, py), front) = project(cx, cy, r, lat0, lon0, lat, lon);
        if front {
            g.glow(px, py, 24.0, 24.0, LIME.with_a(0.45));
            g.stroke_circle(px, py, 11.0, LIME.with_a(0.35), 1.0);
            g.circle(px, py, 6.0, hex(0xDFFF55));
            g.circle(px, py, 2.2, hex(0xFFFFFF).with_a(0.8));
        }
    }
}

/// Where the globe faces to show `pin` (lat, lon) up and to the left of
/// its middle, as in the mockup: (lat0, lon0).
pub fn globe_facing(pin: Option<(f32, f32)>) -> (f32, f32) {
    match pin {
        Some((lat, lon)) => ((lat - 23.5).clamp(-60.0, 60.0), lon + 10.0),
        None => (28.0, 10.0),
    }
}

// ---------------------------------------------------- the minaret's shadow

/// The minaret's outline as one ring, its base at (0, 0) and up being
/// negative: up the left side, over the finial and down the right.
const MINARET: [(f32, f32); 31] = [
    (-15.0, 0.0),
    (-15.0, -10.0),
    (-11.0, -12.0),
    (-9.5, -78.0),
    (-14.0, -80.0),
    (-14.0, -84.0),
    (-7.0, -84.0),
    (-6.5, -108.0),
    (-10.0, -110.0),
    (-10.0, -113.0),
    (-5.0, -113.0),
    (-5.0, -122.0),
    (-6.5, -122.0),
    (-0.8, -137.8),
    (-0.8, -147.0),
    (0.8, -147.0),
    (0.8, -137.8),
    (6.5, -122.0),
    (5.0, -122.0),
    (5.0, -113.0),
    (10.0, -113.0),
    (10.0, -110.0),
    (6.5, -108.0),
    (7.0, -84.0),
    (14.0, -84.0),
    (14.0, -80.0),
    (9.5, -78.0),
    (11.0, -12.0),
    (15.0, -10.0),
    (15.0, 0.0),
    (-15.0, 0.0),
];

/// The minaret's base and the plaza it stands on (centre and radii).
const BASE: (f32, f32) = (700.0, 360.0);
const PLAZA: (f32, f32, f32, f32) = (752.0, 385.0, 160.0, 62.0);

/// The Asr scene: the lit plaza, the minaret and its shadow, `length`
/// times the minaret's height (0 is no shadow yet).
pub fn minaret(g: &mut Gfx, art: &mut Cache, dx: f32, length: f32) {
    art.draw(g, Layer::Plaza, dx);
    if length > 0.001 {
        // The shadow lies on the plaza, falling away from the light at
        // the upper left: each height up becomes a step right and down.
        let (bx, by) = (BASE.0 + dx, BASE.1);
        let (c, d) = (-0.52 * length, -0.20 * length);
        // Its width lies across that direction on the ground, which the
        // plaza's tilt shortens.
        let (wx, wy) = (0.80, -0.32);
        let rings = vec![MINARET.iter().map(|&(x, y)| (bx + wx * x + c * y, by + wy * x + d * y)).collect::<Vec<_>>()];
        let (px, py, rx, ry) = PLAZA;
        let clip = g.svg_path(
            &format!(
                "M{} {py}A{rx} {ry} 0 1 0 {} {py}A{rx} {ry} 0 1 0 {} {py}Z",
                px + dx - rx,
                px + dx + rx,
                px + dx - rx
            ),
            0.0,
            0.0,
            1.0,
        );
        g.push_layer(clip.as_ref(), (length / 0.25).min(1.0));
        // A soft edge: the shadow a touch wider at low strength, then the
        // shadow itself.
        for (nudge, alpha) in [(-0.8, 0.22), (0.8, 0.22), (0.0, 0.62)] {
            let moved: Vec<Vec<(f32, f32)>> = rings.iter().map(|ring| ring.iter().map(|&(x, y)| (x + nudge, y)).collect()).collect();
            if let Some(geo) = g.rings_geometry(&moved) {
                g.fill_geometry(&geo, hex(0x061008).with_a(alpha));
            }
        }
        g.pop_layer();
    }
    art.draw(g, Layer::Minaret, dx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bbox_of(draw: impl Fn(&mut Gfx)) -> Option<(i32, i32, i32, i32)> {
        let mut g = Gfx::new(880, 580).unwrap();
        g.begin(1.0);
        draw(&mut g);
        g.end_offscreen();
        g.bbox()
    }

    #[test]
    fn the_land_and_its_lines_stay_on_the_globe() {
        let (cx, cy, r) = GLOBE;
        for (lat0, lon0) in [
            globe_facing(None),
            globe_facing(Some((-33.9, 151.2))),
            globe_facing(Some((21.4, 39.8))),
        ] {
            let shape = bbox_of(|g| {
                let geo = g.rings_geometry(&land_rings(cx, cy, r, lat0, lon0)).unwrap();
                g.fill_geometry(&geo, LIME);
                let geo = g.svg_path(&graticule(cx, cy, r, lat0, lon0), 0.0, 0.0, 1.0).unwrap();
                g.stroke_soft(&geo, LIME, 0.7);
            });
            let (x0, y0, x1, y1) = shape.unwrap();
            let fits = |v: i32, lo: f32, hi: f32| v as f32 >= lo - 2.0 && v as f32 <= hi + 2.0;
            assert!(
                fits(x0, cx - r, cx + r) && fits(x1, cx - r, cx + r) && fits(y0, cy - r, cy + r) && fits(y1, cy - r, cy + r),
                "{shape:?}"
            );
        }
    }
}
