//! The layers of the editor: the picture, the marks, and everything that is only help,
//! such as handles and selections.

use super::crop;
use super::editor::*;
use super::icons;
use super::mark::*;
use super::ocr;
use super::paint::{Scene, geometry};
use super::parts::{ROUND, icon};
use super::shell::Window;
use crate::gfx::*;
use crate::theme::part;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::*;

const SELECTED: Rgba = [0.10, 0.48, 1.0, 0.34];
const YELLOW: Rgba = [1.0, 0.80, 0.0, 1.0];
const WHITE: Rgba = [1.0; 4];
const GREEN: Rgba = [0.20, 0.78, 0.35, 1.0];

/// The radius of a handle, in points.
pub const KNOB: f32 = 5.0;

/// The places of the eight handles of a box, from -1 to 1.
pub fn sides() -> impl Iterator<Item = (i8, i8)> {
    (-1..=1)
        .flat_map(|y| (-1..=1).map(move |x| (x, y)))
        .filter(|s| *s != (0, 0))
}
pub fn side_place(b: &Bx, s: (i8, i8)) -> P {
    b.at(p((s.0 + 1) as f32 / 2.0, (s.1 + 1) as f32 / 2.0))
}

/// The round handle of a mark or a frame.
pub fn knob(pen: &Pen, at: P, k: f32, c: Rgba) -> Result<()> {
    let r = KNOB * k;
    pen.disc(at.x, at.y + 0.6 * k, r + 0.8 * k, [0.0, 0.0, 0.0, 0.22])?;
    pen.disc(at.x, at.y, r, WHITE)?;
    pen.disc(at.x, at.y, r - 1.3 * k, c)
}

/// The words "Copied" come and go in this time, and stay until the second one, in seconds.
pub const COPIED_IN: f32 = 0.4;
pub const COPIED_OUT: f32 = 1.5;

impl Editor {
    /// The part of the picture that is visible, in pixels of the window.
    pub fn visible(&self) -> Bx {
        let all = Bx::new(
            0.0,
            self.theme.design.toolbar() * self.k,
            self.size.0,
            self.size.1,
        );
        self.view.boxed(&self.doc.size()).clip(&all)
    }
    /// The middle of the button for text recognition.
    pub fn live_spot(&self) -> P {
        let v = self.visible();
        p(v.r - 27.0 * self.k, v.b - 27.0 * self.k)
    }
    /// The button below the picture that copies all text.
    pub fn copy_all_box(&self) -> Option<Bx> {
        let (c, k) = (self.live_spot(), self.k);
        self.lit.then(|| {
            Bx::new(
                c.x - 108.0 * k,
                c.y - 14.0 * k,
                c.x - 24.0 * k,
                c.y + 14.0 * k,
            )
        })
    }

    /// Draws in the coordinates of the picture.
    fn in_view(&self, pen: &Pen, f: impl FnOnce(&Pen) -> Result<()>) -> Result<()> {
        unsafe {
            let (w, h) = self.size;
            let top = self.theme.design.toolbar() * self.k;
            let below = rf(0.0, top, w, h - top);
            pen.ctx
                .PushAxisAlignedClip(&below, D2D1_ANTIALIAS_MODE_ALIASED);
            let at = v2(pen.corner.x + self.view.at.x, pen.corner.y + self.view.at.y);
            pen.ctx.SetTransform(&scaled(self.view.k, at));
            let r = f(pen);
            pen.ctx.SetTransform(&scaled(1.0, pen.corner));
            pen.ctx.PopAxisAlignedClip();
            r
        }
    }

    pub fn draw_photo(&self) -> Result<()> {
        let s = self.doc.size();
        self.base.draw(|pen| {
            self.in_view(pen, |pen| {
                let how = if self.moving() {
                    D2D1_INTERPOLATION_MODE_LINEAR
                } else if self.view.k >= 3.0 {
                    // From close, a person wants to see the pixels.
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                } else {
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
                };
                let to = rf(0.0, 0.0, s.r, s.b);
                unsafe {
                    pen.ctx
                        .DrawBitmap(&self.photo, Some(&to), 1.0, how, None, None)
                };
                Ok(())
            })?;
            if self.shot.opaque && self.fits {
                let b = self.view.boxed(&s);
                let c = [0.0, 0.0, 0.0, 0.14];
                pen.frame(b.l - 0.5, b.t - 0.5, b.w() + 1.0, b.h() + 1.0, 0.0, 1.0, c)?;
            }
            Ok(())
        })
    }

