//! The crosshair, camera and app icons, drawn in code so that every display scale is sharp.
//!
//! The numbers beside the crosshair are a part of the pointer picture. The display hardware
//! moves the pointer, so they never fall behind it. A window is always one frame late.

use crate::capture::header;
use crate::geom::Grip;
use crate::gfx::Gfx;
use std::cell::RefCell;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// One shape in a 32 by 32 space: distance to the edge (negative = inside).
type Shape = fn(f32, f32) -> f32;

fn bar(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let (qx, qy) = ((x - cx).abs() - hw + r, (y - cy).abs() - hh + r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}
fn circle(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r
}

/// `half` is half the width of the two lines.
fn crosshair(x: f32, y: f32, half: f32) -> f32 {
    let ring = circle(x, y, 16.0, 16.0, 4.5).abs() - 0.5;
    let h = bar(x, y, 16.0, 16.0, 12.0, half, 0.0);
    let v = bar(x, y, 16.0, 16.0, half, 12.0, 0.0);
    ring.min(h).min(v)
}

fn camera(x: f32, y: f32) -> f32 {
    let body = bar(x, y, 16.0, 17.0, 11.0, 7.5, 2.5).min(bar(x, y, 16.0, 9.5, 4.5, 2.5, 1.5));
    let lens = (circle(x, y, 16.0, 17.0, 4.6).abs() - 0.8).min(circle(x, y, 23.8, 12.6, 0.9));
    body.max(-lens)
}

fn finder(x: f32, y: f32) -> f32 {
    let frame = bar(x, y, 16.0, 16.0, 13.0, 11.0, 4.0).abs() - 1.4;
    let gaps = ((x - 16.0).abs() - 5.0).min((y - 16.0).abs() - 4.0);
    frame.max(-gaps).min(circle(x, y, 16.0, 16.0, 3.6))
}

/// For the taskbar while a recording runs: a click there stops it.
fn stop_sign(x: f32, y: f32) -> f32 {
    let ring = circle(x, y, 16.0, 16.0, 12.6).abs() - 1.4;
    ring.min(bar(x, y, 16.0, 16.0, 5.2, 5.2, 1.4))
}

/// An arrow with two heads. `(ux, uy)` is its direction, and `far` is half its length.
fn arrow(x: f32, y: f32, (ux, uy): (f32, f32), far: f32) -> f32 {
    let (x, y) = (x - 16.0, y - 16.0);
    let (along, side) = ((x * ux + y * uy).abs(), (x * uy - y * ux).abs());
    let shaft = (along - far + 2.0).max(side - 0.9);
    let head = (far - 5.0 - along).max((along + side * 1.1 - far) * 0.67);
    shaft.min(head)
}
const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn size_h(x: f32, y: f32) -> f32 {
    arrow(x, y, (1.0, 0.0), 11.0)
}
fn size_v(x: f32, y: f32) -> f32 {
    arrow(x, y, (0.0, 1.0), 11.0)
}
fn size_down(x: f32, y: f32) -> f32 {
    arrow(x, y, (HALF, HALF), 11.0)
}
fn size_up(x: f32, y: f32) -> f32 {
    arrow(x, y, (HALF, -HALF), 11.0)
}
fn size_all(x: f32, y: f32) -> f32 {
    size_h(x, y).min(size_v(x, y))
}

/// `ink` is the brightness of the shape; a halo is always white. Premultiplied BGRA.
fn pixels(shape: impl Fn(f32, f32) -> f32, size: i32, halo: f32, ink_light: f32) -> Vec<u8> {
    let k = 32.0 / size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    for i in 0..size * size {
        let (x, y) = (((i % size) as f32 + 0.5) * k, ((i / size) as f32 + 0.5) * k);
        let d = shape(x, y) / k;
        let ink = (0.5 - d).clamp(0.0, 1.0);
        let all = (0.5 - (d - halo)).clamp(0.0, 1.0) * if halo > 0.0 { 0.9 } else { 1.0 };
        let a = ink.max(all);
        let o = (i * 4) as usize;
        let white = (a - ink).max(0.0) + ink * ink_light;
        px[o..o + 3].fill((white * 255.0) as u8);
        px[o + 3] = (a * 255.0) as u8;
    }
    px
}

/// Windows multiplies the colors of an icon by their opacity itself. With colors that already
/// are multiplied, each soft white edge would become gray.
fn straight(px: &[u8]) -> Vec<u8> {
    let mut out = px.to_vec();
    for p in out.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for v in &mut p[..3] {
            let own = (*v as u32 * 255 + a / 2).checked_div(a).unwrap_or(0);
            *v = own.min(255) as u8;
        }
    }
    out
}

