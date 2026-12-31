//! Dibuja una escena con Direct2D por software: sin cargar el controlador de la GPU en un proceso residente.
use crate::scene::{Align, Box2, Color, Font, Item, Scene};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};
use windows::core::{Result, w};

pub struct Painter {
    factory: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    round: ID2D1StrokeStyle,
    write: IDWriteFactory,
    formats: Vec<((u32, Font, Align, bool), IDWriteTextFormat)>,
}

/// Mapa de bits de 32 bits con transparencia premultiplicada, seleccionado en su propio contexto.
pub struct Canvas {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    pub w: i32,
    pub h: i32,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Result<Canvas> {
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            Ok(Canvas { dc, bitmap, old, bits: bits.cast(), w, h })
        }
    }

    /// Píxeles BGRA, de arriba abajo.
    pub fn pixels(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn rgba(c: Color) -> D2D1_COLOR_F {
    let part = |shift: u32| (c >> shift & 0xff) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: part(24) }
}

fn rect(b: &Box2) -> D2D_RECT_F {
    D2D_RECT_F { left: b.x, top: b.y, right: b.x + b.w, bottom: b.y + b.h }
}

impl Painter {
    pub fn new() -> Result<Painter> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                ..Default::default()
            })?;
            let round = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    miterLimit: 1.0,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Painter { factory, target, round, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, formats: Vec::new() })
        }
    }

    fn format(&mut self, size: f32, font: Font, align: Align, wrap: bool) -> Result<IDWriteTextFormat> {
        let key = (size.to_bits(), font, align, wrap);
        if let Some((_, f)) = self.formats.iter().find(|(k, _)| *k == key) {
            return Ok(f.clone());
        }
        let family = if font == Font::Icon { w!("Segoe Fluent Icons") } else { w!("Segoe UI Variable Text") };
        let weight = if font == Font::Bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        unsafe {
            let f = self.write.CreateTextFormat(
                family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("es"),
            )?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if !wrap && font != Font::Icon {
                let sign = self.write.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &sign)?;
            }
            self.formats.push((key, f.clone()));
            Ok(f)
        }
    }

    pub fn draw(&mut self, scene: &Scene, scale: f32) -> Result<Canvas> {
        let canvas = Canvas::new((scene.w * scale).ceil() as i32, (scene.h * scale).ceil() as i32)?;
        let t = self.target.clone();
        unsafe {
            t.BindDC(canvas.dc, &RECT { left: 0, top: 0, right: canvas.w, bottom: canvas.h })?;
            t.SetDpi(96.0 * scale, 96.0 * scale);
            t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            t.BeginDraw();
            t.Clear(Some(&D2D1_COLOR_F::default()));
            let drawn = scene.items.iter().try_for_each(|i| self.item(i));
            t.EndDraw(None, None)?;
            drawn?;
            let _ = GdiFlush();
        }
        Ok(canvas)
    }

    unsafe fn item(&mut self, item: &Item) -> Result<()> {
        let t = self.target.clone();
        unsafe {
            match item {
                Item::Rect { at, radius, color } => {
                    let brush = t.CreateSolidColorBrush(&rgba(*color), None)?;
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(at), radiusX: *radius, radiusY: *radius }, &brush);
                }
                Item::Dot { x, y, r, color, hollow } => {
                    let brush = t.CreateSolidColorBrush(&rgba(*color), None)?;
                    let mut e = D2D1_ELLIPSE { radiusX: *r, radiusY: *r, ..Default::default() };
                    (e.point.x, e.point.y) = (*x, *y);
                    if *hollow {
                        t.DrawEllipse(&e, &brush, 2.0, None);
                    } else {
                        t.FillEllipse(&e, &brush);
                    }
                }
                Item::Arc { x, y, r, width, start, sweep, color } => {
                    let brush = t.CreateSolidColorBrush(&rgba(*color), None)?;
                    if *sweep >= 360.0 {
                        let mut e = D2D1_ELLIPSE { radiusX: *r, radiusY: *r, ..Default::default() };
                        (e.point.x, e.point.y) = (*x, *y);
                        t.DrawEllipse(&e, &brush, *width, None);
                    } else if *sweep > 0.0 {
                        let at = |degrees: f32| {
                            let (sin, cos) = degrees.to_radians().sin_cos();
                            let mut p = D2D1_ELLIPSE::default().point;
                            (p.x, p.y) = (x + r * sin, y - r * cos);
                            p
                        };
                        let path = self.factory.CreatePathGeometry()?;
                        let sink = path.Open()?;
                        sink.BeginFigure(at(*start), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: at(start + sweep),
                            size: D2D_SIZE_F { width: *r, height: *r },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: if *sweep > 180.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        sink.Close()?;
                        t.DrawGeometry(&path, &brush, *width, &self.round);
                    }
                }
                Item::Text { at, text, size, color, font, align, wrap } => {
                    let brush = t.CreateSolidColorBrush(&rgba(*color), None)?;
                    let format = self.format(*size, *font, *align, *wrap)?;
                    let text: Vec<u16> = text.encode_utf16().collect();
                    t.DrawText(&text, &format, &rect(at), &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
            }
        }
        Ok(())
    }

    pub fn icon(&mut self, scene: &Scene, scale: f32) -> Result<HICON> {
        let canvas = self.draw(scene, scale)?;
        unsafe {
            let mask = CreateBitmap(canvas.w, canvas.h, 1, 1, None);
            let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: canvas.bitmap, ..Default::default() });
            let _ = DeleteObject(mask.into());
            icon
        }
    }
}