    pub fn draw_ink(&self) -> Result<()> {
        self.ink.draw(|pen| {
            if self.doc.marks.is_empty() {
                return Ok(());
            }
            let v = self.visible();
            let r = rf(v.l, v.t, v.w(), v.h());
            let how = D2D1_ANTIALIAS_MODE_PER_PRIMITIVE;
            unsafe { pen.ctx.PushAxisAlignedClip(&r, how) };
            let r = self.in_view(pen, |pen| {
                self.paint.marks(
                    pen.ctx,
                    &Scene {
                        base: &self.photo,
                        marks: &self.doc.marks,
                        size: self.doc.size(),
                        unit: self.unit,
                    },
                )
            });
            unsafe { pen.ctx.PopAxisAlignedClip() };
            r
        })
    }

    pub fn draw_bar(&self) -> Result<()> {
        self.bar.draw(|pen| self.look().paint(pen, self.k))
    }

    pub fn draw_top(&self) -> Result<()> {
        self.top.draw(|pen| {
            let k = self.k;
            let v = self.visible();
            if self.lit && !self.words.is_empty() {
                let rows: Vec<Bx> = self.rows(&self.words);
                self.paint.dim(pen.ctx, &v, &rows, [0.0, 0.0, 0.0, 0.42])?;
            }
            if let Some((a, b)) = self.read {
                for r in self.rows(&self.words[a..=b]) {
                    let r = r.clip(&v);
                    pen.fill(r.l, r.t, r.w(), r.h(), 2.0 * k, SELECTED)?;
                }
            }
            if let Some(f) = self.frame {
                crop::draw(pen, &self.paint, &f, &self.view, &v, k, self.theme.accent)?;
            } else {
                self.draw_selection(pen)?;
            }
            for (x, y) in [(self.guides.0, None), (None, self.guides.1)] {
                if let Some(x) = x {
                    let x = self.view.to(p(x, 0.0)).x.round() + 0.5;
                    pen.line((x, v.t), (x, v.b), k, YELLOW)?;
                }
                if let Some(y) = y {
                    let y = self.view.to(p(0.0, y)).y.round() + 0.5;
                    pen.line((v.l, y), (v.r, y), k, YELLOW)?;
                }
            }
            if !self.words.is_empty() && self.frame.is_none() {
                self.draw_live(pen)?;
            }
            Ok(())
        })
    }

    fn rows(&self, words: &[ocr::Word]) -> Vec<Bx> {
        let v = self.visible();
        ocr::rows(words)
            .iter()
            .map(|r| self.view.boxed(r))
            .filter(|r| r.b > v.t && r.t < v.b)
            .collect()
    }

    fn draw_selection(&self, pen: &Pen) -> Result<()> {
        let one = self.sel.len() == 1;
        for m in self.sel.iter().filter_map(|i| self.doc.marks.get(*i)) {
            if !one || matches!(m.kind, Kind::Text | Kind::Sketch | Kind::Marker) {
                let b = self.view.boxed(&m.bounds());
                pen.frame(
                    b.l,
                    b.t,
                    b.w(),
                    b.h(),
                    0.0,
                    self.k,
                    part(self.theme.accent, 0.7),
                )?;
            }
            if one {
                for (_, at, green) in m.handles() {
                    {
                        let c = if green { GREEN } else { self.theme.accent };
                        knob(pen, self.view.to(at), self.k, c)?;
                    };
                }
            }
        }
        self.draw_caret(pen)
    }