/// `px` is premultiplied BGRA.
fn make_icon(w: i32, h: i32, hot: i32, px: &[u8], icon: bool) -> Option<HICON> {
    assert_eq!(px.len(), (w * h * 4) as usize);
    let px = straight(px);
    unsafe {
        let mut bits = std::ptr::null_mut();
        let color =
            CreateDIBSection(None, &header(w, h), DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len());
        let mask = CreateBitmap(w, h, 1, 1, None);
        let info = ICONINFO {
            fIcon: icon.into(),
            xHotspot: hot as u32,
            yHotspot: hot as u32,
            hbmMask: mask,
            hbmColor: color,
        };
        let out = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        out
    }
}

/// The digits at one display scale: how much ink, and how much white edge, per pixel.
struct Digits {
    w: i32,
    h: i32,
    /// The space around a digit, for its white edge.
    pad: i32,
    /// From one digit to the next, and from one line to the next.
    step: f32,
    line: f32,
    ink: Vec<Vec<u8>>,
    edge: Vec<Vec<u8>>,
}

impl Digits {
    fn new(g: &Gfx, k: f32) -> windows::core::Result<Digits> {
        const AROUND: [(f32, f32); 8] = [
            (-1.0, 0.0),
            (1.0, 0.0),
            (0.0, -1.0),
            (0.0, 1.0),
            (-0.7, -0.7),
            (0.7, 0.7),
            (-0.7, 0.7),
            (0.7, -0.7),
        ];
        let size = 11.0 * k;
        let (step, line) = g.digit_size(size)?;
        // The edge is as thick on each display as at 100 %.
        let thick = k.max(1.0);
        let pad = thick.ceil() as i32 + 1;
        let (w, h) = (step.ceil() as i32 + 2 * pad, line.ceil() as i32 + 2 * pad);
        // Black and white letters get another smoothing, so each one has its real color.
        let draw = |n: usize, spots: &[(f32, f32)], c: [f32; 4]| {
            g.cover(w, h, |d| {
                let s = n.to_string();
                spots.iter().try_for_each(|(x, y)| {
                    let (x, y) = (pad as f32 + x * thick, pad as f32 + y * thick);
                    d.text(&s, x, y, w as f32, h as f32, size, false, c)
                })
            })
        };
        Ok(Digits {
            w,
            h,
            pad,
            step,
            line,
            ink: (0..10)
                .map(|n| draw(n, &[(0.0, 0.0)], [0.0, 0.0, 0.0, 1.0]))
                .collect::<Result<_, _>>()?,
            edge: (0..10)
                .map(|n| draw(n, &AROUND, [1.0, 1.0, 1.0, 0.75]))
                .collect::<Result<_, _>>()?,
        })
    }
}

/// Puts one color with the cover `a` over a premultiplied pixel.
fn over(px: &mut [u8], a: u8, white: bool) {
    let (a, back) = (a as u32, 255 - a as u32);
    for (i, v) in px.iter_mut().enumerate() {
        let c = if i == 3 || white { a } else { 0 };
        *v = (c + (*v as u32 * back + 127) / 255) as u8;
    }
}

/// A pointer picture; its active point has the same distance from the left and the top.
struct Art {
    w: i32,
    h: i32,
    hot: i32,
    px: Vec<u8>,
}

impl Art {
    fn new(shape: impl Fn(f32, f32) -> f32, k: f32) -> Art {
        // An odd size puts the centre of the cross on one exact pixel.
        let size = (32.0 * k) as i32 | 1;
        Art {
            w: size,
            h: size,
            hot: size / 2,
            px: pixels(shape, size, k.max(1.0), 0.0),
        }
    }

    /// The lines have a width of whole pixels, so they are sharp at each scale. The active
    /// point is always in them: a width of two is that pixel and the one before it.
    fn cross(k: f32) -> Art {
        let wide = k.round().max(1.0);
        let pixel = 32.0 / ((32.0 * k) as i32 | 1) as f32;
        let (half, side) = (wide / 2.0 * pixel, (wide + 1.0) % 2.0 / 2.0 * pixel);
        Art::new(|x, y| crosshair(x + side, y + side, half), k)
    }

