//! Paths written as SVG path data, gradients with several stops, and
//! soft glows, for the drawings the onboarding window keeps as text.

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

use super::{d2d_color, d2d_rect, point, Color, Gfx, Rect};

/// Reads the commands and numbers of SVG path data.
struct Tokens<'a> {
    s: &'a [u8],
    i: usize,
}

impl Tokens<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b',' | b'\n' | b'\t' | b'\r') {
            self.i += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }

    /// A number follows (as opposed to a command or the end).
    fn more(&mut self) -> bool {
        self.skip();
        self.s
            .get(self.i)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    }

    fn number(&mut self) -> f32 {
        self.skip();
        let start = self.i;
        if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or(0.0)
    }

    /// An arc's one-digit flag, which may be written with no separator.
    fn flag(&mut self) -> bool {
        self.skip();
        let on = self.s.get(self.i) == Some(&b'1');
        if self.i < self.s.len() {
            self.i += 1;
        }
        on
    }
}

impl Gfx {
    /// Geometry from SVG path data (M, L, H, V, C, S, Q, T, A and Z,
    /// either case), scaled by `k` and moved to (x, y).
    pub fn svg_path(&self, d: &str, x: f32, y: f32, k: f32) -> Option<ID2D1PathGeometry> {
        let at = |px: f32, py: f32| point(x + px * k, y + py * k);
        self.build(|sink| unsafe {
            let mut t = Tokens { s: d.as_bytes(), i: 0 };
            let (mut cx, mut cy) = (0.0f32, 0.0f32);
            let (mut sx, mut sy) = (0.0f32, 0.0f32);
            let mut open = false;
            let mut cmd = b'M';
            // The last curve's second control point, which S and T mirror;
            // None when the last segment was not that kind of curve.
            let mut cubic: Option<(f32, f32)> = None;
            let mut quadratic: Option<(f32, f32)> = None;
            loop {
                if let Some(c) = t.command() {
                    cmd = c;
                } else if !t.more() {
                    break;
                }
                let rel = cmd.is_ascii_lowercase();
                let (last_cubic, last_quad) = (cubic.take(), quadratic.take());
                let mirror = |c: Option<(f32, f32)>, cx: f32, cy: f32| c.map_or((cx, cy), |(x, y)| (2.0 * cx - x, 2.0 * cy - y));
                let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
                let ensure = |open: &mut bool, cx: f32, cy: f32| {
                    if !*open {
                        sink.BeginFigure(at(cx, cy), D2D1_FIGURE_BEGIN_FILLED);
                        *open = true;
                    }
                };
                match cmd.to_ascii_uppercase() {
                    b'M' => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                            open = false;
                        }
                        cx = ox + t.number();
                        cy = oy + t.number();
                        (sx, sy) = (cx, cy);
                        ensure(&mut open, cx, cy);
                        // Pairs after a move are lines.
                        cmd = if rel { b'l' } else { b'L' };
                    }
                    b'L' => {
                        ensure(&mut open, cx, cy);
                        cx = ox + t.number();
                        cy = oy + t.number();
                        sink.AddLine(at(cx, cy));
                    }
                    b'H' => {
                        ensure(&mut open, cx, cy);
                        cx = ox + t.number();
                        sink.AddLine(at(cx, cy));
                    }
                    b'V' => {
                        ensure(&mut open, cx, cy);
                        cy = oy + t.number();
                        sink.AddLine(at(cx, cy));
                    }
                    b'C' | b'S' => {
                        ensure(&mut open, cx, cy);
                        let (x1, y1) =
                            if cmd.to_ascii_uppercase() == b'S' { mirror(last_cubic, cx, cy) } else { (ox + t.number(), oy + t.number()) };
                        let (x2, y2) = (ox + t.number(), oy + t.number());
                        cx = ox + t.number();
                        cy = oy + t.number();
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: at(x1, y1),
                            point2: at(x2, y2),
                            point3: at(cx, cy),
                        });
                        cubic = Some((x2, y2));
                    }
                    b'Q' | b'T' => {
                        ensure(&mut open, cx, cy);
                        let (x1, y1) =
                            if cmd.to_ascii_uppercase() == b'T' { mirror(last_quad, cx, cy) } else { (ox + t.number(), oy + t.number()) };
                        cx = ox + t.number();
                        cy = oy + t.number();
                        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                            point1: at(x1, y1),
                            point2: at(cx, cy),
                        });
                        quadratic = Some((x1, y1));
                    }
                    b'A' => {
                        ensure(&mut open, cx, cy);
                        let (rx, ry, rot) = (t.number(), t.number(), t.number());
                        let (large, sweep) = (t.flag(), t.flag());
                        cx = ox + t.number();
                        cy = oy + t.number();
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: at(cx, cy),
                            size: D2D_SIZE_F {
                                width: rx * k,
                                height: ry * k,
                            },
                            rotationAngle: rot,
                            sweepDirection: if sweep {
                                D2D1_SWEEP_DIRECTION_CLOCKWISE
                            } else {
                                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                            },
                            arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                        });
                    }
                    b'Z' => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            open = false;
                        }
                        (cx, cy) = (sx, sy);
                        if !t.more() {
                            continue;
                        }
                        // Stray numbers after a close: start a line from here.
                        cmd = b'L';
                    }
                    _ => break,
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
        })
    }

    /// Closed polygons, one figure each, as one geometry.
    pub fn rings_geometry(&self, rings: &[Vec<(f32, f32)>]) -> Option<ID2D1PathGeometry> {
        self.build(|sink| unsafe {
            for ring in rings.iter().filter(|r| r.len() >= 3) {
                sink.BeginFigure(point(ring[0].0, ring[0].1), D2D1_FIGURE_BEGIN_FILLED);
                for p in &ring[1..] {
                    sink.AddLine(point(p.0, p.1));
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
        })
    }

    /// Stroke with round caps and joins, as icons are drawn.
    pub fn stroke_soft(&mut self, geometry: &ID2D1PathGeometry, c: Color, width: f32) {
        self.paint(c);
        unsafe { self.target.DrawGeometry(geometry, &self.brush, width, self.rounded.as_ref()) };
    }

    /// A 24-unit line icon drawn into `r`: each part is path data and
    /// whether it is also filled.
    pub fn line_icon(&mut self, parts: &[(&str, bool)], r: Rect, c: Color, width: f32) {
        let k = r.w / 24.0;
        for &(d, filled) in parts {
            if let Some(geo) = self.svg_path(d, r.x, r.y, k) {
                if filled {
                    self.fill_geometry(&geo, c);
                }
                self.stroke_soft(&geo, c, width * k);
            }
        }
    }

    fn stops(&self, stops: &[(f32, Color)]) -> Option<ID2D1GradientStopCollection> {
        let stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(position, c)| D2D1_GRADIENT_STOP {
                position,
                color: d2d_color(c, self.alpha),
            })
            .collect();
        unsafe {
            self.target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()
        }
    }

    fn linear(&self, from: (f32, f32), to: (f32, f32), stops: &[(f32, Color)]) -> Option<ID2D1LinearGradientBrush> {
        let stops = self.stops(stops)?;
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: point(from.0, from.1),
            endPoint: point(to.0, to.1),
        };
        unsafe { self.target.CreateLinearGradientBrush(&line, None, &stops).ok() }
    }

    fn radial(&self, c: (f32, f32), rx: f32, ry: f32, stops: &[(f32, Color)]) -> Option<ID2D1RadialGradientBrush> {
        let stops = self.stops(stops)?;
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: point(c.0, c.1),
            gradientOriginOffset: point(0.0, 0.0),
            radiusX: rx,
            radiusY: ry,
        };
        unsafe { self.target.CreateRadialGradientBrush(&props, None, &stops).ok() }
    }

    /// A rounded rectangle filled with a linear gradient of several stops.
    pub fn fill_rr_linear(&mut self, r: Rect, radius: f32, from: (f32, f32), to: (f32, f32), stops: &[(f32, Color)]) {
        if let Some(brush) = self.linear(from, to, stops) {
            let shape = D2D1_ROUNDED_RECT {
                rect: d2d_rect(r),
                radiusX: radius,
                radiusY: radius,
            };
            unsafe { self.target.FillRoundedRectangle(&shape, &brush) };
        }
    }

    /// A rectangle filled with an elliptical gradient centred on `c`.
    pub fn fill_rect_radial(&mut self, r: Rect, c: (f32, f32), rx: f32, ry: f32, stops: &[(f32, Color)]) {
        if let Some(brush) = self.radial(c, rx, ry, stops) {
            unsafe { self.target.FillRectangle(&d2d_rect(r), &brush) };
        }
    }

    /// A geometry filled with a linear gradient of several stops.
    pub fn fill_geometry_linear(&mut self, geometry: &ID2D1PathGeometry, from: (f32, f32), to: (f32, f32), stops: &[(f32, Color)]) {
        if let Some(brush) = self.linear(from, to, stops) {
            unsafe { self.target.FillGeometry(geometry, &brush, None) };
        }
    }

    /// A soft light around a rounded rectangle, fading out over `spread`,
    /// as a blurred shadow would.
    pub fn halo_rr(&mut self, r: Rect, radius: f32, c: Color, spread: f32) {
        let steps = 8;
        for i in 0..steps {
            let t = (i as f32 + 0.5) / steps as f32;
            let grow = spread * t;
            let a = (1.0 - t) * (1.0 - t);
            self.stroke_rr(
                r.inset(-grow),
                radius + grow,
                c.mul_a(a / steps as f32 * 2.2),
                spread / steps as f32 + 0.5,
            );
        }
    }

    /// A soft light around a circle's rim, fading out over `spread` on
    /// both sides of it.
    pub fn halo_ring(&mut self, cx: f32, cy: f32, r: f32, c: Color, spread: f32) {
        let steps = 8;
        for i in 0..steps {
            let t = (i as f32 + 0.5) / steps as f32;
            let a = (1.0 - t) * (1.0 - t) / steps as f32 * 2.2;
            let w = spread / steps as f32 + 0.5;
            self.stroke_circle(cx, cy, r + spread * t, c.mul_a(a), w);
            self.stroke_circle(cx, cy, (r - spread * t).max(0.5), c.mul_a(a * 0.6), w);
        }
    }
}
