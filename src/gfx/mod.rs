//! Waqt's 2D renderer.
//!
//! Each surface draws with Direct2D into a 32-bit top-down DIB section and
//! is then handed to Windows in one go: `end_and_present` for layered
//! windows (per-pixel alpha, fully clear pixels let clicks through),
//! `end_and_blit` for ordinary windows, `end_offscreen` for tests and
//! renders that only read the pixels back.
//!
//! Callers work in DIPs; `begin(scale)` maps them to physical pixels.

mod geom;
mod image;
mod palette;
mod path;
mod shapes;
mod text;

use std::collections::HashMap;

use windows::core::{Interface, Result, HRESULT};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{COLORREF, D2DERR_RECREATE_TARGET, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

pub use geom::{hex, Color, Rect};
pub use image::decode_image;
pub use palette::{col, glyph};
pub use text::{Align, Font, Weight};

pub use crate::store::Edge;

/// The bitmap Direct2D draws into, selected into its own memory DC.
/// The bitmap can be larger than the frame: it only grows (and is freed by
/// asking for 1 x 1), so a window resized every frame (a live resize, the
/// Dock growing into the window) reuses one allocation instead of making a
/// new one each time, which is what made those motions stutter.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    replaced: HGDIOBJ,
    bits: *mut u8,
    /// Allocated size in pixels; rows are `cap.0 * 4` bytes apart.
    cap: (i32, i32),
}

impl Canvas {
    fn new() -> Canvas {
        Canvas { dc: unsafe { CreateCompatibleDC(None) }, bitmap: HBITMAP::default(), replaced: HGDIOBJ::default(), bits: std::ptr::null_mut(), cap: (0, 0) }
    }

    /// Swap in a fresh `w` x `h` bitmap, releasing the previous one.
    fn reallocate(&mut self, w: i32, h: i32) -> Result<()> {
        self.release();
        let info = bgra_bitmap_info(w, h);
        let mut bits = std::ptr::null_mut();
        unsafe {
            self.bitmap = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            self.replaced = SelectObject(self.dc, self.bitmap);
        }
        self.bits = bits.cast();
        self.cap = (w, h);
        Ok(())
    }

    /// Make room for a `w` x `h` frame.
    fn fit(&mut self, w: i32, h: i32) -> Result<()> {
        let (cw, ch) = self.cap;
        if w <= 1 && h <= 1 {
            // A request to free the memory.
            return if (cw, ch) == (1, 1) { Ok(()) } else { self.reallocate(1, 1) };
        }
        if w <= cw && h <= ch {
            return Ok(());
        }
        // Growing step by step (a window being resized): leave room so the
        // next steps fit without another allocation.
        let grow = |need: i32, have: i32| if need <= have { have } else if have > 1 { (need + need / 4 + 63) & !63 } else { need };
        self.reallocate(grow(w, cw), grow(h, ch))
    }

    fn release(&mut self) {
        if !self.bitmap.is_invalid() {
            unsafe {
                SelectObject(self.dc, self.replaced);
                let _ = DeleteObject(self.bitmap);
            }
            self.bitmap = HBITMAP::default();
            self.bits = std::ptr::null_mut();
            self.cap = (0, 0);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        self.release();
        unsafe {
            let _ = DeleteDC(self.dc);
        }
    }
}

pub struct Gfx {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    /// Round line caps, made once.
    round: Option<ID2D1StrokeStyle>,
    /// Round caps and round joins, for line icons.
    rounded: Option<ID2D1StrokeStyle>,
    text_formats: HashMap<text::FormatKey, IDWriteTextFormat>,
    fonts: text::Fonts,
    canvas: Canvas,
    layers: Vec<ID2D1Layer>,
    /// The frame being drawn: device pixels per DIP, and an opacity 0..1
    /// that everything drawn is multiplied by.
    pub scale: f32,
    pub alpha: f32,
    /// The canvas size in device pixels.
    pub pw: i32,
    pub ph: i32,
    /// Goes up by one each time the render target is recreated. A bitmap
    /// made for an older value is stale and has to be made again.
    pub gen: u32,
    /// Why the last frame failed to finish, if it did.
    pub last_err: Option<HRESULT>,
}

fn d2d_color(c: Color, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a * alpha }
}

fn point(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

fn d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.r(), bottom: r.b() }
}

fn scaling(k: f32) -> Matrix3x2 {
    Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Describes a 32-bit BGRA bitmap of `w` x `h` pixels whose first row is
/// the top one (a DIB is bottom-up unless its height is negative).
pub fn bgra_bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    let mut info = BITMAPINFO::default();
    let header = &mut info.bmiHeader;
    header.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    (header.biWidth, header.biHeight) = (w, -h);
    (header.biPlanes, header.biBitCount) = (1, 32);
    header.biCompression = BI_RGB.0;
    info
}

/// The pixel layout every bitmap and target here uses.
pub fn premultiplied_bgra() -> D2D1_PIXEL_FORMAT {
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }
}

