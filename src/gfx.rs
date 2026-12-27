//! The GPU side: one compositor, plus Direct2D for the few pictures that need drawing.

use crate::image::Image;
use std::cell::Cell;
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::System::WinRT::*;
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2, Vector3};

pub fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { x, y }
}
pub fn v3s(x: f32, y: f32, z: f32) -> Vector3 {
    Vector3 { x, y, z }
}
pub fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { x, y, z: 0.0 }
}
pub fn argb(a: u8, r: u8, g: u8, b: u8) -> Color {
    Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

/// Writes problems of the interface to the log.
pub fn ok(r: Result<()>) {
    if let Err(e) = r {
        crate::log(&format!("ui: {e}"));
        // The graphics driver restarted. A new process is the reliable way back.
        if matches!(e.code().0 as u32, 0x887A_0005 | 0x887A_0007 | 0x8899_000C) {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("--restart").spawn();
            }
            std::process::exit(2);
        }
    }
}

pub fn time(ms: u32) -> windows_time::TimeSpan {
    windows_time::TimeSpan {
        duration: ms as i64 * 10_000,
    }
}

pub fn d3d_device() -> Result<ID3D11Device> {
    let mut last = Error::from(E_FAIL);
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let mut dev = None;
        let r = unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                None,
            )
        };
        match (r, dev) {
            (Ok(()), Some(d)) => return Ok(d),
            (Err(e), _) => last = e,
            _ => {}
        }
    }
    Err(last)
}