    /// The same picture with two lines of digits below and to the right.
    fn with(&self, n: [i32; 2], d: &Digits, k: f32) -> Art {
        let text = n.map(|n| n.max(0).to_string().into_bytes());
        // Whole pixels keep the digits sharp.
        let left = |i: usize| self.hot + (8.0 * k + i as f32 * d.step).round() as i32 - d.pad;
        let top = |row: usize| self.hot + (7.0 * k + row as f32 * d.line).round() as i32 - d.pad;
        let most = text[0].len().max(text[1].len());
        let (w, h) = (self.w.max(left(most - 1) + d.w), self.h.max(top(1) + d.h));
        let mut px = vec![0; (w * h * 4) as usize];
        for y in 0..self.h {
            let (from, to) = ((y * self.w * 4) as usize, (y * w * 4) as usize);
            let n = (self.w * 4) as usize;
            px[to..to + n].copy_from_slice(&self.px[from..from + n]);
        }
        // The white edge of a digit must not cover the digit beside it.
        for (tiles, white) in [(&d.edge, true), (&d.ink, false)] {
            for (row, digits) in text.iter().enumerate() {
                for (i, c) in digits.iter().enumerate() {
                    let tile = &tiles[(c - b'0') as usize];
                    for (p, a) in tile.iter().enumerate().filter(|t| *t.1 > 0) {
                        let (x, y) = (left(i) + p as i32 % d.w, top(row) + p as i32 / d.w);
                        let o = ((y * w + x) * 4) as usize;
                        over(&mut px[o..o + 4], *a, white);
                    }
                }
            }
        }
        Art {
            w,
            h,
            hot: self.hot,
            px,
        }
    }

    fn cursor(&self) -> HCURSOR {
        make_icon(self.w, self.h, self.hot, &self.px, false)
            .map(|i| HCURSOR(i.0))
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Arrow,
    Cross,
    Camera,
    /// Over an edge, a corner or the middle of the adjustable area.
    Grip(Grip),
}

impl Look {
    fn shape(self) -> Option<Shape> {
        Some(match self {
            Look::Arrow | Look::Cross => return None,
            Look::Camera => camera,
            Look::Grip(Grip::MOVE) => size_all,
            Look::Grip(g) => match (g.l || g.r, g.t || g.b) {
                (true, true) if g.l == g.t => size_down,
                (true, true) => size_up,
                (true, false) => size_h,
                _ => size_v,
            },
        })
    }
}

/// What the pointer shows: a shape, and two numbers beside it.
pub type Shown = (Look, Option<[i32; 2]>);

pub struct Cursors {
    pub scale: f32,
    digits: Option<Digits>,
    /// The shape of the last pointer, so that new numbers do not draw it again.
    art: RefCell<Option<(Look, Art)>>,
    /// The newest pointer, and the one before it, which Windows can still show.
    made: RefCell<Vec<(Shown, HCURSOR)>>,
}

impl Cursors {
    pub fn new(g: &Gfx, scale: f32) -> Cursors {
        let digits = Digits::new(g, scale)
            .inspect_err(|e| crate::log(&format!("digits: {e}")))
            .ok();
        Cursors {
            scale,
            digits,
            art: RefCell::default(),
            made: RefCell::default(),
        }
    }

