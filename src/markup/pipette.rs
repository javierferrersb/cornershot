//! Takes a color from the screen. A clear window over all displays gets the click. The lens
//! is the pointer picture itself, so the display hardware moves it without a delay.

use crate::capture;
use crate::cursor;
use crate::geom::{Pt, Rect};
use crate::gfx::Rgba;
use crate::image::Image;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// The lens shows this many pixels of the screen in each direction.
const CELLS: i32 = 11;

pub struct Pipette {
    pub hwnd: HWND,
    /// The screen at the start: a click takes what a person sees in the lens.
    shot: Image,
    corner: Pt,
    lens: Option<HCURSOR>,
}

impl Pipette {
    pub fn open(hwnd: HWND) -> Result<Pipette> {
        let all: Rect = capture::desktop_bounds();
        let shot = capture::area(None, all).ok_or_else(Error::empty)?;
        let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                all.l,
                all.t,
                all.w(),
                all.h(),
                how,
            )?
        };
        let mut p = Pipette {
            hwnd,
            shot,
            corner: Pt { x: all.l, y: all.t },
            lens: None,
        };
        let at = crate::system::mouse();
        p.point(Pt {
            x: at.x - all.l,
            y: at.y - all.t,
        });
        Ok(p)
    }
    /// The color at a point of the window.
    pub fn color(&self, at: Pt) -> Rgba {
        let [r, g, b] = pixel(&self.shot, at.x, at.y).map(|v| v as f32 / 255.0);
        [r, g, b, 1.0]
    }
    /// The pointer is at this point of the window.
    pub fn point(&mut self, at: Pt) {
        let k = capture::screen_at(Pt {
            x: at.x + self.corner.x,
            y: at.y + self.corner.y,
        })
        .scale;
        let (side, px) = lens(&self.shot, at, k);
        let new = cursor::picture(side, &px);
        unsafe { SetCursor(Some(new)) };
        if let Some(old) = self.lens.replace(new) {
            cursor::free(old);
        }
    }
    pub fn show(&self) {
        unsafe { SetCursor(self.lens) };
    }
}

impl Drop for Pipette {
    fn drop(&mut self) {
        unsafe {
            SetCursor(Some(cursor::system(IDC_ARROW)));
            let _ = DestroyWindow(self.hwnd);
        }
        if let Some(c) = self.lens.take() {
            cursor::free(c);
        }
    }
}

/// Red, green and blue. Outside of the picture there is black.
fn pixel(img: &Image, x: i32, y: i32) -> [u8; 3] {
    if x < 0 || y < 0 || x >= img.w || y >= img.h {
        return [0; 3];
    }
    let i = ((y * img.w + x) * 4) as usize;
    [img.px[i + 2], img.px[i + 1], img.px[i]]
}

/// A round picture with large pixels, and a frame around the one in the middle.
/// Gives its side, and premultiplied BGRA.
fn lens(img: &Image, at: Pt, k: f32) -> (i32, Vec<u8>) {
    // Windows moves larger pointers in software, which is late. An odd size has a middle.
    let cell = ((9.0 * k).round() as i32).clamp(9, 21) | 1;
    let (side, r) = (cell * CELLS, (cell * CELLS) as f32 / 2.0);
    let mut px = vec![0u8; (side * side * 4) as usize];
    let ring = (2.5 * k).max(2.0);
    for y in 0..side {
        for x in 0..side {
            let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt();
            let a = (r - d).clamp(0.0, 1.0);
            if a == 0.0 {
                continue;
            }
            let (cx, cy) = (x / cell - CELLS / 2, y / cell - CELLS / 2);
            let (ix, iy) = (x % cell, y % cell);
            let edge = ix.min(iy).min(cell - 1 - ix).min(cell - 1 - iy);
            let c = if d > r - 1.0 {
                [110; 3]
            } else if d > r - 1.0 - ring {
                [255; 3]
            } else if (cx, cy) == (0, 0) && edge < 2 {
                [if edge == 0 { 0 } else { 255 }; 3]
            } else {
                let c = pixel(img, at.x + cx, at.y + cy);
                let grid = ix == 0 || iy == 0;
                c.map(|v| if grid { (v as u32 * 88 / 100) as u8 } else { v })
            };
            let o = ((y * side + x) * 4) as usize;
            for (i, v) in [c[2], c[1], c[0], 255].into_iter().enumerate() {
                px[o + i] = (v as f32 * a) as u8;
            }
        }
    }
    (side, px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_of_the_lens_is_the_color_of_the_point() {
        let mut img = Image {
            w: 4,
            h: 3,
            px: vec![255; 48],
            scale: 1.0,
            light: Vec::new(),
        };
        let i = ((2 * 4 + 1) * 4) as usize;
        img.px[i..i + 4].copy_from_slice(&[30, 20, 10, 255]);
        for k in [1.0, 1.5, 2.0, 3.0] {
            let (side, px) = lens(&img, Pt { x: 1, y: 2 }, k);
            assert!(side % 2 == 1 && side <= 256);
            let o = ((side / 2 * side + side / 2) * 4) as usize;
            assert_eq!(px[o..o + 4], [30, 20, 10, 255]);
            assert_eq!(px[..4], [0; 4]);
        }
    }
}