#[derive(Clone)]
pub struct Gfx {
    pub comp: Compositor,
    dev: CompositionGraphicsDevice,
    d2d: ID2D1Device,
    pub dwrite: IDWriteFactory,
    _queue: windows::System::DispatcherQueueController,
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?;
            let comp = Compositor::new()?;
            let d2d = D2D1CreateDevice(&d3d_device()?.cast::<IDXGIDevice>()?, None)?;
            let dev = comp
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&d2d)?;
            Ok(Gfx {
                comp,
                dev,
                d2d,
                dwrite: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                _queue: queue,
            })
        }
    }

    /// A drawing context that is not tied to a surface of the screen.
    pub fn context(&self) -> Result<ID2D1DeviceContext> {
        unsafe {
            let c = self
                .d2d
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            c.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(c)
        }
    }

    /// Draws a small picture and gives how much each pixel is covered, 0 to 255.
    pub fn cover(&self, w: i32, h: i32, f: impl FnOnce(&Pen) -> Result<()>) -> Result<Vec<u8>> {
        let c = self.context()?;
        let page = empty_bitmap(&c, w, h, None, D2D1_BITMAP_OPTIONS_TARGET)?;
        let kind = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        let read = empty_bitmap(&c, w, h, None, kind)?;
        unsafe {
            c.SetTarget(&page);
            c.BeginDraw();
            c.Clear(None);
            let r = f(&Pen {
                ctx: &c,
                dwrite: &self.dwrite,
                corner: v2(0.0, 0.0),
            });
            c.EndDraw(None, None)?;
            r?;
            read.CopyFromBitmap(None, &page, None)?;
            let m = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let at = |x: i32, y: i32| {
                *m.bits
                    .add(y as usize * m.pitch as usize + x as usize * 4 + 3)
            };
            let out = (0..w * h).map(|i| at(i % w, i / w)).collect();
            read.Unmap()?;
            Ok(out)
        }
    }

    pub fn attach(&self, hwnd: HWND) -> Result<(DesktopWindowTarget, ContainerVisual)> {
        let target = unsafe {
            self.comp
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(hwnd, true)?
        };
        let root = self.comp.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        Ok((target, root))
    }

    pub fn solid(&self, c: Color) -> Result<SpriteVisual> {
        let s = self.comp.CreateSpriteVisual()?;
        s.SetBrush(&self.comp.CreateColorBrushWithColor(c)?)?;
        Ok(s)
    }

    pub fn picture(&self, w: f32, h: f32) -> Result<Picture> {
        let (w, h) = (w.ceil().max(1.0), h.ceil().max(1.0));
        let surf = self.dev.CreateDrawingSurface(
            windows::Foundation::Size {
                Width: w,
                Height: h,
            },
            windows::Graphics::DirectX::DirectXPixelFormat::B8G8R8A8UIntNormalized,
            windows::Graphics::DirectX::DirectXAlphaMode::Premultiplied,
        )?;
        let sprite = self.comp.CreateSpriteVisual()?;
        let brush = self.comp.CreateSurfaceBrushWithSurface(&surf)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        sprite.SetBrush(&brush)?;
        sprite.SetSize(v2(w, h))?;
        Ok(Picture {
            sprite,
            brush,
            surf,
            size: Cell::new((w, h)),
            dwrite: self.dwrite.clone(),
        })
    }

    /// Width and line height of a digit; all digits are equally wide.
    pub fn digit_size(&self, size: f32) -> Result<(f32, f32)> {
        unsafe {
            let f = small_font(&self.dwrite, false, size)?;
            let t: Vec<u16> = "0000000000".encode_utf16().collect();
            let l = self.dwrite.CreateTextLayout(&t, &f, 9999.0, 999.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m)?;
            Ok((m.width / 10.0, m.height))
        }
    }

    /// The width of a line of text in the font of the interface.
    pub fn text_width(&self, s: &str, size: f32) -> Result<f32> {
        text_width(&self.dwrite, s, size)
    }

    /// The names of all fonts of this computer, and if they are for symbols.
    pub fn fonts(&self) -> Result<Vec<(String, bool)>> {
        let mut out = Vec::new();
        unsafe {
            let mut all = None;
            self.dwrite.GetSystemFontCollection(&mut all, false)?;
            let Some(all) = all else { return Ok(out) };
            for i in 0..all.GetFontFamilyCount() {
                let family = all.GetFontFamily(i)?;
                let names = family.GetFamilyNames()?;
                let mut name = [0u16; 128];
                if names.GetStringLength(0)? < 127 {
                    names.GetString(0, &mut name)?;
                    let n = name.iter().position(|c| *c == 0).unwrap_or(0);
                    let symbol = family.GetFont(0).is_ok_and(|f| f.IsSymbolFont().as_bool());
                    out.push((String::from_utf16_lossy(&name[..n]), symbol));
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// The curve of all movements: a fast start and a long soft end.
    pub fn ease(&self) -> Result<CubicBezierEasingFunction> {
        self.comp
            .CreateCubicBezierEasingFunction(v2(0.2, 0.9), v2(0.25, 1.0))
    }
    pub fn fade(&self, v: &ContainerVisual, to: f32, ms: u32) -> Result<()> {
        let a = self.comp.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(time(ms))?;
        v.StartAnimation(h!("Opacity"), &a)
    }
    pub fn grow(&self, v: &ContainerVisual, to: f32, ms: u32) -> Result<()> {
        self.move_to(v, h!("Scale"), v3s(to, to, 1.0), ms)
    }
    pub fn move_to(&self, v: &ContainerVisual, what: &HSTRING, to: Vector3, ms: u32) -> Result<()> {
        let a = self.comp.CreateVector3KeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &self.ease()?)?;
        a.SetDuration(time(ms))?;
        v.StartAnimation(what, &a)
    }

    pub fn round_clip(&self, w: f32, h: f32, r: f32) -> Result<CompositionClip> {
        let g = self.comp.CreateRoundedRectangleGeometry()?;
        g.SetSize(v2(w, h))?;
        g.SetCornerRadius(v2(r, r))?;
        self.comp.CreateGeometricClipWithGeometry(&g)?.cast()
    }
}

/// A visual with its own drawing surface.
pub struct Picture {
    pub sprite: SpriteVisual,
    pub brush: CompositionSurfaceBrush,
    surf: CompositionDrawingSurface,
    size: Cell<(f32, f32)>,
    dwrite: IDWriteFactory,
}

impl Picture {
    /// Changes the size; the content must be drawn again after this.
    pub fn resize(&self, w: f32, h: f32) -> Result<()> {
        let (w, h) = (w.ceil().max(1.0), h.ceil().max(1.0));
        if self.size.replace((w, h)) != (w, h) {
            let i: ICompositionDrawingSurfaceInterop = self.surf.cast()?;
            unsafe {
                i.Resize(SIZE {
                    cx: w as i32,
                    cy: h as i32,
                })?
            };
            self.sprite.SetSize(v2(w, h))?;
        }
        Ok(())
    }

    pub fn draw(&self, f: impl FnOnce(&Pen) -> Result<()>) -> Result<()> {
        unsafe {
            let i: ICompositionDrawingSurfaceInterop = self.surf.cast()?;
            let mut o = POINT::default();
            let ctx: ID2D1DeviceContext = i.BeginDraw(None, &mut o)?;
            ctx.SetDpi(96.0, 96.0);
            let corner = v2(o.x as f32, o.y as f32);
            ctx.SetTransform(&scaled(1.0, corner));
            // The surface can be a part of a larger one, so nothing may go past its edge.
            let (w, h) = self.size.get();
            ctx.PushAxisAlignedClip(&rf(0.0, 0.0, w, h), D2D1_ANTIALIAS_MODE_ALIASED);
            ctx.Clear(None);
            // ClearType needs an opaque background, and these surfaces have none.
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let r = f(&Pen {
                ctx: &ctx,
                dwrite: &self.dwrite,
                corner,
            });
            ctx.SetTransform(&scaled(1.0, corner));
            ctx.PopAxisAlignedClip();
            i.EndDraw()?;
            r
        }
    }
}

fn text_width(dwrite: &IDWriteFactory, s: &str, size: f32) -> Result<f32> {
    let t: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let f = small_font(dwrite, false, size)?;
        let l = dwrite.CreateTextLayout(&t, &f, 10_000.0, 100.0)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        l.GetMetrics(&mut m)?;
        Ok(m.widthIncludingTrailingWhitespace)
    }
}

pub type Rgba = [f32; 4];

pub struct Pen<'a> {
    pub ctx: &'a ID2D1DeviceContext,
    pub dwrite: &'a IDWriteFactory,
    /// Where the drawing starts on the surface.
    pub corner: Vector2,
}

