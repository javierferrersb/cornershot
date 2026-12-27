//! The material of the editor and its menus: a tint over a blur of what is behind it, a
//! thin edge and a soft shadow. All of it can change its size without new drawing.

use crate::gfx::*;
use crate::system;
use crate::theme::Edge;
use windows::UI::Composition::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::*;
use windows::core::*;

/// A picture of which only the middle grows; the corners keep their size.
fn stretchy(g: &Gfx, p: &Picture, corner: f32) -> Result<SpriteVisual> {
    let b = g.comp.CreateNineGridBrush()?;
    b.SetSource(&p.brush)?;
    b.SetInsets(corner)?;
    b.SetIsCenterHollow(true)?;
    let s = g.comp.CreateSpriteVisual()?;
    s.SetBrush(&b)?;
    Ok(s)
}

pub struct Glass {
    pub root: ContainerVisual,
    form: CompositionRoundedRectangleGeometry,
    back: SpriteVisual,
    /// Hides the blur during a movement: the blur is slow, and it changes with each step.
    calm: SpriteVisual,
    tint: SpriteVisual,
    edge: SpriteVisual,
    line: Picture,
    radius: f32,
}

impl Glass {
    /// `tint` hides a part of the background, as much as its opacity says.
    pub fn new(g: &Gfx, radius: f32, tint: Rgba, edge: Edge) -> Result<Glass> {
        let root = g.comp.CreateContainerVisual()?;
        let form = g.comp.CreateRoundedRectangleGeometry()?;
        form.SetCornerRadius(v2(radius, radius))?;
        let back = g.comp.CreateSpriteVisual()?;
        back.SetBrush(&g.comp.CreateHostBackdropBrush()?)?;
        let a = if system::transparency() { tint[3] } else { 1.0 };
        let [r, g_, b] = [tint[0], tint[1], tint[2]].map(|v| (v * 255.0).round() as u8);
        let tint = g.solid(argb((a * 255.0) as u8, r, g_, b))?;
        let calm = g.solid(argb(255, r, g_, b))?;
        calm.SetOpacity(0.0)?;
        let n = 2.0 * radius.ceil() + 6.0;
        let line = g.picture(n, n)?;
        line.draw(|p| {
            let r = (radius - 0.5).max(0.0);
            p.frame(0.5, 0.5, n - 1.0, n - 1.0, r, 1.0, edge.line)?;
            let r = (radius - 1.5).max(0.0);
            p.frame(1.5, 1.5, n - 3.0, n - 3.0, r, 1.0, edge.rim)
        })?;
        let edge = stretchy(g, &line, radius.ceil() + 2.0)?;
        let c = root.Children()?;
        for v in [&back, &calm, &tint] {
            let clip = g.comp.CreateGeometricClipWithGeometry(&form)?;
            v.SetClip(&clip)?;
            c.InsertAtTop(v)?;
        }
        c.InsertAtTop(&edge)?;
        Ok(Glass {
            root,
            form,
            back,
            calm,
            tint,
            edge,
            line,
            radius,
        })
    }
    pub fn hold_still(&self) -> Result<()> {
        self.calm.StopAnimation(h!("Opacity"))?;
        self.calm.SetOpacity(1.0)?;
        self.back.SetIsVisible(false)
    }
    pub fn wake(&self, g: &Gfx, ms: u32) -> Result<()> {
        self.back.SetIsVisible(true)?;
        g.fade(&self.calm.cast()?, 0.0, ms)
    }
    pub fn size(&self, w: f32, h: f32) -> Result<()> {
        self.form.SetSize(v2(w, h))?;
        for v in [&self.back, &self.calm, &self.tint, &self.edge] {
            v.SetSize(v2(w, h))?;
        }
        debug_assert!(self.line.sprite.Size()?.x > self.radius);
        self.root.SetSize(v2(w, h))
    }
}

/// How far a shadow goes past its window, at 100 %.
pub const REACH: f32 = 44.0;

/// The shadow around a window. There is none below the window: glass would show it.
pub struct Shade {
    pub sprite: SpriteVisual,
    _pic: Picture,
    pub reach: f32,
}

impl Shade {
    pub fn new(g: &Gfx, radius: f32, k: f32, small: bool) -> Result<Shade> {
        let part = if small { 0.45 } else { 1.0 };
        let reach = (REACH * k * part).round();
        let n = 2.0 * (reach + radius.ceil()) + 4.0;
        let pic = g.picture(n, n)?;
        let aux = g.context()?;
        pic.draw(|p| unsafe {
            let form = aux.CreateCommandList()?;
            aux.SetTarget(&form);
            aux.BeginDraw();
            let box_ = |c: &ID2D1DeviceContext, b: &ID2D1SolidColorBrush| {
                let side = n - 2.0 * reach;
                let r = D2D1_ROUNDED_RECT {
                    rect: rf(reach, reach, side, side),
                    radiusX: radius,
                    radiusY: radius,
                };
                c.FillRoundedRectangle(&r, b)
            };
            box_(&aux, &p.ink([0.0, 0.0, 0.0, 1.0])?);
            aux.EndDraw(None, None)?;
            form.Close()?;
            for (blur, down, dark) in [(0.30, 0.25, 0.30), (0.09, 0.04, 0.16)] {
                let e = p.ctx.CreateEffect(&CLSID_D2D1Shadow)?;
                e.SetInput(0, &form, true);
                e.SetValue(
                    D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                    D2D1_PROPERTY_TYPE_FLOAT,
                    &(reach * blur).to_le_bytes(),
                )?;
                let c = [0.0f32, 0.0, 0.0, dark].map(f32::to_le_bytes).concat();
                e.SetValue(
                    D2D1_SHADOW_PROP_COLOR.0 as u32,
                    D2D1_PROPERTY_TYPE_VECTOR4,
                    &c,
                )?;
                p.ctx.DrawImage(
                    &e.GetOutput()?,
                    Some(&v2(0.0, reach * down)),
                    None,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    D2D1_COMPOSITE_MODE_SOURCE_OVER,
                );
            }
            p.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            box_(p.ctx, &p.ink([0.0; 4])?);
            p.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            Ok(())
        })?;
        Ok(Shade {
            sprite: stretchy(g, &pic, reach + radius.ceil() + 1.0)?,
            _pic: pic,
            reach,
        })
    }
    /// `w` and `h` are the size of the window.
    pub fn size(&self, w: f32, h: f32) -> Result<()> {
        self.sprite
            .SetSize(v2(w + 2.0 * self.reach, h + 2.0 * self.reach))
    }
}

/// Lets the glass of this window see the screen behind it.
pub fn see_through(h: HWND) {
    let on = BOOL::from(true);
    let _ = unsafe {
        DwmSetWindowAttribute(
            h,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &on as *const _ as _,
            size_of::<BOOL>() as u32,
        )
    };
}
