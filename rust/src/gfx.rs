//! Cizim katmani: Direct2D + DirectWrite ile 32 bit (on-carpimli alfa) bir DIB'e cizer,
//! sonra UpdateLayeredWindow ile saydam pencereye basar. Ayrica WIC ile resim cozme.

use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn r(&self) -> f32 {
        self.x + self.w
    }
    pub fn b(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.r() && y < self.b()
    }
    pub fn inset(&self, l: f32, t: f32, r: f32, b: f32) -> R {
        R::new(self.x + l, self.y + t, (self.w - l - r).max(0.0), (self.h - t - b).max(0.0))
    }
    pub fn off(&self, dx: f32, dy: f32) -> R {
        R::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    /// Verilen boyutta, bu dikdortgenin ortasina yerlestirilmis dikdortgen.
    pub fn center(&self, w: f32, h: f32) -> R {
        R::new(self.cx() - w / 2.0, self.cy() - h / 2.0, w, h)
    }
    fn d2(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.r(), bottom: self.b() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct C(pub f32, pub f32, pub f32, pub f32);

impl C {
    pub const fn hex(v: u32) -> C {
        C(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0)
    }
    pub const fn hexa(v: u32, a: f32) -> C {
        let c = C::hex(v);
        C(c.0, c.1, c.2, a)
    }
    pub fn a(self, a: f32) -> C {
        C(self.0, self.1, self.2, self.3 * a)
    }
    fn d2(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

pub const WHITE: C = C(1.0, 1.0, 1.0, 1.0);
pub const BLACK: C = C(0.0, 0.0, 0.0, 1.0);
pub const SECONDARY: C = C::hex(0x8E8E93);
pub const CARD: C = C::hex(0x1C1C1E);
pub const CARD_LINE: C = C::hex(0x2C2C2E);
pub const TRACK: C = C::hex(0x3A3A3C);
pub const ORANGE: C = C::hex(0xFF9F0A);
pub const GREEN: C = C::hex(0x30D158);
pub const BLUE: C = C::hex(0x0A84FF);
pub const PURPLE: C = C::hex(0xBF5AF2);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Ui,
    Icon,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
pub struct T {
    pub size: f32,
    pub weight: i32,
    pub color: C,
    pub align: Align,
    pub font: Font,
    pub wrap: bool,
    pub strike: bool,
}

impl T {
    pub fn ui(size: f32, color: C) -> T {
        T { size, weight: 400, color, align: Align::Left, font: Font::Ui, wrap: false, strike: false }
    }
    pub fn icon(size: f32, color: C) -> T {
        T { size, weight: 400, color, align: Align::Center, font: Font::Icon, wrap: false, strike: false }
    }
    pub fn bold(mut self) -> T {
        self.weight = 600;
        self
    }
    pub fn light(mut self) -> T {
        self.weight = 300;
        self
    }
    pub fn center(mut self) -> T {
        self.align = Align::Center;
        self
    }
    pub fn right(mut self) -> T {
        self.align = Align::Right;
        self
    }
    pub fn wrap(mut self) -> T {
        self.wrap = true;
        self
    }
    pub fn strike(mut self, s: bool) -> T {
        self.strike = s;
        self
    }
}

/// Cihazdan bagimsiz resim (WIC) + cizim hedefine bagli kopya (D2D).
pub struct Img {
    pub src: IWICBitmapSource,
    pub w: u32,
    pub h: u32,
    bmp: Option<(u32, ID2D1Bitmap)>,
}

pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dw: IDWriteFactory,
    pub wic: IWICImagingFactory,
    rt: Option<ID2D1DCRenderTarget>,
    rt_gen: u32,
    brush: Option<ID2D1SolidColorBrush>,
    memdc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    cap_w: i32,
    cap_h: i32,
    formats: HashMap<(Font, u32, i32, Align, bool), IDWriteTextFormat>,
    pub dpi: f32,
    ui_font: String,
    icon_font: String,
}

/// Windows 11 yazi tipleri yoksa (Windows 10) eski karsiliklarina duser.
fn pick_font(dw: &IDWriteFactory, want: &str, fallback: &'static str) -> String {
    unsafe {
        let mut col: Option<IDWriteFontCollection> = None;
        if dw.GetSystemFontCollection(&mut col, false).is_ok() {
            if let Some(col) = col {
                let mut idx = 0u32;
                let mut found = BOOL(0);
                if col.FindFamilyName(&HSTRING::from(want), &mut idx, &mut found).is_ok() && found.as_bool() {
                    return want.to_string();
                }
            }
        }
    }
    fallback.to_string()
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let screen = GetDC(None);
            let memdc = CreateCompatibleDC(Some(screen));
            ReleaseDC(None, screen);
            let ui_font = pick_font(&dw, "Segoe UI Variable Text", "Segoe UI");
            let icon_font = pick_font(&dw, "Segoe Fluent Icons", "Segoe MDL2 Assets");
            Ok(Gfx {
                ui_font,
                icon_font,
                d2d,
                dw,
                wic,
                rt: None,
                rt_gen: 0,
                brush: None,
                memdc,
                dib: HBITMAP::default(),
                old: HGDIOBJ::default(),
                cap_w: 0,
                cap_h: 0,
                formats: HashMap::new(),
                dpi: 96.0,
            })
        }
    }

    fn ensure_dib(&mut self, w: i32, h: i32) {
        if w <= self.cap_w && h <= self.cap_h && !self.dib.is_invalid() {
            return;
        }
        unsafe {
            let nw = w.max(self.cap_w).max(1);
            let nh = h.max(self.cap_h).max(1);
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: nw,
                    biHeight: -nh,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let dib = CreateDIBSection(Some(self.memdc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
            if dib.is_invalid() {
                return;
            }
            let prev = SelectObject(self.memdc, dib.into());
            if self.dib.is_invalid() {
                self.old = prev;
            } else {
                let _ = DeleteObject(self.dib.into());
            }
            self.dib = dib;
            self.cap_w = nw;
            self.cap_h = nh;
        }
    }

    fn ensure_rt(&mut self) -> Result<()> {
        if self.rt.is_some() {
            return Ok(());
        }
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                // kucuk katmanli pencere: her karede GPU'dan geri okuma (takilma) yerine dogrudan islemcide ciz
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = self.d2d.CreateDCRenderTarget(&props)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = rt.CreateSolidColorBrush(&WHITE.d2(), None)?;
            self.rt = Some(rt);
            self.brush = Some(brush);
            self.rt_gen += 1;
        }
        Ok(())
    }

    fn rt(&self) -> &ID2D1DCRenderTarget {
        self.rt.as_ref().unwrap()
    }

    fn brush(&self, c: C) -> &ID2D1SolidColorBrush {
        let b = self.brush.as_ref().unwrap();
        unsafe { b.SetColor(&c.d2()) };
        b
    }

    /// Yeni kare: w x h piksel. Cizim DIP biriminde yapilir (dpi ile olceklenir).
    pub fn begin(&mut self, w: i32, h: i32) -> Result<()> {
        self.ensure_dib(w, h);
        self.ensure_rt()?;
        unsafe {
            let rt = self.rt();
            rt.BindDC(self.memdc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
            rt.SetDpi(self.dpi, self.dpi);
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&C(0.0, 0.0, 0.0, 0.0).d2()));
        }
        Ok(())
    }

    /// Kareyi bitirip katmanli pencereye basar (x, y, w, h: ekran pikseli).
    pub fn present(&mut self, hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
        unsafe {
            let r = self.rt().EndDraw(None, None);
            if let Err(e) = r {
                if e.code() == D2DERR_RECREATE_TARGET {
                    self.rt = None;
                    self.brush = None;
                }
            }
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&POINT { x, y }),
                Some(&SIZE { cx: w.max(1), cy: h.max(1) }),
                Some(self.memdc),
                Some(&POINT { x: 0, y: 0 }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    // ------------------------------------------------------------ sekiller

    pub fn fill(&self, r: R, radius: f32, c: C) {
        if c.3 <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        unsafe {
            let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: radius, radiusY: radius };
            if radius > 0.0 {
                self.rt().FillRoundedRectangle(&rr, self.brush(c));
            } else {
                self.rt().FillRectangle(&r.d2(), self.brush(c));
            }
        }
    }

    pub fn stroke(&self, r: R, radius: f32, c: C, width: f32, dashed: bool) {
        unsafe {
            let style = if dashed {
                let props = D2D1_STROKE_STYLE_PROPERTIES {
                    dashStyle: D2D1_DASH_STYLE_CUSTOM,
                    dashCap: D2D1_CAP_STYLE_FLAT,
                    ..Default::default()
                };
                self.d2d.CreateStrokeStyle(&props, Some(&[4.0, 3.0])).ok()
            } else {
                None
            };
            let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: radius, radiusY: radius };
            self.rt().DrawRoundedRectangle(&rr, self.brush(c), width, style.as_ref());
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, rad: f32, c: C) {
        unsafe {
            let e = D2D1_ELLIPSE { point: windows_numerics::Vector2 { x: cx, y: cy }, radiusX: rad, radiusY: rad };
            self.rt().FillEllipse(&e, self.brush(c));
        }
    }

    pub fn polyline(&self, pts: &[(f32, f32)], c: C, width: f32) {
        if pts.len() < 2 {
            return;
        }
        unsafe {
            let Ok(geo) = self.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = geo.Open() else { return };
            sink.BeginFigure(windows_numerics::Vector2 { x: pts[0].0, y: pts[0].1 }, D2D1_FIGURE_BEGIN_HOLLOW);
            for p in &pts[1..] {
                sink.AddLine(windows_numerics::Vector2 { x: p.0, y: p.1 });
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                lineJoin: D2D1_LINE_JOIN_ROUND,
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            };
            let style = self.d2d.CreateStrokeStyle(&props, None).ok();
            self.rt().DrawGeometry(&geo, self.brush(c), width, style.as_ref());
        }
    }

    /// Ust koseleri `top`, alt koseleri `bottom` yaricapli sekil (centik gorunumu icin).
    pub fn shape(&self, r: R, top: f32, bottom: f32) -> Option<ID2D1Geometry> {
        unsafe {
            if (top - bottom).abs() < 0.01 {
                let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: top, radiusY: top };
                return self.d2d.CreateRoundedRectangleGeometry(&rr).ok().map(|g| g.into());
            }
            let geo = self.d2d.CreatePathGeometry().ok()?;
            let sink = geo.Open().ok()?;
            let v = |x: f32, y: f32| windows_numerics::Vector2 { x: x, y: y };
            let arc = |x: f32, y: f32, rad: f32| D2D1_ARC_SEGMENT {
                point: v(x, y),
                size: D2D_SIZE_F { width: rad, height: rad },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            };
            let (t, b) = (top.min(r.h / 2.0).min(r.w / 2.0), bottom.min(r.h / 2.0).min(r.w / 2.0));
            sink.BeginFigure(v(r.x + t, r.y), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(v(r.r() - t, r.y));
            if t > 0.0 {
                sink.AddArc(&arc(r.r(), r.y + t, t));
            }
            sink.AddLine(v(r.r(), r.b() - b));
            if b > 0.0 {
                sink.AddArc(&arc(r.r() - b, r.b(), b));
            }
            sink.AddLine(v(r.x + b, r.b()));
            if b > 0.0 {
                sink.AddArc(&arc(r.x, r.b() - b, b));
            }
            sink.AddLine(v(r.x, r.y + t));
            if t > 0.0 {
                sink.AddArc(&arc(r.x + t, r.y, t));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            Some(geo.into())
        }
    }

    /// Ekranin ust kenarina yapisik centik: alt koseler yuvarlak, ust iki yanda kenara iceden kavisle karisan omuzlar.
    /// Omuzlar `r` disina, sola ve saga `flare` kadar tasar.
    pub fn notch_shape(&self, r: R, bottom: f32, flare: f32) -> Option<ID2D1Geometry> {
        unsafe {
            let geo = self.d2d.CreatePathGeometry().ok()?;
            let sink = geo.Open().ok()?;
            let v = |x: f32, y: f32| windows_numerics::Vector2 { x: x, y: y };
            let arc = |x: f32, y: f32, rad: f32, cw: bool| D2D1_ARC_SEGMENT {
                point: v(x, y),
                size: D2D_SIZE_F { width: rad, height: rad },
                rotationAngle: 0.0,
                sweepDirection: if cw { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                arcSize: D2D1_ARC_SIZE_SMALL,
            };
            let f = flare.min(r.h / 2.0).max(0.0);
            let b = bottom.min((r.h - f).max(0.0)).min(r.w / 2.0).max(0.0);
            sink.BeginFigure(v(r.x - f, r.y), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(v(r.r() + f, r.y));
            if f > 0.0 {
                sink.AddArc(&arc(r.r(), r.y + f, f, false));
            }
            sink.AddLine(v(r.r(), r.b() - b));
            if b > 0.0 {
                sink.AddArc(&arc(r.r() - b, r.b(), b, true));
            }
            sink.AddLine(v(r.x + b, r.b()));
            if b > 0.0 {
                sink.AddArc(&arc(r.x, r.b() - b, b, true));
            }
            sink.AddLine(v(r.x, r.y + f));
            if f > 0.0 {
                sink.AddArc(&arc(r.x - f, r.y, f, false));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            Some(geo.into())
        }
    }

    pub fn fill_geo(&self, g: &ID2D1Geometry, c: C) {
        unsafe { self.rt().FillGeometry(g, self.brush(c), None) };
    }

    /// Sonraki cizimleri sekle kirpar ve saydamlik uygular. `pop` ile kapatilir.
    pub fn push(&self, clip: Option<&ID2D1Geometry>, opacity: f32) {
        unsafe {
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 },
                geometricMask: std::mem::ManuallyDrop::new(clip.cloned()),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt().PushLayer(&params, None);
            std::mem::ManuallyDrop::into_inner(params.geometricMask);
        }
    }

    pub fn pop(&self) {
        unsafe { self.rt().PopLayer() };
    }

    pub fn clip(&self, r: R) {
        unsafe { self.rt().PushAxisAlignedClip(&r.d2(), D2D1_ANTIALIAS_MODE_ALIASED) };
    }

    pub fn unclip(&self) {
        unsafe { self.rt().PopAxisAlignedClip() };
    }

    pub fn translate(&self, dx: f32, dy: f32) {
        unsafe { self.rt().SetTransform(&Matrix3x2::translation(dx, dy)) };
    }

    // ------------------------------------------------------------ yazi

    fn format(&mut self, t: &T) -> Option<IDWriteTextFormat> {
        let key = (t.font, (t.size * 10.0) as u32, t.weight, t.align, t.wrap);
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        unsafe {
            let family = HSTRING::from(match t.font { Font::Ui => self.ui_font.as_str(), Font::Icon => self.icon_font.as_str() });
            let f = self
                .dw
                .CreateTextFormat(
                    &family,
                    None,
                    DWRITE_FONT_WEIGHT(t.weight),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    t.size,
                    w!("tr-tr"),
                )
                .ok()?;
            let _ = f.SetTextAlignment(match t.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(if t.wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if t.font == Font::Ui {
                if let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&f) {
                    let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                    let _ = f.SetTrimming(&trim, &sign);
                }
            }
            self.formats.insert(key, f.clone());
            Some(f)
        }
    }

    fn layout(&mut self, s: &str, r: R, t: &T) -> Option<IDWriteTextLayout> {
        let f = self.format(t)?;
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let l = self.dw.CreateTextLayout(&w, &f, r.w.max(1.0), r.h.max(1.0)).ok()?;
            if t.strike {
                let _ = l.SetStrikethrough(true, DWRITE_TEXT_RANGE { startPosition: 0, length: w.len() as u32 });
            }
            Some(l)
        }
    }

    /// Dikdortgen icine (dikeyde ortali) yazar; sigmazsa "..." ile keser.
    pub fn text(&mut self, s: &str, r: R, t: T) {
        if s.is_empty() || t.color.3 <= 0.0 {
            return;
        }
        if let Some(l) = self.layout(s, r, &t) {
            unsafe {
                self.rt().DrawTextLayout(
                    windows_numerics::Vector2 { x: r.x, y: r.y },
                    &l,
                    self.brush(t.color),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }
    }

    pub fn glyph(&mut self, code: u32, r: R, size: f32, c: C) {
        let s: String = char::from_u32(code).map(|ch| ch.to_string()).unwrap_or_default();
        self.text(&s, r, T::icon(size, c));
    }

    pub fn measure(&mut self, s: &str, t: T) -> f32 {
        let Some(l) = self.layout(s, R::new(0.0, 0.0, 10000.0, 100.0), &t) else { return 0.0 };
        unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            if l.GetMetrics(&mut m).is_ok() {
                m.widthIncludingTrailingWhitespace
            } else {
                0.0
            }
        }
    }

    // ------------------------------------------------------------ resim

    /// Resmi dikdortgene "kaplayarak" (UniformToFill) yuvarlak koseli cizer.
    pub fn image(&mut self, img: &mut Img, r: R, radius: f32, opacity: f32) {
        let gen = self.rt_gen;
        unsafe {
            let need = !matches!(&img.bmp, Some((g, _)) if *g == gen);
            if need {
                img.bmp = self.rt().CreateBitmapFromWicBitmap(&img.src, None).ok().map(|b| (gen, b));
            }
            let Some((_, bmp)) = &img.bmp else { return };
            let s = (r.w / img.w as f32).max(r.h / img.h as f32);
            // DIP: resim 96 dpi kabul edilir
            let iw = img.w as f32 * s;
            let ih = img.h as f32 * s;
            let ox = r.x + (r.w - iw) / 2.0;
            let oy = r.y + (r.h - ih) / 2.0;
            let bprops = D2D1_BITMAP_BRUSH_PROPERTIES {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            };
            let Ok(brush) = self.rt().CreateBitmapBrush(bmp, Some(&bprops), None) else { return };
            // bitmap brush DIP boyutunu kullanir: bitmap dpi 96 => 1 piksel = 1 DIP
            let mut bdx = 0.0f32;
            let mut bdy = 0.0f32;
            bmp.GetDpi(&mut bdx, &mut bdy);
            let k = if bdx > 0.0 { bdx / 96.0 } else { 1.0 };
            let m = Matrix3x2 { m11: s * k, m12: 0.0, m21: 0.0, m22: s * k, m31: ox, m32: oy };
            brush.SetTransform(&m);
            brush.SetOpacity(opacity);
            let rr = D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: radius, radiusY: radius };
            self.rt().FillRoundedRectangle(&rr, &brush);
        }
    }

    /// Sikistirilmis resim baytlarini cozer, en buyuk kenari `max` pikseli gecmeyecek sekilde kucultur.
    pub fn decode(&self, bytes: &[u8], max: u32) -> Option<Img> {
        unsafe {
            let stream = self.wic.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;
            let dec = self.wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
            let frame = dec.GetFrame(0).ok()?;
            self.finish(&frame.into(), max)
        }
    }

    pub fn from_hicon(&self, icon: HICON) -> Option<Img> {
        unsafe {
            let b = self.wic.CreateBitmapFromHICON(icon).ok()?;
            self.finish(&b.into(), 256)
        }
    }

    fn finish(&self, src: &IWICBitmapSource, max: u32) -> Option<Img> {
        unsafe {
            let (mut w, mut h) = (0u32, 0u32);
            src.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 {
                return None;
            }
            let mut cur: IWICBitmapSource = src.clone();
            let big = w.max(h);
            if big > max {
                let k = max as f32 / big as f32;
                let (nw, nh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
                let sc = self.wic.CreateBitmapScaler().ok()?;
                sc.Initialize(&cur, nw, nh, WICBitmapInterpolationModeFant).ok()?;
                cur = sc.into();
                w = nw;
                h = nh;
            }
            let conv = self.wic.CreateFormatConverter().ok()?;
            conv.Initialize(&cur, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
                .ok()?;
            let cached = self.wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()?;
            Some(Img { src: cached.into(), w, h, bmp: None })
        }
    }

    /// Resmin baskin, doygun rengi (kapak rengine gore vurgu rengi).
    pub fn accent(&self, img: &Img) -> C {
        unsafe {
            let n = 24u32;
            let Ok(sc) = self.wic.CreateBitmapScaler() else { return WHITE };
            if sc.Initialize(&img.src, n, n, WICBitmapInterpolationModeFant).is_err() {
                return WHITE;
            }
            let mut px = vec![0u8; (n * n * 4) as usize];
            if sc.CopyPixels(std::ptr::null(), n * 4, &mut px).is_err() {
                return WHITE;
            }
            let (mut r, mut g, mut b, mut tw) = (0f64, 0f64, 0f64, 0f64);
            for p in px.chunks(4) {
                let a = p[3] as f64 / 255.0;
                if a <= 0.01 {
                    continue;
                }
                let (bb, gg, rr) = (p[0] as f64 / a, p[1] as f64 / a, p[2] as f64 / a);
                let mx = rr.max(gg).max(bb);
                let mn = rr.min(gg).min(bb);
                let sat = if mx <= 0.0 { 0.0 } else { (mx - mn) / mx };
                let wt = 0.05 + sat * sat * (mx / 255.0) * 4.0;
                r += rr * wt;
                g += gg * wt;
                b += bb * wt;
                tw += wt;
            }
            if tw <= 0.0 {
                return WHITE;
            }
            r /= tw;
            g /= tw;
            b /= tw;
            let m = r.max(g).max(b);
            if m < 1.0 {
                return WHITE;
            }
            let k = 235.0 / m;
            r *= k;
            g *= k;
            b *= k;
            let low = r.min(g).min(b);
            if (235.0 - low) / 235.0 < 0.18 {
                return WHITE;
            }
            C((r / 255.0) as f32, (g / 255.0) as f32, (b / 255.0) as f32, 1.0)
        }
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        unsafe {
            if !self.dib.is_invalid() {
                SelectObject(self.memdc, self.old);
                let _ = DeleteObject(self.dib.into());
            }
            let _ = DeleteDC(self.memdc);
        }
    }
}

/// Pencere icin gecerli DPI (96 = %100).
pub fn window_dpi(hwnd: HWND) -> f32 {
    unsafe {
        let d = windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd);
        if d == 0 {
            96.0
        } else {
            d as f32
        }
    }
}

#[allow(dead_code)]
pub fn destroy_icon(i: HICON) {
    unsafe {
        let _ = DestroyIcon(i);
    }
}