    pub fn get(&self, want: Shown) -> HCURSOR {
        let mut made = self.made.borrow_mut();
        if let Some((_, c)) = made.last().filter(|m| m.0 == want) {
            return *c;
        }
        let (look, numbers) = want;
        if look == Look::Arrow {
            return system(IDC_ARROW);
        }
        let mut art = self.art.borrow_mut();
        if art.as_ref().is_none_or(|a| a.0 != look) {
            let k = self.scale;
            let new = look
                .shape()
                .map_or_else(|| Art::cross(k), |s| Art::new(s, k));
            *art = Some((look, new));
        }
        let Some((_, art)) = &*art else {
            return system(IDC_ARROW);
        };
        let c = match (numbers, &self.digits) {
            (Some(n), Some(d)) => art.with(n, d, self.scale).cursor(),
            _ => art.cursor(),
        };
        if made.len() > 1 {
            free(made.remove(0).1);
        }
        made.push((want, c));
        c
    }
}

/// A square pointer picture whose active point is its middle. `px` is premultiplied BGRA.
pub fn picture(side: i32, px: &[u8]) -> HCURSOR {
    make_icon(side, side, side / 2, px, false)
        .map(|i| HCURSOR(i.0))
        .unwrap_or_default()
}

pub fn free(c: HCURSOR) {
    let _ = unsafe { DestroyIcon(c.into()) };
}

impl Drop for Cursors {
    fn drop(&mut self) {
        self.made.borrow_mut().drain(..).for_each(|m| free(m.1));
    }
}

/// The icon for the taskbar: white on a dark one, black on a light one, like the
/// icons of Windows beside it.
pub fn tray_icon(size: i32, dark: bool, film: bool) -> HICON {
    let shape = if film { stop_sign } else { finder };
    let px = pixels(shape, size, 0.0, if dark { 1.0 } else { 0.0 });
    make_icon(size, size, size / 2, &px, true).unwrap_or_default()
}

pub fn system(id: windows::core::PCWSTR) -> HCURSOR {
    unsafe { LoadCursorW(None, id) }.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_has_one_color_without_a_halo() {
        for size in [16, 20, 24, 28, 32, 40, 48, 56] {
            for (light, name) in [(1.0, "white"), (0.0, "black")] {
                let px = [finder, stop_sign]
                    .map(|s| pixels(s, size, 0.0, light))
                    .concat();
                let ok = px.as_chunks::<4>().0.iter().all(|p| {
                    let want = (p[3] as f32 * light) as i32;
                    (p[0] as i32 - want).abs() <= 1
                });
                assert!(ok, "{name} at {size}");
                assert!(
                    px.as_chunks::<4>().0.iter().any(|p| p[3] > 200),
                    "too thin at {size}"
                );
            }
        }
    }

    #[test]
    fn soft_white_stays_white_for_windows() {
        let px = straight(&[
            128, 128, 128, 128, 0, 0, 0, 128, 0, 0, 0, 0, 64, 64, 64, 128,
        ]);
        assert_eq!(px[..12], [255, 255, 255, 128, 0, 0, 0, 128, 0, 0, 0, 0]);
        assert_eq!(px[12..], [128, 128, 128, 128]);
    }

    #[test]
    fn numbers_keep_the_crosshair_and_its_active_point() {
        // Every digit is a full block of ink with an edge of one pixel.
        let (w, h) = (8, 12);
        let block = |m: i32| -> Vec<u8> {
            let inside = |i: i32| {
                let (x, y) = (i % w, i / w);
                x >= m && x < w - m && y >= m && y < h - m
            };
            (0..w * h)
                .map(|i| if inside(i) { 255 } else { 0 })
                .collect()
        };
        let d = Digits {
            w,
            h,
            pad: 2,
            step: 6.0,
            line: 14.0,
            ink: vec![block(2); 10],
            edge: vec![block(1); 10],
        };
        for k in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let art = Art::cross(k);
            // A line across the left arm has no gray: each pixel is ink or only white edge.
            for y in 0..art.h {
                let o = ((y * art.w + art.hot / 3) * 4) as usize;
                let (white, a) = (art.px[o], art.px[o + 3]);
                let ink = white < 4 && a > 250;
                assert!(ink || white.abs_diff(a) < 4, "{k}: {white} {a}");
            }
            // The active point is ink, and the lines are as thick as the scale says.
            let ink = |y: i32| {
                let o = ((y * art.w + art.hot / 3) * 4) as usize;
                art.px[o] < 4 && art.px[o + 3] > 250
            };
            assert!(ink(art.hot));
            assert_eq!((0..art.h).filter(|y| ink(*y)).count(), k.round() as usize);
            let all = art.with([7, 12345], &d, k);
            assert_eq!(all.hot, art.hot);
            let at = |a: &Art, x: i32, y: i32| {
                let o = ((y * a.w + x) * 4) as usize;
                [a.px[o], a.px[o + 3]]
            };
            // The middle and the left arm are the same as without numbers.
            for x in 0..=art.hot {
                assert_eq!(at(&all, x, art.hot), at(&art, x, art.hot));
            }
            // The last digit of the longer line is complete, and black.
            let x = art.hot + (8.0 * k + 4.0 * 6.0f32).round() as i32;
            let y = art.hot + (7.0 * k + 14.0f32).round() as i32;
            assert_eq!(at(&all, x + 3, y + 7), [0, 255]);
        }
    }
}