    /// The caret and the selection in a text that a person types.
    fn draw_caret(&self, pen: &Pen) -> Result<()> {
        let Some(e) = &self.edit else { return Ok(()) };
        let (l, at) = self.paint.layout(&self.doc.marks[e.mark])?;
        let v = &self.view;
        let (a, b) = e.words.range();
        unsafe {
            if a != b {
                let mut n = 0u32;
                let mut all = vec![DWRITE_HIT_TEST_METRICS::default(); 64];
                l.HitTestTextRange(a as u32, (b - a) as u32, at.x, at.y, Some(&mut all), &mut n)?;
                for m in &all[..(n as usize).min(64)] {
                    let q = Bx::new(m.left, m.top, m.left + m.width, m.top + m.height);
                    let q = v.boxed(&q);
                    pen.fill(q.l, q.t, q.w(), q.h(), 0.0, SELECTED)?;
                }
            } else if self.caret {
                let (mut x, mut y) = (0.0, 0.0);
                let mut m = DWRITE_HIT_TEST_METRICS::default();
                l.HitTestTextPosition(a as u32, false, &mut x, &mut y, &mut m)?;
                let from = v.to(p(x, y) + at);
                let w = (1.5 * self.k).max(1.0);
                pen.fill(
                    from.x - w / 2.0,
                    from.y,
                    w,
                    m.height * v.k,
                    0.0,
                    self.theme.accent,
                )?;
            }
        }
        Ok(())
    }

    /// After a click the button gets a little smaller for a moment, and a tick draws itself.
    fn draw_copy_all(&self, pen: &Pen, b: &Bx, back: Rgba, ink: Rgba) -> Result<()> {
        let k = self.k;
        let soft = |t: f32| 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
        let t = self.copied.map_or(0.0, |c| c.elapsed().as_secs_f32());
        let done = soft(t / 0.2) * (1.0 - soft((t - COPIED_OUT) / 0.2));
        let press = (t / 0.24).min(1.0) * std::f32::consts::PI;
        let r = b.grow(-1.6 * k * press.sin());
        let round = if self.theme.cupertino() {
            r.h() / 2.0
        } else {
            ROUND * k
        };
        pen.fill(r.l, r.t, r.w(), r.h(), round, back)?;
        let with = |a: f32| [ink[0], ink[1], ink[2], ink[3] * a];
        // The old words leave upwards, and the new ones come from below.
        let up = 5.0 * k;
        let size = 12.5 * k;
        if done < 1.0 {
            let (y, c) = (b.t - up * done, with(1.0 - done));
            pen.text("Copy All", b.l, y, b.w(), b.h(), size, true, c)?;
        }
        if done > 0.0 {
            let (y, c) = (b.t + up * (1.0 - done), with(done));
            let l = b.l + 17.0 * k;
            pen.text("Copied", l, y, b.r - l - 4.0 * k, b.h(), size, true, c)?;
            // The corners of the tick, and how much of its way is done.
            let at = |x: f32, y: f32| p(b.l + (10.0 + x) * k, b.t + (9.0 + y) * k);
            let (from, low, to) = (at(0.0, 5.4), at(3.6, 9.2), at(10.6, 0.8));
            let way = soft((t - 0.07) / 0.26);
            let (short, long) = ((way / 0.32).min(1.0), ((way - 0.32) / 0.68).max(0.0));
            let mut line = vec![Seg::M(from), Seg::L(from + (low - from) * short)];
            if long > 0.0 {
                line.push(Seg::L(low + (to - low) * long));
            }
            pen.path(&geometry(pen.ctx, &line)?, 1.7 * k, c)?;
        }
        Ok(())
    }

    fn draw_live(&self, pen: &Pen) -> Result<()> {
        let (c, k) = (self.live_spot(), self.k);
        let r = 15.0 * k;
        let look = self.theme;
        let solid = look.solid();
        let (back, ink) = if self.lit {
            (look.accent, look.on)
        } else {
            (solid, look.ink)
        };
        let square = |grow: f32, down: f32, c: Rgba| {
            let r = r + grow * k;
            let (x, y) = (self.live_spot().x - r, self.live_spot().y - r + down * k);
            let round = if look.cupertino() {
                r
            } else {
                (ROUND + 1.0 + grow) * k
            };
            pen.fill(x, y, r * 2.0, r * 2.0, round, c)
        };
        for i in 1..4 {
            square(i as f32 * 0.9, 1.0, [0.0, 0.0, 0.0, 0.07])?;
        }
        square(0.0, 0.0, back)?;
        let at = c * (1.0 / k) - p(9.0, 9.0);
        icon(pen, icons::LIVE_TEXT, at, 18.0, k, ink, 1.35)?;
        if let Some(b) = self.copy_all_box() {
            self.draw_copy_all(pen, &b, solid, look.ink)?;
        }
        Ok(())
    }
}
