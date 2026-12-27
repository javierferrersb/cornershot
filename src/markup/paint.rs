//! Draws the marks with Direct2D: the same code for the screen and for the saved picture.

use super::mark::*;
use crate::gfx::*;
use crate::image::Image;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::*;
use windows_numerics::Matrix3x2;

/// Loupes can stand on loupes. This is how deep they show each other.
const DEEP: u32 = 3;
/// The space between a text and the edge of its box, as a part of the letter size.
const PAD: f32 = 0.25;
const DIM: Rgba = [0.0, 0.0, 0.0, 0.45];

pub struct Painter {
    /// Records drawings, for shadows and for the saved picture.
    aux: ID2D1DeviceContext,
    dwrite: IDWriteFactory,
    round: ID2D1StrokeStyle1,
    square: ID2D1StrokeStyle1,
    dash: ID2D1StrokeStyle1,
}

fn v(q: P) -> windows_numerics::Vector2 {
    v2(q.x, q.y)
}

/// The view of the picture: its scale, and the place of its corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub k: f32,
    pub at: P,
}
impl View {
    pub fn to(&self, q: P) -> P {
        q * self.k + self.at
    }
    pub fn from(&self, q: P) -> P {
        (q - self.at) * (1.0 / self.k)
    }
    pub fn boxed(&self, b: &Bx) -> Bx {
        let (a, z) = (self.to(p(b.l, b.t)), self.to(p(b.r, b.b)));
        Bx::new(a.x, a.y, z.x, z.y)
    }
}

/// Path data for the graphics card.
pub fn geometry(ctx: &ID2D1DeviceContext, path: &[Seg]) -> Result<ID2D1PathGeometry1> {
    unsafe {
        let factory: ID2D1Factory1 = ctx.GetFactory()?.cast()?;
        let g = factory.CreatePathGeometry()?;
        let sink = g.Open()?;
        let mut open = false;
        for s in path {
            match *s {
                Seg::M(a) => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    sink.BeginFigure(v(a), D2D1_FIGURE_BEGIN_FILLED);
                    open = true;
                }
                Seg::L(a) => sink.AddLine(v(a)),
                Seg::C(a, b, c) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: v(a),
                    point2: v(b),
                    point3: v(c),
                }),
                Seg::Z => {
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    open = false;
                }
            }
        }
        if open {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close()?;
        Ok(g)
    }
}

/// Lines that shake like a pencil. The same shape always shakes the same way.
fn shaky(path: &[Seg], width: f32) -> Vec<Vec<P>> {
    let mut out = Vec::new();
    let mut seed = 7u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as f32 / 32768.0 - 1.0
    };
    let step = (width * 0.8).max(1.5);
    for l in flat(path) {
        for _ in 0..4 {
            let mut line = Vec::new();
            for w in l.windows(2) {
                let n = ((w[1] - w[0]).len() / step).ceil().max(1.0);
                for i in 0..n as usize {
                    let q = w[0] + (w[1] - w[0]) * (i as f32 / n);
                    line.push(q + p(noise(), noise()) * (width * 0.42));
                }
            }
            line.extend(l.last());
            out.push(line);
        }
    }
    out
}

