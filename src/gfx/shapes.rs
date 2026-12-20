//! Filled and stroked shapes, paths and the notch silhouettes.
//!
//! Angles follow a clock face: 0 is 12 o'clock and positive sweeps run
//! clockwise on screen.

use std::f32::consts::{PI, TAU};

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

use super::{d2d_color, d2d_rect, point, Color, Edge, Gfx, Rect};

/// Point on a circle of radius (rx, ry) at clock angle `a`.
fn on_clock(cx: f32, cy: f32, rx: f32, ry: f32, a: f32) -> D2D_POINT_2F {
    point(cx + rx * a.sin(), cy - ry * a.cos())
}

fn arc_to(end: D2D_POINT_2F, rx: f32, ry: f32, clockwise: bool, large: bool) -> D2D1_ARC_SEGMENT {
    D2D1_ARC_SEGMENT {
        point: end,
        size: D2D_SIZE_F { width: rx, height: ry },
        rotationAngle: 0.0,
        sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
        arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
    }
}

fn quad(control: D2D_POINT_2F, end: D2D_POINT_2F) -> D2D1_QUADRATIC_BEZIER_SEGMENT {
    D2D1_QUADRATIC_BEZIER_SEGMENT { point1: control, point2: end }
}

/// Maps edge-local coordinates (u along the edge, v away from it) inside
/// `r` to canvas coordinates, for shapes that hug any screen edge.
fn edge_mapper(r: Rect, edge: Edge) -> impl Fn(f32, f32) -> D2D_POINT_2F {
    move |u, v| match edge {
        Edge::Top => point(r.x + u, r.y + v),
        Edge::Bottom => point(r.x + u, r.b() - v),
        Edge::Left => point(r.x + v, r.y + u),
        Edge::Right => point(r.r() - v, r.y + u),
    }
}

/// (length along the edge, depth away from it) of `r` on `edge`.
fn edge_extent(r: Rect, edge: Edge) -> (f32, f32) {
    if edge.vertical() {
        (r.h, r.w)
    } else {
        (r.w, r.h)
    }
}

impl Gfx {
    /// Build a path geometry; `draw` adds figures to the sink.
    pub(super) fn build(&self, draw: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry> {
        unsafe {
            let geometry = self.factory.CreatePathGeometry().ok()?;
            let sink = geometry.Open().ok()?;
            draw(&sink);
            sink.Close().ok()?;
            Some(geometry)
        }
    }

    fn stroke_rounded(&mut self, geometry: &ID2D1PathGeometry, c: Color, width: f32) {
        self.paint(c);
        unsafe { self.target.DrawGeometry(geometry, &self.brush, width, self.round.as_ref()) };
    }

    // ------------------------------------------------------- rectangles

    pub fn fill_rect(&mut self, r: Rect, c: Color) {
        self.paint(c);
        unsafe { self.target.FillRectangle(&d2d_rect(r), &self.brush) };
    }

    pub fn fill_rr(&mut self, r: Rect, radius: f32, c: Color) {
        self.paint(c);
        let shape = D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: radius, radiusY: radius };
        unsafe { self.target.FillRoundedRectangle(&shape, &self.brush) };
    }

