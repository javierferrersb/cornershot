//! The light around the subject of a picture. One flash goes over the edge when the menu of a
//! right click opens. While the pointer is on an option for the subject, the edge stays white
//! and the flash comes again. The graphics card does all movement.

use super::mark::{P, Seg};
use super::paint::{View, geometry};
use crate::gfx::*;
use windows::UI::Composition::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::core::*;
use windows_numerics::Vector2;

const FLASH_MS: u32 = 1100;
const AGAIN_MS: u32 = 1900;
/// The start of the flash, to the left of the picture, and the way across its light. A width
/// of 1 is the width of the picture.
const AWAY: Vector2 = Vector2 { x: -0.7, y: 0.0 };
const LONG: Vector2 = Vector2 { x: 1.0, y: 0.6 };

pub struct Glow {
    pub root: ContainerVisual,
    /// The white edge with a soft light, and a soft shadow for white pictures.
    edge: Picture,
    /// A wider light. It shows only where the flash is.
    shine: Picture,
    flash: SpriteVisual,
    light: CompositionLinearGradientBrush,
    steady: bool,
    drawn: Option<(View, (f32, f32))>,
}

impl Glow {
    pub fn new(g: &Gfx) -> Result<Glow> {
        let root = g.comp.CreateContainerVisual()?;
        let (edge, shine) = (g.picture(1.0, 1.0)?, g.picture(1.0, 1.0)?);
        edge.sprite.SetOpacity(0.0)?;
        let light = g.comp.CreateLinearGradientBrush()?;
        light.SetStartPoint(AWAY)?;
        light.SetEndPoint(AWAY + LONG)?;
        for (at, a) in [(0.36, 0), (0.48, 255), (0.52, 255), (0.64, 0)] {
            let c = argb(a, 255, 255, 255);
            let stop = g.comp.CreateColorGradientStopWithOffsetAndColor(at, c)?;
            light.ColorStops()?.Append(&stop)?;
        }
        let brush = g.comp.CreateMaskBrush()?;
        brush.SetMask(&shine.brush)?;
        brush.SetSource(&light)?;
        let flash = g.comp.CreateSpriteVisual()?;
        flash.SetBrush(&brush)?;
        root.Children()?.InsertAtTop(&edge.sprite)?;
        root.Children()?.InsertAtTop(&flash)?;
        Ok(Glow {
            root,
            edge,
            shine,
            flash,
            light,
            steady: false,
            drawn: None,
        })
    }

    /// Draws the light for a view of the picture, if it is a new one.
    pub fn fit(
        &mut self,
        g: &Gfx,
        lines: &[Vec<P>],
        view: View,
        size: (f32, f32),
        k: f32,
    ) -> Result<()> {
        if self.drawn == Some((view, size)) {
            return Ok(());
        }
        let mut path = Vec::new();
        for l in lines {
            for (i, q) in l.iter().enumerate() {
                let q = view.to(*q);
                path.push(if i == 0 { Seg::M(q) } else { Seg::L(q) });
            }
            path.push(Seg::Z);
        }
        let aux = g.context()?;
        // One line, and its soft copies: blur, color and opacity.
        let draw = |pic: &Picture, wide: f32, soft: &[(f32, Rgba)]| -> Result<()> {
            pic.resize(size.0, size.1)?;
            pic.draw(|p| unsafe {
                let list = aux.CreateCommandList()?;
                aux.SetTarget(&list);
                aux.BeginDraw();
                let pen = Pen {
                    ctx: &aux,
                    dwrite: p.dwrite,
                    corner: v2(0.0, 0.0),
                };
                let r = pen.path(&geometry(&aux, &path)?, wide, [1.0; 4]);
                aux.EndDraw(None, None)?;
                r?;
                list.Close()?;
                for (blur, color) in soft {
                    let e = p.ctx.CreateEffect(&CLSID_D2D1Shadow)?;
                    e.SetInput(0, &list, true);
                    e.SetValue(
                        D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION.0 as u32,
                        D2D1_PROPERTY_TYPE_FLOAT,
                        &(blur * k).to_le_bytes(),
                    )?;
                    e.SetValue(
                        D2D1_SHADOW_PROP_COLOR.0 as u32,
                        D2D1_PROPERTY_TYPE_VECTOR4,
                        &color.map(f32::to_le_bytes).concat(),
                    )?;
                    p.ctx.DrawImage(
                        &e.GetOutput()?,
                        None,
                        None,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        Common::D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    );
                }
                p.path(&geometry(p.ctx, &path)?, wide, [1.0; 4])
            })
        };
        let (dark, white) = ([0.0, 0.0, 0.0, 0.55], [1.0; 4]);
        draw(
            &self.edge,
            2.4 * k,
            &[(5.0, dark), (1.6, dark), (3.0, white)],
        )?;
        draw(
            &self.shine,
            4.0 * k,
            &[(9.0, white), (4.0, white), (4.0, white)],
        )?;
        self.flash.SetSize(v2(size.0, size.1))?;
        self.drawn = Some((view, size));
        Ok(())
    }

    fn run(&self, g: &Gfx, again: bool) -> Result<()> {
        let line = g.comp.CreateLinearEasingFunction()?;
        let end = if again {
            FLASH_MS as f32 / AGAIN_MS as f32
        } else {
            1.0
        };
        // A brush in a mask ignores its own offset, so both of its points move.
        for (what, more) in [(h!("StartPoint"), v2(0.0, 0.0)), (h!("EndPoint"), LONG)] {
            let a = g.comp.CreateVector2KeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, AWAY + more)?;
            a.InsertKeyFrameWithEasingFunction(end, v2(1.0, 0.0) + more, &line)?;
            if again {
                a.InsertKeyFrame(1.0, v2(1.0, 0.0) + more)?;
                a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            }
            a.SetDuration(time(if again { AGAIN_MS } else { FLASH_MS }))?;
            self.light.StartAnimation(what, &a)?;
        }
        Ok(())
    }

    /// One flash over the edge.
    pub fn once(&self, g: &Gfx) -> Result<()> {
        self.run(g, false)
    }

    /// Turns the white edge on or off.
    pub fn steady(&mut self, g: &Gfx, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.steady, on) == on {
            return Ok(());
        }
        let edge: ContainerVisual = self.edge.sprite.cast()?;
        g.fade(&edge, on as u8 as f32, if on { 160 } else { 200 })?;
        if on {
            self.run(g, true)
        } else {
            self.light.StopAnimation(h!("StartPoint"))?;
            self.light.StopAnimation(h!("EndPoint"))?;
            self.light.SetStartPoint(AWAY)?;
            self.light.SetEndPoint(AWAY + LONG)
        }
    }
}