/// Scales by `k`, then moves by `to`.
pub fn scaled(k: f32, to: Vector2) -> Matrix3x2 {
    Matrix3x2 {
        m11: k,
        m12: 0.0,
        m21: 0.0,
        m22: k,
        m31: to.x,
        m32: to.y,
    }
}

pub fn rf(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

impl Pen<'_> {
    pub fn ink(&self, c: Rgba) -> Result<ID2D1SolidColorBrush> {
        unsafe {
            self.ctx.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: c[0],
                    g: c[1],
                    b: c[2],
                    a: c[3],
                },
                None,
            )
        }
    }
    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) -> Result<()> {
        let rr = D2D1_ROUNDED_RECT {
            rect: rf(x, y, w, h),
            radiusX: r,
            radiusY: r,
        };
        unsafe { self.ctx.FillRoundedRectangle(&rr, &self.ink(c)?) };
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&self, x: f32, y: f32, w: f32, h: f32, r: f32, line: f32, c: Rgba) -> Result<()> {
        let rr = D2D1_ROUNDED_RECT {
            rect: rf(x, y, w, h),
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.ctx
                .DrawRoundedRectangle(&rr, &self.ink(c)?, line, None)
        };
        Ok(())
    }
    pub fn line(&self, a: (f32, f32), b: (f32, f32), line: f32, c: Rgba) -> Result<()> {
        unsafe {
            self.ctx
                .DrawLine(v2(a.0, a.1), v2(b.0, b.1), &self.ink(c)?, line, None)
        };
        Ok(())
    }
    pub fn disc(&self, x: f32, y: f32, r: f32, c: Rgba) -> Result<()> {
        let e = D2D1_ELLIPSE {
            point: v2(x, y),
            radiusX: r,
            radiusY: r,
        };
        unsafe { self.ctx.FillEllipse(&e, &self.ink(c)?) };
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &self,
        s: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        centre: bool,
        c: Rgba,
    ) -> Result<()> {
        unsafe {
            let f = small_font(self.dwrite, centre, size)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if centre {
                f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            let t: Vec<u16> = s.encode_utf16().collect();
            self.ctx.DrawText(
                &t,
                &f,
                &rf(x, y, w, h),
                &self.ink(c)?,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
    pub fn text_width(&self, s: &str, size: f32) -> Result<f32> {
        text_width(self.dwrite, s, size)
    }
    /// A line of text in its own font, in the middle of the height. A long one ends with
    /// three dots.
    pub fn text_in(&self, font: &str, s: &str, r: &D2D_RECT_F, size: f32, c: Rgba) -> Result<()> {
        unsafe {
            let f = self.dwrite.CreateTextFormat(
                &HSTRING::from(font),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let cut = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            f.SetTrimming(&cut, &self.dwrite.CreateEllipsisTrimmingSign(&f)?)?;
            let t: Vec<u16> = s.encode_utf16().collect();
            let how = D2D1_DRAW_TEXT_OPTIONS_CLIP;
            let mode = DWRITE_MEASURING_MODE_NATURAL;
            self.ctx.DrawText(&t, &f, r, &self.ink(c)?, how, mode);
        }
        Ok(())
    }
    /// Fills a round box with colors that change from left to right, or from top to bottom.
    pub fn sweep(&self, r: &D2D_RECT_F, round: f32, down: bool, colors: &[Rgba]) -> Result<()> {
        let last = (colors.len() - 1) as f32;
        let stop = |(i, c): (usize, &Rgba)| D2D1_GRADIENT_STOP {
            position: i as f32 / last,
            color: D2D1_COLOR_F {
                r: c[0],
                g: c[1],
                b: c[2],
                a: c[3],
            },
        };
        let stops: Vec<_> = colors.iter().enumerate().map(stop).collect();
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: v2(r.left, r.top),
            endPoint: if down {
                v2(r.left, r.bottom)
            } else {
                v2(r.right, r.top)
            },
        };
        unsafe {
            let t: ID2D1RenderTarget = self.ctx.cast()?;
            let (gamma, end) = (D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP);
            let stops = t.CreateGradientStopCollection(&stops, gamma, end)?;
            let brush = t.CreateLinearGradientBrush(&line, None, &stops)?;
            let rect = D2D1_ROUNDED_RECT {
                rect: *r,
                radiusX: round,
                radiusY: round,
            };
            self.ctx.FillRoundedRectangle(&rect, &brush);
        }
        Ok(())
    }
    /// Draws something that shows only in a box.
    pub fn inside(&self, r: &D2D_RECT_F, f: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe {
            self.ctx
                .PushAxisAlignedClip(r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE)
        };
        let done = f();
        unsafe { self.ctx.PopAxisAlignedClip() };
        done
    }
    /// Draws a line along a path, with round ends.
    pub fn path(&self, g: &ID2D1PathGeometry1, line: f32, c: Rgba) -> Result<()> {
        unsafe {
            let factory: ID2D1Factory1 = self.ctx.GetFactory()?.cast()?;
            let round = D2D1_STROKE_STYLE_PROPERTIES1 {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                ..Default::default()
            };
            let form = factory.CreateStrokeStyle(&round, None)?;
            self.ctx.DrawGeometry(g, &self.ink(c)?, line, &form);
        }
        Ok(())
    }
    pub fn image(&self, img: &Image, w: f32, h: f32) -> Result<()> {
        unsafe {
            let bmp = bitmap(self.ctx, img)?;
            self.ctx.DrawBitmap(
                &bmp,
                Some(&rf(0.0, 0.0, w, h)),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
        Ok(())
    }
}

/// Memory of the graphics card for a picture.
pub fn empty_bitmap(
    ctx: &ID2D1DeviceContext,
    w: i32,
    h: i32,
    px: Option<&[u8]>,
    kind: D2D1_BITMAP_OPTIONS,
) -> Result<ID2D1Bitmap1> {
    let size = D2D_SIZE_U {
        width: w as u32,
        height: h as u32,
    };
    let how = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: kind,
        ..Default::default()
    };
    unsafe { ctx.CreateBitmap(size, px.map(|p| p.as_ptr().cast()), (w * 4) as u32, &how) }
}

pub fn bitmap(ctx: &ID2D1DeviceContext, img: &Image) -> Result<ID2D1Bitmap1> {
    empty_bitmap(ctx, img.w, img.h, Some(&img.px), D2D1_BITMAP_OPTIONS_NONE)
}

/// A text of several lines with a fixed width.
pub fn block(
    dwrite: &IDWriteFactory,
    s: &str,
    w: f32,
    size: f32,
    bold: bool,
) -> Result<IDWriteTextLayout> {
    let t: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let l = dwrite.CreateTextLayout(&t, &small_font(dwrite, true, size)?, w, 10_000.0)?;
        if bold {
            let all = DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: t.len() as u32,
            };
            l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, all)?;
        }
        Ok(l)
    }
}
pub fn block_height(l: &IDWriteTextLayout) -> Result<f32> {
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe { l.GetMetrics(&mut m)? };
    Ok(m.height)
}

fn small_font(dwrite: &IDWriteFactory, normal: bool, size: f32) -> Result<IDWriteTextFormat> {
    let weight = if normal {
        DWRITE_FONT_WEIGHT_NORMAL
    } else {
        DWRITE_FONT_WEIGHT_MEDIUM
    };
    unsafe {
        dwrite.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )
    }
}