    pub fn stroke_rr(&mut self, r: Rect, radius: f32, c: Color, width: f32) {
        self.paint(c);
        let shape = D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawRoundedRectangle(&shape, &self.brush, width, None) };
    }

    /// A linear brush from `c0` at `from` to `c1` at `to` (DIP points).
    fn linear_brush(&self, from: (f32, f32), to: (f32, f32), c0: Color, c1: Color) -> Option<ID2D1LinearGradientBrush> {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: d2d_color(c0, self.alpha) },
            D2D1_GRADIENT_STOP { position: 1.0, color: d2d_color(c1, self.alpha) },
        ];
        unsafe {
            let stops = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: point(from.0, from.1), endPoint: point(to.0, to.1) };
            self.target.CreateLinearGradientBrush(&line, None, &stops).ok()
        }
    }

    pub fn fill_rr_gradient(&mut self, r: Rect, radius: f32, from: (f32, f32), to: (f32, f32), c0: Color, c1: Color) {
        match self.linear_brush(from, to, c0, c1) {
            Some(brush) => {
                let shape = D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: radius, radiusY: radius };
                unsafe { self.target.FillRoundedRectangle(&shape, &brush) };
            }
            None => self.fill_rr(r, radius, c0.lerp(c1, 0.5)),
        }
    }

    // ---------------------------------------------------------- circles

    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Color) {
        self.paint(c);
        let shape = D2D1_ELLIPSE { point: point(cx, cy), radiusX: rx, radiusY: ry };
        unsafe { self.target.FillEllipse(&shape, &self.brush) };
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        self.ellipse(cx, cy, r, r, c);
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, c: Color, width: f32) {
        self.paint(c);
        let shape = D2D1_ELLIPSE { point: point(cx, cy), radiusX: r, radiusY: r };
        unsafe { self.target.DrawEllipse(&shape, &self.brush, width, None) };
    }

    /// A soft light: `c` in the middle fading to nothing at the rim.
    pub fn glow(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Color) {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: d2d_color(c, self.alpha) },
            D2D1_GRADIENT_STOP { position: 0.5, color: d2d_color(c.mul_a(0.35), self.alpha) },
            D2D1_GRADIENT_STOP { position: 1.0, color: d2d_color(c.with_a(0.0), self.alpha) },
        ];
        let shape = D2D1_ELLIPSE { point: point(cx, cy), radiusX: rx, radiusY: ry };
        let brush = unsafe {
            self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).and_then(|stops| {
                let shape_props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: point(cx, cy),
                    gradientOriginOffset: point(0.0, 0.0),
                    radiusX: rx,
                    radiusY: ry,
                };
                self.target.CreateRadialGradientBrush(&shape_props, None, &stops)
            })
        };
        match brush {
            Ok(brush) => unsafe { self.target.FillEllipse(&shape, &brush) },
            Err(_) => self.ellipse(cx, cy, rx * 0.5, ry * 0.5, c.mul_a(0.3)),
        }
    }

    // ------------------------------------------------------ lines, arcs

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, c: Color, width: f32) {
        self.paint(c);
        unsafe { self.target.DrawLine(point(x1, y1), point(x2, y2), &self.brush, width, None) };
    }

    /// Stroke part of a circle from clock angle `a0` through `sweep`.
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, sweep: f32, c: Color, width: f32) {
        self.ellipse_arc(cx, cy, r, r, a0, sweep, c, width);
    }

    /// Stroke part of an ellipse from clock angle `a0` through `sweep`
    /// (one full turn at most), with round caps.
    pub fn ellipse_arc(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, sweep: f32, c: Color, width: f32) {
        if sweep.abs() < 1e-3 || rx <= 0.0 || ry <= 0.0 {
            return;
        }
        // A full turn would end where it starts, which an arc segment
        // cannot express; stop just short of it.
        let sweep = sweep.clamp(-(TAU - 1e-4), TAU - 1e-4);
        let start = on_clock(cx, cy, rx, ry, a0);
        let end = on_clock(cx, cy, rx, ry, a0 + sweep);
        let path = self.build(|s| unsafe {
            s.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&arc_to(end, rx, ry, sweep > 0.0, sweep.abs() > PI));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let Some(path) = path {
            self.stroke_rounded(&path, c, width);
        }
    }

    // ------------------------------------------------------------ paths

    pub fn polygon(&mut self, pts: &[(f32, f32)], c: Color) {
        let Some((first, rest)) = pts.split_first() else { return };
        if rest.len() < 2 {
            return;
        }
        let path = self.build(|s| unsafe {
            s.BeginFigure(point(first.0, first.1), D2D1_FIGURE_BEGIN_FILLED);
            for p in rest {
                s.AddLine(point(p.0, p.1));
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let Some(path) = path {
            self.fill_geometry(&path, c);
        }
    }

    /// A line through `pts`, its corners rounded off (each point becomes a
    /// curve's control, the curves meeting halfway between points), with
    /// round caps.
    pub fn smooth_line(&mut self, pts: &[(f32, f32)], c: Color, width: f32) {
        let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else { return };
        if pts.len() < 2 {
            return;
        }
        let mid = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let path = self.build(|s| unsafe {
            s.BeginFigure(point(first.0, first.1), D2D1_FIGURE_BEGIN_HOLLOW);
            for pair in pts[1..].windows(2) {
                let end = mid(pair[0], pair[1]);
                s.AddQuadraticBezier(&quad(point(pair[0].0, pair[0].1), point(end.0, end.1)));
            }
            s.AddLine(point(last.0, last.1));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let Some(path) = path {
            self.stroke_rounded(&path, c, width);
        }
    }

    /// A run of quadratic curves, each (control, end), from `start`.
    pub fn quad_path(&self, start: (f32, f32), segments: &[((f32, f32), (f32, f32))], closed: bool) -> Option<ID2D1PathGeometry> {
        self.build(|s| unsafe {
            s.BeginFigure(point(start.0, start.1), if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            for &(control, end) in segments {
                s.AddQuadraticBezier(&quad(point(control.0, control.1), point(end.0, end.1)));
            }
            s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        })
    }

    pub fn fill_geometry(&mut self, geometry: &ID2D1PathGeometry, c: Color) {
        self.paint(c);
        unsafe { self.target.FillGeometry(geometry, &self.brush, None) };
    }

    pub fn stroke_geometry(&mut self, geometry: &ID2D1PathGeometry, c: Color, width: f32) {
        self.paint(c);
        unsafe { self.target.DrawGeometry(geometry, &self.brush, width, None) };
    }

    pub fn fill_geometry_gradient(&mut self, geometry: &ID2D1PathGeometry, from: (f32, f32), to: (f32, f32), c0: Color, c1: Color) {
        match self.linear_brush(from, to, c0, c1) {
            Some(brush) => unsafe { self.target.FillGeometry(geometry, &brush, None) },
            None => self.fill_geometry(geometry, c0.lerp(c1, 0.5)),
        }
    }

    // ---------------------------------------------------------- symbols

    /// A crescent of radius `r` whose horns point right, turned by `tilt`
    /// radians clockwise.
    pub fn crescent(&mut self, cx: f32, cy: f32, r: f32, tilt: f32, c: Color) {
        let (sin, cos) = tilt.sin_cos();
        let turn = |x: f32, y: f32| point(cx + x * cos - y * sin, cy + x * sin + y * cos);
        let (top, left, bottom) = (turn(0.0, -r), turn(-r, 0.0), turn(0.0, r));
        let path = self.build(|s| unsafe {
            s.BeginFigure(top, D2D1_FIGURE_BEGIN_FILLED);
            // Back of the moon: two quarter turns round the left side.
            s.AddArc(&arc_to(left, r, r, false, false));
            s.AddArc(&arc_to(bottom, r, r, false, false));
            // Inner edge: a wider circle curving back up to the top horn.
            s.AddArc(&arc_to(top, r * 1.25, r * 1.25, true, false));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let Some(path) = path {
            self.fill_geometry(&path, c);
        }
    }

    /// An outlined cog with eight square teeth and a hub, so the settings
    /// button never reads as a sun at small sizes.
    pub fn gear(&mut self, cx: f32, cy: f32, r: f32, c: Color, width: f32) {
        const TEETH: usize = 8;
        let root = r * 0.74;
        let step = TAU / TEETH as f32;
        let mut outline = Vec::with_capacity(TEETH * 4);
        for k in 0..TEETH {
            let mid = k as f32 * step;
            // Teeth narrow slightly toward their tips.
            for (offset, radius) in [(-0.27, root), (-0.2, r), (0.2, r), (0.27, root)] {
                outline.push(on_clock(cx, cy, radius, radius, mid + offset * step));
            }
        }
        let path = self.build(|s| unsafe {
            s.BeginFigure(outline[0], D2D1_FIGURE_BEGIN_HOLLOW);
            for p in &outline[1..] {
                s.AddLine(*p);
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let Some(path) = path {
            self.stroke_geometry(&path, c, width);
        }
        self.stroke_circle(cx, cy, r * 0.32, c, width);
    }

    // ---------------------------------------------------- notch shapes

    /// The open notch: flush with the screen `edge`, rounded corners on the
    /// side facing the desktop, and two small concave flares where it meets
    /// the edge so it looks poured out of the bezel.
    pub fn notch_geometry(&self, r: Rect, radius: f32, flare: f32, edge: Edge) -> Option<ID2D1PathGeometry> {
        let (len, depth) = edge_extent(r, edge);
        let radius = radius.clamp(0.0, (depth * 0.5).min(len * 0.5));
        let at = edge_mapper(r, edge);
        // Top and Right map without mirroring; the others flip the turn.
        let clockwise = matches!(edge, Edge::Bottom | Edge::Left);
        self.build(|s| unsafe {
            s.BeginFigure(at(-flare, 0.0), D2D1_FIGURE_BEGIN_FILLED);
            s.AddQuadraticBezier(&quad(at(0.0, 0.0), at(0.0, flare)));
            s.AddLine(at(0.0, depth - radius));
            s.AddArc(&arc_to(at(radius, depth), radius, radius, clockwise, false));
            s.AddLine(at(len - radius, depth));
            s.AddArc(&arc_to(at(len, depth - radius), radius, radius, clockwise, false));
            s.AddLine(at(len, flare));
            s.AddQuadraticBezier(&quad(at(len, 0.0), at(len + flare, 0.0)));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })
    }

    /// The resting triangle: a low, softly curved point from the edge down
    /// to a rounded tip, with its base `overhang` wider on each side.
    pub fn pointed_notch_geometry(&self, r: Rect, overhang: f32, edge: Edge) -> Option<ID2D1PathGeometry> {
        let (len, depth) = edge_extent(r, edge);
        let at = edge_mapper(r, edge);
        let tip = 6.0f32.min(depth / 3.0).min(len / 8.0);
        let mid = len * 0.5;
        self.build(|s| unsafe {
            s.BeginFigure(at(-overhang, 0.0), D2D1_FIGURE_BEGIN_FILLED);
            s.AddQuadraticBezier(&quad(at(len * 0.15, depth * 0.3), at(mid - tip, depth - tip)));
            s.AddQuadraticBezier(&quad(at(mid, depth + 0.5), at(mid + tip, depth - tip)));
            s.AddQuadraticBezier(&quad(at(len * 0.85, depth * 0.3), at(len + overhang, 0.0)));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        })
    }
}
