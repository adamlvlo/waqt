//! Pictures: album art and logos as Direct2D bitmaps.

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};

use super::{d2d_rect, Gfx, Rect};

/// Decode a PNG (or any image Windows reads) scaled to `w` x `h`
/// pixels, as premultiplied BGRA.
pub fn decode_image(bytes: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 {
        return None;
    }
    unsafe {
        // Harmless when COM is already set up on this thread.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut pixels).ok()?;
        Some(pixels)
    }
}

impl Gfx {
    /// A bitmap from premultiplied BGRA pixels, `w` by `h`. It belongs to
    /// the current render target: remake it when `gen` changes.
    pub fn make_bitmap(&mut self, w: u32, h: u32, bgra: &[u8]) -> Option<ID2D1Bitmap> {
        if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
            return None;
        }
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: super::premultiplied_bgra(), dpiX: 96.0, dpiY: 96.0 };
        let size = D2D_SIZE_U { width: w, height: h };
        let stride = w * 4;
        unsafe { self.target.CreateBitmap(size, Some(bgra.as_ptr().cast()), stride, &props) }.ok()
    }

    /// Stretch `bitmap` over `r`, with rounded corners of `radius`.
    pub fn image_rr(&mut self, bitmap: &ID2D1Bitmap, r: Rect, radius: f32) {
        unsafe {
            let size = bitmap.GetSize();
            if size.width <= 0.0 || size.height <= 0.0 {
                return;
            }
            let Ok(brush) = self.target.CreateBitmapBrush(bitmap, None, None) else { return };
            // Map the bitmap's own pixels onto the rectangle.
            brush.SetTransform(&Matrix3x2 { M11: r.w / size.width, M12: 0.0, M21: 0.0, M22: r.h / size.height, M31: r.x, M32: r.y });
            brush.SetOpacity(self.alpha);
            let shape = D2D1_ROUNDED_RECT { rect: d2d_rect(r), radiusX: radius, radiusY: radius };
            self.target.FillRoundedRectangle(&shape, &brush);
        }
    }
}