fn new_target(factory: &ID2D1Factory) -> Result<ID2D1DCRenderTarget> {
    // Premultiplied BGRA at 96 DPI: one DIP is one pixel until `begin`
    // scales it. Everything else stays at Direct2D's defaults.
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        pixelFormat: premultiplied_bgra(),
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    unsafe {
        let target = factory.CreateDCRenderTarget(&props)?;
        // ClearType needs an opaque background; layered windows are not.
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Ok(target)
    }
}

impl Gfx {
    /// Sets up Direct2D and DirectWrite with a canvas of `pw` by `ph`
    /// device pixels.
    pub fn new(pw: i32, ph: i32) -> Result<Gfx> {
        unsafe {
            let factory = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let target = new_target(&factory)?;
            let brush = target.CreateSolidColorBrush(&d2d_color(col::TEXT, 1.0), None)?;
            let caps = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() };
            let round = factory.CreateStrokeStyle(&caps, None).ok();
            let soft = D2D1_STROKE_STYLE_PROPERTIES { lineJoin: D2D1_LINE_JOIN_ROUND, ..caps };
            let rounded = factory.CreateStrokeStyle(&soft, None).ok();
            let fonts = text::Fonts::load(&dwrite);
            let mut gfx = Gfx {
                factory,
                dwrite,
                target,
                brush,
                round,
                rounded,
                text_formats: HashMap::new(),
                fonts,
                canvas: Canvas::new(),
                layers: Vec::new(),
                pw: 0,
                ph: 0,
                scale: 1.0,
                alpha: 1.0,
                gen: 0,
                last_err: None,
            };
            gfx.resize(pw, ph)?;
            Ok(gfx)
        }
    }

    /// Give the canvas a new pixel size (no-op when unchanged).
    pub fn resize(&mut self, pw: i32, ph: i32) -> Result<()> {
        if (pw, ph) == (self.pw, self.ph) {
            return Ok(());
        }
        self.canvas.fit(pw, ph)?;
        self.pw = pw;
        self.ph = ph;
        let area = RECT { left: 0, top: 0, right: pw, bottom: ph };
        unsafe { self.target.BindDC(self.canvas.dc, &area) }
    }

    /// Start a frame: clear to transparent and scale DIPs to pixels.
    pub fn begin(&mut self, scale: f32) {
        (self.alpha, self.scale) = (1.0, scale);
        unsafe {
            self.target.BeginDraw();
            self.target.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            self.target.SetTransform(&scaling(scale));
        }
    }

    /// Rotate what follows by `angle` radians (clockwise on screen) and
    /// scale it by `zoom`, both about the DIP point (cx, cy).
    pub fn set_rotation(&mut self, cx: f32, cy: f32, angle: f32, zoom: f32) {
        let (sin, cos) = angle.sin_cos();
        let (a, b) = (cos * zoom, sin * zoom);
        let k = self.scale;
        // Move (cx, cy) to the origin, rotate and zoom, move back, then
        // apply the frame's DIP scale.
        let m = Matrix3x2 { M11: a * k, M12: b * k, M21: -b * k, M22: a * k, M31: (cx - a * cx + b * cy) * k, M32: (cy - b * cx - a * cy) * k };
        unsafe { self.target.SetTransform(&m) };
    }

    /// Shift what follows by (dx, dy) DIPs, e.g. to draw one part of a
    /// larger picture into a smaller surface.
    pub fn set_offset(&mut self, dx: f32, dy: f32) {
        let k = self.scale;
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dx * k, M32: dy * k };
        unsafe { self.target.SetTransform(&m) };
    }

    pub fn reset_rotation(&mut self) {
        unsafe { self.target.SetTransform(&scaling(self.scale)) };
    }

    /// End the frame. If the device was lost, rebuild the target so the
    /// next frame can draw (this one is dropped). True when it drew.
    fn finish(&mut self) -> bool {
        let outcome = unsafe { self.target.EndDraw(None, None) };
        self.last_err = outcome.as_ref().err().map(|e| e.code());
        match outcome {
            Ok(()) => true,
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => {
                self.rebuild_target();
                false
            }
            Err(_) => false,
        }
    }

    fn rebuild_target(&mut self) {
        let Ok(target) = new_target(&self.factory) else { return };
        let Ok(brush) = (unsafe { target.CreateSolidColorBrush(&d2d_color(col::TEXT, 1.0), None) }) else { return };
        self.target = target;
        self.brush = brush;
        self.layers.clear();
        self.gen = self.gen.wrapping_add(1);
        let size = (self.pw, self.ph);
        self.pw = 0;
        let _ = self.resize(size.0, size.1);
    }

    /// Finish the frame and show it on a layered window at screen (x, y).
    pub fn end_and_present(&mut self, hwnd: HWND, x: i32, y: i32) {
        if !self.finish() {
            return;
        }
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            // Hand the whole canvas to the layered window, per-pixel alpha.
            let screen = GetDC(None);
            let (at, size) = (POINT { x, y }, SIZE { cx: self.pw, cy: self.ph });
            let from = POINT::default();
            let _ = UpdateLayeredWindow(hwnd, screen, Some(&at), Some(&size), self.canvas.dc, Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(None, screen);
        }
    }

    /// Finish the frame and copy it onto `hdc` (an ordinary window's paint
    /// DC). The frame should be opaque.
    pub fn end_and_blit(&mut self, hdc: HDC) {
        if self.finish() {
            unsafe {
                let _ = BitBlt(hdc, 0, 0, self.pw, self.ph, self.canvas.dc, 0, 0, SRCCOPY);
            }
        }
    }

    /// Finish the frame and keep it only in memory.
    pub fn end_offscreen(&mut self) {
        self.finish();
    }

    /// The frame's rows (the bitmap may be wider than the frame).
    fn rows(&self) -> impl Iterator<Item = &[u8]> {
        let (w, h) = (self.pw.max(0) as usize, self.ph.max(0) as usize);
        let stride = self.canvas.cap.0.max(0) as usize * 4;
        let bits = self.canvas.bits;
        let live = !bits.is_null() && self.pw <= self.canvas.cap.0 && self.ph <= self.canvas.cap.1;
        (0..if live { h } else { 0 }).map(move |y| unsafe { std::slice::from_raw_parts(bits.add(y * stride), w * 4) })
    }

    /// A copy of the last frame: premultiplied BGRA rows, top first.
    pub fn pixels(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity((self.pw.max(0) * self.ph.max(0) * 4) as usize);
        for row in self.rows() {
            out.extend_from_slice(row);
        }
        out
    }

    /// Pixels the last frame touched at all.
    pub fn coverage(&self) -> usize {
        self.rows().map(|row| row.chunks_exact(4).filter(|p| p[3] != 0).count()).sum()
    }

    /// Pixels bright enough to be text or an icon.
    pub fn bright(&self) -> usize {
        self.rows().map(|row| row.chunks_exact(4).filter(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) > 300).count()).sum()
    }

    /// Smallest box (x0, y0, x1, y1), inclusive, around every touched pixel.
    pub fn bbox(&self) -> Option<(i32, i32, i32, i32)> {
        let mut found: Option<(i32, i32, i32, i32)> = None;
        for (y, row) in self.rows().enumerate() {
            for (x, px) in row.chunks_exact(4).enumerate() {
                if px[3] == 0 {
                    continue;
                }
                let (x, y) = (x as i32, y as i32);
                found = Some(match found {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
        found
    }

    /// Set the shared brush for the next fill or stroke.
    fn paint(&self, c: Color) {
        unsafe { self.brush.SetColor(&d2d_color(c, self.alpha)) };
    }

    // --------------------------------------------------------- clipping

    pub fn push_clip(&mut self, r: Rect) {
        unsafe { self.target.PushAxisAlignedClip(&d2d_rect(r), D2D1_ANTIALIAS_MODE_ALIASED) };
    }

    pub fn pop_clip(&mut self) {
        unsafe { self.target.PopAxisAlignedClip() };
    }

    /// Clip what follows to `mask` (None: no clip) and fade it to
    /// `opacity`. Pair with `pop_layer`.
    pub fn push_layer(&mut self, mask: Option<&ID2D1PathGeometry>, opacity: f32) {
        let geometry = mask.and_then(|g| g.cast::<ID2D1Geometry>().ok());
        self.push_geometry_layer(geometry, opacity);
    }

    /// Clip what follows to a rounded rectangle. Pair with `pop_layer`.
    pub fn push_clip_rr(&mut self, r: Rect, radius: f32) {
        let shape = D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: radius, radiusY: radius };
        let geometry = unsafe { self.factory.CreateRoundedRectangleGeometry(&shape) }.ok().and_then(|g| g.cast::<ID2D1Geometry>().ok());
        if geometry.is_some() {
            self.push_geometry_layer(geometry, 1.0);
        }
    }

    fn push_geometry_layer(&mut self, geometry: Option<ID2D1Geometry>, opacity: f32) {
        let Ok(layer) = (unsafe { self.target.CreateLayer(None) }) else { return };
        // Direct2D's "infinite" rectangle: the layer covers whatever is drawn.
        let everything = D2D_RECT_F { left: f32::MIN, top: f32::MIN, right: f32::MAX, bottom: f32::MAX };
        let mut params = D2D1_LAYER_PARAMETERS {
            contentBounds: everything,
            geometricMask: std::mem::ManuallyDrop::new(geometry),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: scaling(1.0),
            opacity: opacity.clamp(0.0, 1.0),
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe { self.target.PushLayer(&params, &layer) };
        // The parameters only borrowed the mask for the call above.
        unsafe { std::mem::ManuallyDrop::drop(&mut params.geometricMask) };
        self.layers.push(layer);
    }

    pub fn pop_layer(&mut self) {
        if self.layers.pop().is_some() {
            unsafe { self.target.PopLayer() };
        }
    }
}