impl Painter {
    pub fn new(g: &Gfx) -> Result<Painter> {
        unsafe {
            let aux = g.context()?;
            let factory: ID2D1Factory1 = aux.GetFactory()?.cast()?;
            let style = |cap, join, dashes: Option<&[f32]>| {
                factory.CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES1 {
                        startCap: cap,
                        endCap: cap,
                        dashCap: D2D1_CAP_STYLE_FLAT,
                        lineJoin: join,
                        miterLimit: 10.0,
                        dashStyle: if dashes.is_some() {
                            D2D1_DASH_STYLE_CUSTOM
                        } else {
                            D2D1_DASH_STYLE_SOLID
                        },
                        ..Default::default()
                    },
                    dashes,
                )
            };
            Ok(Painter {
                round: style(D2D1_CAP_STYLE_ROUND, D2D1_LINE_JOIN_ROUND, None)?,
                square: style(D2D1_CAP_STYLE_FLAT, D2D1_LINE_JOIN_MITER, None)?,
                dash: style(D2D1_CAP_STYLE_FLAT, D2D1_LINE_JOIN_MITER, Some(&[3.0, 2.0]))?,
                dwrite: g.dwrite.clone(),
                aux,
            })
        }
    }

    /// The picture in the memory of the graphics card.
    pub fn photo(&self, img: &Image) -> Result<ID2D1Bitmap1> {
        bitmap(&self.aux, img)
    }

    // ------------------------------------------------------------ text

    /// The place of the text in its mark: corner and size.
    fn text_box(m: &Mark) -> Bx {
        let b = m.bounds();
        let pad = m.font.size * PAD;
        match m.kind {
            Kind::Oval | Kind::Star | Kind::Polygon => {
                Bx::around(b.mid(), b.w() * 0.72, b.h() * 0.72)
            }
            _ => Bx::new(b.l + pad, b.t, (b.r - pad).max(b.l + pad + 1.0), b.b),
        }
    }

    pub fn layout(&self, m: &Mark) -> Result<(IDWriteTextLayout, P)> {
        let b = Painter::text_box(m);
        let f = &m.font;
        let t: Vec<u16> = m.text.encode_utf16().collect();
        unsafe {
            let form = self.dwrite.CreateTextFormat(
                &HSTRING::from(&f.name),
                None,
                if f.bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                if f.italic {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                },
                DWRITE_FONT_STRETCH_NORMAL,
                f.size,
                w!("en-us"),
            )?;
            form.SetTextAlignment(match f.align {
                0 => DWRITE_TEXT_ALIGNMENT_LEADING,
                1 => DWRITE_TEXT_ALIGNMENT_CENTER,
                _ => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            form.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let l = self
                .dwrite
                .CreateTextLayout(&t, &form, b.w().max(1.0), b.h().max(1.0))?;
            if f.underline {
                l.SetUnderline(
                    true,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: t.len() as u32,
                    },
                )?;
            }
            Ok((l, p(b.l, b.t)))
        }
    }

    /// Gives a text box the size of its words. A width that a person chose stays.
    pub fn fit(&self, m: &mut Mark) -> Result<()> {
        if m.kind != Kind::Text {
            return Ok(());
        }
        let chosen = m.amount > 0.0;
        let mut wide = m.clone();
        wide.bx = m.bx.norm();
        if !chosen {
            wide.bx.r = wide.bx.l + 100_000.0;
        }
        let mut n = DWRITE_TEXT_METRICS::default();
        unsafe { self.layout(&wide)?.0.GetMetrics(&mut n)? };
        let size = m.font.size;
        let old = m.bx.norm();
        let w = if chosen {
            old.w()
        } else {
            n.widthIncludingTrailingWhitespace + size * (PAD * 2.0 + 0.1)
        };
        // It grows from its fixed side: the left, the middle or the right.
        let l = old.l + (old.w() - w) * f32::from(m.font.align) / 2.0;
        m.bx = Bx::new(l, old.t, l + w.max(size), old.t + n.height.max(size * 1.2));
        Ok(())
    }

    // ------------------------------------------------------------ marks

    fn stroke(&self, ctx: &ID2D1DeviceContext, m: &Mark, path: &[Seg]) -> Result<()> {
        let Some(c) = m.style.line.filter(|_| m.style.width > 0.0) else {
            return Ok(());
        };
        let pen = Pen {
            ctx,
            dwrite: &self.dwrite,
            corner: v2(0.0, 0.0),
        };
        let ink = pen.ink(c)?;
        let width = m.style.width;
        unsafe {
            if m.style.rough {
                for l in shaky(path, width) {
                    let mut s = Vec::new();
                    for (i, q) in l.iter().enumerate() {
                        s.push(if i == 0 { Seg::M(*q) } else { Seg::L(*q) });
                    }
                    ctx.DrawGeometry(&geometry(ctx, &s)?, &ink, width * 0.35, &self.round);
                }
                return Ok(());
            }
            let form = if m.style.dash {
                &self.dash
            } else if m.kind == Kind::Sketch {
                &self.round
            } else {
                &self.square
            };
            ctx.DrawGeometry(&geometry(ctx, path)?, &ink, width, form);
        }
        Ok(())
    }

    fn body(&self, ctx: &ID2D1DeviceContext, m: &Mark) -> Result<()> {
        let pen = Pen {
            ctx,
            dwrite: &self.dwrite,
            corner: v2(0.0, 0.0),
        };
        let path = m.outline();
        if let (Some(c), false) = (m.style.fill, matches!(m.kind, Kind::Line | Kind::Sketch)) {
            unsafe { ctx.FillGeometry(&geometry(ctx, &path)?, &pen.ink(c)?, None) };
        }
        self.stroke(ctx, m, &path)?;
        if m.is_line() {
            let c = m.style.line.unwrap_or_default();
            for [a, b, d] in m.line().1 {
                let head = [Seg::M(a), Seg::L(b), Seg::L(d), Seg::Z];
                unsafe { ctx.FillGeometry(&geometry(ctx, &head)?, &pen.ink(c)?, None) };
            }
        }
        if !m.text.is_empty() {
            let (l, at) = self.layout(m)?;
            let ink = pen.ink(m.font.color)?;
            let how = D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
            unsafe { ctx.DrawTextLayout(v(at), &l, &ink, how) };
        }
        Ok(())
    }

    /// Draws `m` with its shadow. The shadow is a blurred copy, made by the graphics card.
    fn shadow(&self, ctx: &ID2D1DeviceContext, m: &Mark, unit: f32) -> Result<()> {
        unsafe {
            let mut t = Matrix3x2::default();
            ctx.GetTransform(&mut t);
            let list = self.aux.CreateCommandList()?;
            self.aux.SetTarget(&list);
            self.aux.BeginDraw();
            self.aux.SetTransform(&t);
            let r = self.body(&self.aux, m);
            self.aux.EndDraw(None, None)?;
            r?;
            list.Close()?;
            let e = ctx.CreateEffect(&CLSID_D2D1Shadow)?;
            e.SetInput(0, &list, true);
            e.SetValue(
                D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                D2D1_PROPERTY_TYPE_FLOAT,
                &(2.6 * unit * t.m11).to_le_bytes(),
            )?;
            let c = [0.0f32, 0.0, 0.0, 0.55].map(f32::to_le_bytes).concat();
            e.SetValue(
                D2D1_SHADOW_PROP_COLOR.0 as u32,
                D2D1_PROPERTY_TYPE_VECTOR4,
                &c,
            )?;
            ctx.SetTransform(&scaled(1.0, v2(0.0, 0.0)));
            ctx.DrawImage(
                &e.GetOutput()?,
                Some(&v2(0.0, 2.6 * unit * t.m11)),
                None,
                D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
            ctx.SetTransform(&t);
        }
        Ok(())
    }

    /// Shows the picture and the marks below the loupe, larger and in a circle.
    fn loupe(&self, ctx: &ID2D1DeviceContext, s: &Scene, i: usize, deep: u32) -> Result<()> {
        let m = &s.marks[i];
        unsafe {
            let circle = geometry(ctx, &m.outline())?;
            let mut layer = D2D1_LAYER_PARAMETERS1 {
                contentBounds: D2D_RECT_F {
                    left: f32::MIN,
                    top: f32::MIN,
                    right: f32::MAX,
                    bottom: f32::MAX,
                },
                geometricMask: std::mem::ManuallyDrop::new(Some(circle.cast()?)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: scaled(1.0, v2(0.0, 0.0)),
                opacity: 1.0,
                ..Default::default()
            };
            let mut t = Matrix3x2::default();
            ctx.GetTransform(&mut t);
            ctx.PushLayer(&layer, None);
            let (c, z) = (m.bounds().mid(), m.amount);
            ctx.SetTransform(&Matrix3x2 {
                m11: t.m11 * z,
                m12: 0.0,
                m21: 0.0,
                m22: t.m22 * z,
                m31: t.m31 + c.x * t.m11 * (1.0 - z),
                m32: t.m32 + c.y * t.m22 * (1.0 - z),
            });
            let size = rf(0.0, 0.0, s.size.r, s.size.b);
            let how = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
            ctx.DrawBitmap(s.base, Some(&size), 1.0, how, None, None);
            let r = self.some(ctx, s, i, deep + 1);
            ctx.SetTransform(&t);
            ctx.PopLayer();
            std::mem::ManuallyDrop::drop(&mut layer.geometricMask);
            r?;
        }
        self.stroke(ctx, m, &m.outline())
    }

    /// Draws the first `n` marks.
    fn some(&self, ctx: &ID2D1DeviceContext, s: &Scene, n: usize, deep: u32) -> Result<()> {
        for (i, m) in s.marks[..n].iter().enumerate() {
            if m.style.shadow {
                self.shadow(ctx, m, s.unit)?;
            }
            match m.kind {
                Kind::Highlight => {}
                Kind::Loupe if deep < DEEP => self.loupe(ctx, s, i, deep)?,
                _ => self.body(ctx, m)?,
            }
        }
        Ok(())
    }

    /// Draws all marks on a clear surface, in the coordinates of the picture.
    pub fn marks(&self, ctx: &ID2D1DeviceContext, s: &Scene) -> Result<()> {
        let lit: Vec<Bx> = s
            .marks
            .iter()
            .filter(|m| m.kind == Kind::Highlight)
            .map(|m| m.bounds())
            .collect();
        if !lit.is_empty() {
            self.dim(ctx, &s.size, &lit, DIM)?;
        }
        self.some(ctx, s, s.marks.len(), 0)
    }

    /// Makes a box darker, except in some places. For a surface with nothing on it.
    pub fn dim(&self, ctx: &ID2D1DeviceContext, all: &Bx, lit: &[Bx], c: Rgba) -> Result<()> {
        let pen = Pen {
            ctx,
            dwrite: &self.dwrite,
            corner: v2(0.0, 0.0),
        };
        unsafe {
            let r = |b: &Bx| rf(b.l, b.t, b.w(), b.h());
            ctx.FillRectangle(&r(all), &pen.ink(c)?);
            ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            for b in lit {
                ctx.FillRectangle(&r(&b.clip(all)), &pen.ink([0.0; 4])?);
            }
            ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
        Ok(())
    }

    /// The finished picture, in its full size.
    pub fn finish(&self, doc: &Doc, unit: f32) -> Result<Image> {
        if doc.marks.is_empty() {
            return Ok((*doc.img).clone());
        }
        let (w, h) = (doc.img.w, doc.img.h);
        let c = &self.aux;
        unsafe {
            let base = bitmap(c, &doc.img)?;
            let ink = empty_bitmap(c, w, h, None, D2D1_BITMAP_OPTIONS_TARGET)?;
            let all = empty_bitmap(c, w, h, None, D2D1_BITMAP_OPTIONS_TARGET)?;
            let read = empty_bitmap(
                c,
                w,
                h,
                None,
                D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            )?;
            // Shadows use the first context for their records, so this needs its own.
            let own = {
                let d = c.GetDevice()?;
                d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?
            };
            own.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            own.SetTarget(&ink);
            own.BeginDraw();
            own.Clear(None);
            let r = self.marks(
                &own,
                &Scene {
                    base: &base,
                    marks: &doc.marks,
                    size: doc.size(),
                    unit,
                },
            );
            own.EndDraw(None, None)?;
            r?;
            own.SetTarget(&all);
            own.BeginDraw();
            own.Clear(None);
            for b in [&base, &ink] {
                let how = D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
                own.DrawBitmap(b, None, 1.0, how, None, None);
            }
            own.EndDraw(None, None)?;
            read.CopyFromBitmap(None, &all, None)?;
            let m = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let row = (w * 4) as usize;
            let mut px = Vec::with_capacity(row * h as usize);
            for y in 0..h as usize {
                let from = m.bits.add(y * m.pitch as usize);
                px.extend_from_slice(std::slice::from_raw_parts(from, row));
            }
            read.Unmap()?;
            Ok(doc.img.drawn_over(px))
        }
    }
}

/// Everything that a drawing of the marks needs.
pub struct Scene<'a> {
    pub base: &'a ID2D1Bitmap1,
    pub marks: &'a [Mark],
    pub size: Bx,
    /// The size of one point (1/96 inch) in pixels of the picture.
    pub unit: f32,
}
