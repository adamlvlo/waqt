//! Text: Waqt's bundled typefaces, cached formats, drawing and measuring.

use windows::core::{w, Interface, HSTRING};
use windows::Win32::Foundation::BOOL;
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE};
use windows::Win32::Graphics::DirectWrite::*;

use super::{d2d_rect, wide, Color, Gfx, Rect};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Align {
    // The order matches DirectWrite's leading, centre and trailing.
    Left = 0,
    Center = 1,
    Right = 2,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Weight {
    Light,
    Regular,
    Medium,
    Semi,
    Bold,
}

/// Waqt's two brand faces: Outfit for headings, Manrope for body text.
/// Both ship inside the exe and fall back to Segoe UI.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Font {
    Heading,
    Body,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Face {
    Heading,
    Body,
    /// Segoe UI, whose digits all share one width (counters).
    Digits,
    Icons,
}

/// (size in quarter DIPs, weight, alignment, face, wraps).
pub(super) type FormatKey = (u32, Weight, Align, Face, bool);


pub(super) struct Fonts {
    /// The bundled faces and the family names DirectWrite read from them.
    brand: Option<(IDWriteFontCollection, HSTRING, HSTRING)>,
    icons: HSTRING,
}

impl Fonts {
    pub(super) fn load(dwrite: &IDWriteFactory) -> Fonts {
        Fonts { brand: unsafe { load_brand(dwrite) }, icons: icon_family(dwrite) }
    }
}

/// Windows 11 has Segoe Fluent Icons; Windows 10 has Segoe MDL2 Assets,
/// which uses the same codepoints.
fn icon_family(dwrite: &IDWriteFactory) -> HSTRING {
    let fluent = HSTRING::from("Segoe Fluent Icons");
    let mut system = None;
    unsafe {
        if dwrite.GetSystemFontCollection(&mut system, false).is_ok() {
            if let Some(system) = system {
                let (mut index, mut exists) = (0u32, BOOL(0));
                if system.FindFamilyName(&fluent, &mut index, &mut exists).is_ok() && exists.as_bool() {
                    return fluent;
                }
            }
        }
    }
    HSTRING::from("Segoe MDL2 Assets")
}

/// The family name stored in a font family, in its first language.
unsafe fn family_name(family: &IDWriteFontFamily) -> Option<String> {
    let names = family.GetFamilyNames().ok()?;
    let len = names.GetStringLength(0).ok()? as usize;
    let mut buf = vec![0u16; len + 1];
    names.GetString(0, &mut buf).ok()?;
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// A private collection of the two bundled variable fonts. Needs the
/// in-memory loader of Windows 10 1709 or later; None before that.
unsafe fn load_brand(dwrite: &IDWriteFactory) -> Option<(IDWriteFontCollection, HSTRING, HSTRING)> {
    let factory: IDWriteFactory5 = dwrite.cast().ok()?;
    let loader = factory.CreateInMemoryFontFileLoader().ok()?;
    dwrite.RegisterFontFileLoader(&loader).ok()?;
    let set = factory.CreateFontSetBuilder().ok()?;
    for bytes in [crate::packed::outfit(), crate::packed::manrope()] {
        // The bytes live for the whole program, so no owner is needed.
        let file = loader.CreateInMemoryFontFileReference(&factory, bytes.as_ptr().cast(), bytes.len() as u32, None).ok()?;
        set.AddFontFile(&file).ok()?;
    }
    let collection: IDWriteFontCollection = factory.CreateFontCollectionFromFontSet(&set.CreateFontSet().ok()?).ok()?.cast().ok()?;
    let mut heading: Option<String> = None;
    let mut body: Option<String> = None;
    for i in 0..collection.GetFontFamilyCount() {
        let Some(name) = collection.GetFontFamily(i).ok().and_then(|f| family_name(&f)) else { continue };
        // The plain family name carries every weight; prefer it.
        let slot = if name.starts_with("Outfit") {
            &mut heading
        } else if name.starts_with("Manrope") {
            &mut body
        } else {
            continue;
        };
        let plain = name == "Outfit" || name == "Manrope";
        if slot.is_none() || plain {
            *slot = Some(name);
        }
    }
    Some((collection, HSTRING::from(heading?), HSTRING::from(body?)))
}

fn dwrite_weight(weight: Weight) -> DWRITE_FONT_WEIGHT {
    match weight {
        Weight::Light => DWRITE_FONT_WEIGHT_LIGHT,
        Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
        Weight::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
        Weight::Semi => DWRITE_FONT_WEIGHT_SEMI_BOLD,
        Weight::Bold => DWRITE_FONT_WEIGHT_BOLD,
    }
}

fn face_of(font: Font) -> Face {
    match font {
        Font::Heading => Face::Heading,
        Font::Body => Face::Body,
    }
}

impl Gfx {
    /// The format for one combination, made on first use and kept.
    fn format(&mut self, size: f32, weight: Weight, align: Align, face: Face, wrap: bool) -> Option<IDWriteTextFormat> {
        let key: FormatKey = ((size * 4.0).round() as u32, weight, align, face, wrap);
        if let Some(found) = self.text_formats.get(&key) {
            return Some(found.clone());
        }
        let brand = self.fonts.brand.as_ref();
        let (family, collection) = match (face, brand) {
            (Face::Heading, Some((c, heading, _))) => (heading.clone(), Some(c)),
            (Face::Body, Some((c, _, body))) => (body.clone(), Some(c)),
            (Face::Icons, _) => (self.fonts.icons.clone(), None),
            _ => (HSTRING::from("Segoe UI"), None),
        };
        let format = unsafe {
            let f = self
                .dwrite
                .CreateTextFormat(&family, collection, dwrite_weight(weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))
                .ok()?;
            let horizontal = [DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_TRAILING];
            let _ = f.SetTextAlignment(horizontal[align as usize]);
            if wrap {
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            } else {
                // One line, centred vertically, cut short with "…".
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if let Ok(ellipsis) = self.dwrite.CreateEllipsisTrimmingSign(&f) {
                    let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                    let _ = f.SetTrimming(&trim, &ellipsis);
                }
            }
            f
        };
        self.text_formats.insert(key, format.clone());
        Some(format)
    }

    fn put_text(&mut self, s: &str, r: Rect, format: &IDWriteTextFormat, c: Color, clip: bool) {
        self.paint(c);
        let options = if clip { D2D1_DRAW_TEXT_OPTIONS_CLIP } else { D2D1_DRAW_TEXT_OPTIONS_NONE };
        unsafe { self.target.DrawText(&wide(s), format, &d2d_rect(r), &self.brush, options, DWRITE_MEASURING_MODE_NATURAL) };
    }

    fn draw(&mut self, s: &str, r: Rect, size: f32, c: Color, weight: Weight, align: Align, face: Face, wrap: bool) {
        if let Some(format) = self.format(size, weight, align, face, wrap) {
            self.put_text(s, r, &format, c, true);
        }
    }

    /// (width, height) of `s` laid out at most `max_w` wide.
    fn extent(&mut self, s: &str, size: f32, weight: Weight, face: Face, wrap: bool, max_w: f32) -> (f32, f32) {
        let Some(format) = self.format(size, weight, Align::Left, face, wrap) else { return (0.0, 0.0) };
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide(s), &format, max_w, 100_000.0) else { return (0.0, 0.0) };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            match layout.GetMetrics(&mut metrics) {
                Ok(()) => (metrics.widthIncludingTrailingWhitespace, metrics.height),
                Err(_) => (0.0, 0.0),
            }
        }
    }

    /// One line in the body face, vertically centred in `r`.
    pub fn text(&mut self, s: &str, r: Rect, size: f32, c: Color, weight: Weight, align: Align) {
        self.draw(s, r, size, c, weight, align, Face::Body, false);
    }

    /// A paragraph in the body face, wrapped to `r` from its top.
    pub fn text_wrap(&mut self, s: &str, r: Rect, size: f32, c: Color, weight: Weight, align: Align) {
        self.draw(s, r, size, c, weight, align, Face::Body, true);
    }

    /// Numbers that change in place (countdowns): equal-width digits.
    pub fn digits(&mut self, s: &str, r: Rect, size: f32, c: Color, align: Align) {
        self.draw(s, r, size, c, Weight::Semi, align, Face::Digits, false);
    }

    pub fn text_in(&mut self, font: Font, s: &str, r: Rect, size: f32, c: Color, weight: Weight, align: Align) {
        self.draw(s, r, size, c, weight, align, face_of(font), false);
    }

    pub fn text_wrap_in(&mut self, font: Font, s: &str, r: Rect, size: f32, c: Color, weight: Weight, align: Align) {
        self.draw(s, r, size, c, weight, align, face_of(font), true);
    }

    /// An icon glyph centred in `r`.
    pub fn icon(&mut self, glyph: &str, r: Rect, size: f32, c: Color) {
        if let Some(format) = self.format(size, Weight::Regular, Align::Center, Face::Icons, false) {
            self.put_text(glyph, r, &format, c, false);
        }
    }

    /// Width of one line in the body face.
    pub fn measure(&mut self, s: &str, size: f32, weight: Weight) -> f32 {
        self.extent(s, size, weight, Face::Body, false, 100_000.0).0
    }

    pub fn measure_in(&mut self, font: Font, s: &str, size: f32, weight: Weight) -> f32 {
        self.extent(s, size, weight, face_of(font), false, 100_000.0).0
    }

    /// Height of a paragraph wrapped to `w`.
    pub fn wrap_height_in(&mut self, font: Font, s: &str, w: f32, size: f32, weight: Weight) -> f32 {
        self.extent(s, size, weight, face_of(font), true, w.max(1.0)).1
    }

    /// The brand family names, when the bundled fonts loaded.
    pub fn brand_fonts(&self) -> Option<(String, String)> {
        self.fonts.brand.as_ref().map(|(_, heading, body)| (heading.to_string(), body.to_string()))
    }
}
