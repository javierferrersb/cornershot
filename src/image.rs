//! Captured pixels, the look of a window picture, and PNG output. No Windows calls.

use std::io::Write;

/// Premultiplied BGRA, 8 bits per channel, no padding between rows.
#[derive(Clone)]
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u8>,
    /// Display scale at capture (1.0 = 96 dpi).
    pub scale: f32,
    /// The same picture with its full brightness, from HDR displays.
    pub light: Vec<Light>,
}

/// Pixels of an HDR display: linear RGBA, 16-bit floats. `white` is normal white.
#[derive(Clone)]
pub struct Light {
    /// Its place in the picture.
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    px: std::sync::Arc<Vec<u16>>,
    white: f32,
}

/// Marks a pixel that was drawn over: only the normal picture has its color.
const NO_LIGHT: u16 = u16::MAX;

/// The value of a 16-bit float.
fn float(b: u16) -> f32 {
    let (e, m) = ((b >> 10 & 31) as i32, (b & 1023) as f32);
    let v = match e {
        0 => m * 2f32.powi(-24),
        31 => 0.0,
        _ => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    };
    if b >> 15 == 1 { -v } else { v }
}

/// Normal white in an HDR file (ITU-R BT.2408), so it looks like the white of other apps.
const FILE_WHITE: f32 = 203.0;

/// Light to the 16-bit PQ code of HDR files. 1.0 is normal white.
fn pq(v: f32) -> u16 {
    let y = (v * FILE_WHITE / 10_000.0)
        .clamp(0.0, 1.0)
        .powf(0.159_301_76);
    let e = ((0.835_937_5 + 18.851_563 * y) / (1.0 + 18.6875 * y)).powf(78.84375);
    (e * 65535.0 + 0.5) as u16
}

/// Light to a normal color of 0 to 255. 1.0 is normal white.
fn normal(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u8
}

/// A color brighter than normal white, as the darker one that looks most like it. Red, green and
/// blue become smaller together, so orange does not turn yellow, and a little white shows the
/// brightness. The recorder does the same in `record/gpu.rs`.
fn dimmed(c: [f32; 3]) -> [f32; 3] {
    let most = c[0].max(c[1]).max(c[2]);
    let pale = 1.0 - 1.0 / (0.05 * (most - 1.0) + 1.0);
    c.map(|v| {
        let v = v.max(0.0) / most;
        v + (1.0 - v) * pale
    })
}

impl Light {
    pub fn new(w: i32, h: i32, px: Vec<u16>, white: f32) -> Light {
        Light {
            x: 0,
            y: 0,
            w,
            h,
            px: std::sync::Arc::new(px),
            white,
        }
    }
    fn at(&self, x: i32, y: i32) -> Option<[f32; 3]> {
        let (x, y) = (x - self.x, y - self.y);
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        let o = ((y * self.w + x) * 4) as usize;
        if self.px[o] == NO_LIGHT {
            return None;
        }
        Some([0, 1, 2].map(|c| float(self.px[o + c]) / self.white))
    }
}

// The look of a window picture, in points.
const MARGIN_X: f32 = 56.0;
const MARGIN_TOP: f32 = 38.0;
const MARGIN_BOTTOM: f32 = 74.0;
const SHADOW_DROP: f32 = 18.0;
const SHADOW_SIGMA: f32 = 20.0;
const SHADOW_ALPHA: f32 = 0.52;
const LINE_ALPHA: f32 = 0.24;
pub const ROUND: f32 = 10.0;

impl Image {
    pub fn black(w: i32, h: i32, scale: f32) -> Image {
        let px = [0, 0, 0, 255].repeat((w * h) as usize);
        Image {
            w,
            h,
            px,
            scale,
            light: Vec::new(),
        }
    }

    /// The normal picture of an HDR one. All colors up to normal white stay exact.
    pub fn from_light(l: Light, scale: f32) -> Image {
        let code: Vec<u8> = (0..=u16::MAX).map(|b| normal(float(b) / l.white)).collect();
        let over: Vec<bool> = (0..=u16::MAX).map(|b| float(b) > l.white).collect();
        // A table, because the exact way is slow for a large bright picture.
        const STEPS: f32 = 16384.0;
        let steps: Vec<u8> = (0..=STEPS as u32)
            .map(|i| normal(i as f32 / STEPS))
            .collect();
        // The same color often comes many times in a row.
        let mut last = ([0u16; 3], [0u8; 3]);
        let mut px = Vec::with_capacity(l.px.len());
        for p in l.px.as_chunks::<4>().0 {
            let p = [p[0], p[1], p[2]];
            let [r, g, b] = if !p.iter().any(|b| over[*b as usize]) {
                p.map(|b| code[b as usize])
            } else {
                if last.0 != p {
                    last = (
                        p,
                        dimmed(p.map(|b| float(b) / l.white))
                            .map(|v| steps[(v * STEPS + 0.5) as usize]),
                    );
                }
                last.1
            };
            px.extend_from_slice(&[b, g, r, 255]);
        }
        // A picture without bright parts needs no HDR.
        let limit = l.white * 1.02;
        let bright: Vec<bool> = (0..=u16::MAX).map(|b| float(b) > limit).collect();
        let hdr =
            l.px.as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[..3].iter().any(|b| bright[*b as usize]));
        Image {
            w: l.w,
            h: l.h,
            px,
            scale,
            light: if hdr { vec![l] } else { Vec::new() },
        }
    }

    /// Copies `i` into this picture, with its corner at (x, y).
    pub fn put(&mut self, i: &Image, x: i32, y: i32) {
        for row in 0..i.h {
            let from = (row * i.w * 4) as usize;
            let to = (((y + row) * self.w + x) * 4) as usize;
            let n = (i.w * 4) as usize;
            self.px[to..to + n].copy_from_slice(&i.px[from..from + n]);
        }
        self.light.extend(i.moved_light(x, y));
    }

    fn moved_light(&self, x: i32, y: i32) -> Vec<Light> {
        let mut l = self.light.clone();
        for l in &mut l {
            (l.x, l.y) = (l.x + x, l.y + y);
        }
        l
    }

    pub fn opaque(&self) -> bool {
        self.px.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
    }

    pub fn crop(&self, l: i32, t: i32, w: i32, h: i32) -> Image {
        let (l, t) = (l.max(0), t.max(0));
        let w = w.min(self.w - l).max(0);
        let h = h.min(self.h - t).max(0);
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in t..t + h {
            let o = ((y * self.w + l) * 4) as usize;
            px.extend_from_slice(&self.px[o..o + (w * 4) as usize]);
        }
        Image {
            w,
            h,
            px,
            scale: self.scale,
            light: self.moved_light(-l, -t),
        }
    }

    /// The picture after a quarter turn to the left.
    pub fn turned_left(&self) -> Image {
        fn turn<T: Copy>(px: &[T], w: usize, h: usize) -> Vec<T> {
            let mut out = Vec::with_capacity(px.len());
            for x in (0..w).rev() {
                for y in 0..h {
                    let o = (y * w + x) * 4;
                    out.extend_from_slice(&px[o..o + 4]);
                }
            }
            out
        }
        let light = self.light.iter().map(|l| Light {
            x: l.y,
            y: self.w - l.x - l.w,
            w: l.h,
            h: l.w,
            px: std::sync::Arc::new(turn(&l.px, l.w as usize, l.h as usize)),
            white: l.white,
        });
        Image {
            w: self.h,
            h: self.w,
            px: turn(&self.px, self.w as usize, self.h as usize),
            scale: self.scale,
            light: light.collect(),
        }
    }

    /// This picture with new pixels. The parts that did not change keep their HDR light.
    pub fn drawn_over(&self, px: Vec<u8>) -> Image {
        let mut light = self.light.clone();
        for l in &mut light {
            let to = std::sync::Arc::make_mut(&mut l.px);
            for y in l.y.max(0)..(l.y + l.h).min(self.h) {
                for x in l.x.max(0)..(l.x + l.w).min(self.w) {
                    let o = ((y * self.w + x) * 4) as usize;
                    if px[o..o + 4] != self.px[o..o + 4] {
                        to[(((y - l.y) * l.w + x - l.x) * 4) as usize] = NO_LIGHT;
                    }
                }
            }
        }
        Image { px, light, ..*self }
    }

    /// Gives the window rounded corners, the thin outline and, if asked, the soft shadow.
    pub fn as_window(&self, radius: f32, shadow: bool) -> Image {
        let s = self.scale;
        let line = s.round().max(1.0);
        let (ml, mt, mb) = if shadow {
            (
                (MARGIN_X * s) as i32,
                (MARGIN_TOP * s) as i32,
                (MARGIN_BOTTOM * s) as i32,
            )
        } else {
            (line as i32, line as i32, line as i32)
        };
        let (w, h) = (self.w + 2 * ml, self.h + mt + mb);
        let (fw, fh) = (self.w as f32, self.h as f32);
        // The blur of a rectangle is the product of one curve per axis, so the shadow
        // costs one multiplication per pixel instead of a real blur.
        let curve = |n: i32, start: f32, len: f32| -> Vec<f32> {
            (0..n)
                .map(|i| {
                    let p = i as f32 + 0.5 - start;
                    let k = SHADOW_SIGMA * s * std::f32::consts::SQRT_2;
                    0.5 * (erf(p / k) - erf((p - len) / k))
                })
                .collect()
        };
        let sx = curve(w, ml as f32, fw);
        let sy = curve(h, mt as f32 + SHADOW_DROP * s, fh);
        let mut px = vec![0u8; (w * h * 4) as usize];
        let reach = radius.ceil() as i32 + line as i32 + 1;
        for y in 0..h {
            let iy = y - mt;
            let row = &mut px[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
            let edge_row = iy < reach || iy >= self.h - reach;
            for x in 0..w {
                let ix = x - ml;
                let o = (x * 4) as usize;
                let inside = ix >= 0 && iy >= 0 && ix < self.w && iy < self.h;
                let near = edge_row || ix < reach || ix >= self.w - reach;
                if inside && !near {
                    let i = ((iy * self.w + ix) * 4) as usize;
                    row[o..o + 4].copy_from_slice(&self.px[i..i + 4]);
                    row[o + 3] = 255;
                    continue;
                }
                let mut under = if shadow {
                    SHADOW_ALPHA * sx[x as usize] * sy[y as usize]
                } else {
                    0.0
                };
                let d = rounded_distance(ix as f32 + 0.5, iy as f32 + 0.5, fw, fh, radius);
                let ring = (0.5 - (d - line)).clamp(0.0, 1.0) * LINE_ALPHA;
                under = ring + under * (1.0 - ring);
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if inside && cover > 0.0 {
                    let i = ((iy * self.w + ix) * 4) as usize;
                    for c in 0..3 {
                        row[o + c] = (self.px[i + c] as f32 * cover + 0.5) as u8;
                    }
                    row[o + 3] = ((cover + under * (1.0 - cover)) * 255.0 + 0.5) as u8;
                } else {
                    row[o + 3] = (under * 255.0 + 0.5) as u8;
                }
            }
        }
        Image {
            w,
            h,
            px,
            scale: s,
            light: self.moved_light(ml, mt),
        }
    }

    pub fn write_png(&self, out: impl Write) -> Result<(), png::EncodingError> {
        let opaque = self.opaque();
        let mut enc = png::Encoder::new(out, self.w as u32, self.h as u32);
        enc.set_color(if opaque {
            png::ColorType::Rgb
        } else {
            png::ColorType::Rgba
        });
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let ppm = (self.scale * 96.0 / 0.0254).round() as u32;
        enc.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
        let mut data = Vec::with_capacity(self.px.len());
        for p in self.px.as_chunks::<4>().0 {
            let a = p[3] as u32;
            if opaque {
                data.extend_from_slice(&[p[2], p[1], p[0]]);
            } else if a == 0 {
                data.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let un = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
                data.extend_from_slice(&[un(p[2]), un(p[1]), un(p[0]), p[3]]);
            }
        }
        let mut w = enc.write_header()?;
        w.write_image_data(&data)?;
        w.finish()
    }

    /// The picture with its full brightness: 16-bit PNG, BT.2020 colors, PQ curve.
    pub fn write_hdr_png(&self, out: impl Write) -> Result<(), png::EncodingError> {
        let mut enc = png::Encoder::new(out, self.w as u32, self.h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Sixteen);
        enc.set_compression(png::Compression::Fast);
        // One entry for each step of a float with 10 bits after the point.
        let step = |v: f32| (v.max(0.0).to_bits() >> 13) as usize;
        let codes: Vec<u16> = (0..=step(64.0))
            .map(|i| pq(f32::from_bits((i as u32) << 13 | 1 << 12)))
            .collect();
        let linear: Vec<f32> = (0..256)
            .map(|i| {
                let s = i as f32 / 255.0;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            })
            .collect();
        let mut data = Vec::with_capacity(self.px.len() * 2);
        for (i, p) in self.px.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i as i32 % self.w, i as i32 / self.w);
            let a = p[3] as u32;
            let un = |c: u8| ((c as u32 * 255 + a / 2) / a.max(1)).min(255) as usize;
            let mut c = [linear[un(p[2])], linear[un(p[1])], linear[un(p[0])]];
            // The normal picture has the exact value, except above its white.
            if p[0].max(p[1]).max(p[2]) == 255
                && let Some(l) = self.light.iter().find_map(|l| l.at(x, y))
            {
                c = l;
            }
            let [r, g, b] = c;
            for v in [
                0.627_403_9 * r + 0.329_283 * g + 0.043_313_1 * b,
                0.069_097_3 * r + 0.919_540_4 * g + 0.011_362_3 * b,
                0.016_391_4 * r + 0.088_013_3 * g + 0.895_595_3 * b,
            ] {
                let code = codes[step(v).min(codes.len() - 1)];
                data.extend_from_slice(&code.to_be_bytes());
            }
            data.extend_from_slice(&(p[3] as u16 * 257).to_be_bytes());
        }
        let mut w = enc.write_header()?;
        // Says how to read the colors: BT.2020, PQ, RGB, full range.
        w.write_chunk(png::chunk::ChunkType(*b"cICP"), &[9, 16, 0, 1])?;
        w.write_image_data(&data)?;
        w.finish()
    }

    /// Bottom-up BGRA rows on white, for apps that read only plain bitmaps.
    pub fn on_white_bottom_up(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len());
        for y in (0..self.h).rev() {
            let o = (y * self.w * 4) as usize;
            for p in self.px[o..o + (self.w * 4) as usize].as_chunks::<4>().0 {
                let k = 255 - p[3];
                out.extend_from_slice(&[
                    p[0].saturating_add(k),
                    p[1].saturating_add(k),
                    p[2].saturating_add(k),
                    255,
                ]);
            }
        }
        out
    }
}

/// Signed distance to the edge of a rounded rectangle at (0,0); negative is inside.
fn rounded_distance(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let qx = (x - w / 2.0).abs() - (w / 2.0 - r);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - r);
    let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    out + qx.max(qy).min(0.0) - r
}

fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152) * t) + 1.421_413_7) * t - 0.284_496_7) * t
            + 0.254_829_6)
            * t
            * (-x * x).exp();
    if x < 0.0 { -y } else { y }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(w: i32, h: i32) -> Image {
        Image {
            w,
            h,
            px: vec![255; (w * h * 4) as usize],
            scale: 1.0,
            light: Vec::new(),
        }
    }
    fn at(i: &Image, x: i32, y: i32) -> [u8; 4] {
        let o = ((y * i.w + x) * 4) as usize;
        i.px[o..o + 4].try_into().unwrap()
    }

    #[test]
    fn window_gets_margins_and_shadow() {
        let m = white(400, 300).as_window(10.0, true);
        assert_eq!((m.w, m.h), (512, 412));
        assert_eq!(at(&m, 256, 180), [255; 4]);
        assert!(
            at(&m, 0, 0)[3] < 4,
            "the shadow must fade out before the corner"
        );
        let below = at(&m, 256, 38 + 300 + 8)[3];
        let above = at(&m, 256, 38 - 8)[3];
        assert!(below > above + 30, "the shadow falls down: {below} {above}");
        let corner = at(&m, 56, 38);
        assert_eq!(corner[0], 0, "no window pixels outside the round corner");
        assert!(corner[3] < 120);
    }

    #[test]
    fn without_shadow_only_the_line_is_added() {
        let m = white(100, 80).as_window(10.0, false);
        assert_eq!((m.w, m.h), (102, 82));
        assert_eq!(at(&m, 0, 0)[3], 0);
        assert_eq!(at(&m, 50, 0), [0, 0, 0, 61]);
        assert_eq!(at(&m, 50, 40), [255; 4]);
    }

    #[test]
    fn png_round_trip() {
        let mut i = white(3, 2);
        i.px[0..4].copy_from_slice(&[0, 64, 128, 128]);
        let mut buf = Vec::new();
        i.write_png(&mut buf).unwrap();
        let mut r = png::Decoder::new(std::io::Cursor::new(buf))
            .read_info()
            .unwrap();
        let mut out = vec![0; r.output_buffer_size().unwrap()];
        r.next_frame(&mut out).unwrap();
        assert_eq!(&out[..8], &[255, 128, 0, 128, 255, 255, 255, 255]);
    }

    #[test]
    fn crop_takes_the_right_pixels() {
        let mut i = white(4, 4);
        i.px[(4 + 2) * 4] = 7;
        let c = i.crop(2, 1, 9, 2);
        assert_eq!((c.w, c.h, c.px[0]), (2, 2, 7));
    }

    /// 0.5, 1.0, 2.0 and 8.0 as 16-bit floats.
    const F: [u16; 4] = [0x3800, 0x3C00, 0x4000, 0x4800];

    #[test]
    fn hdr_white_is_normal_white() {
        // On this display normal white is 2.0.
        let px = F.iter().flat_map(|v| [*v, *v, *v, 0x3C00]).collect();
        let i = Image::from_light(Light::new(4, 1, px, 2.0), 1.0);
        let row: Vec<u8> = (0..4).map(|x| at(&i, x, 0)[1]).collect();
        assert_eq!(row, [137, 188, 255, 255]);
        assert_eq!(i.light.len(), 1, "8.0 is brighter than white");
        let dim = Image::from_light(Light::new(1, 1, vec![0x4000; 4], 2.0), 1.0);
        assert!(dim.light.is_empty());
    }

    #[test]
    fn bright_colors_keep_their_kind() {
        // Normal white is 1.0. Orange with 4.0, 1.0 and 0.25; red with 1.0; green outside sRGB.
        let px = vec![
            0x4400, 0x3C00, 0x3400, 0, 0x3C00, 0, 0, 0, 0xB400, 0x3C00, 0xAC00, 0,
        ];
        let i = Image::from_light(Light::new(3, 1, px, 1.0), 1.0);
        assert_eq!(i.px[..4], [119, 159, 255, 255]);
        assert_eq!(i.px[4..8], [0, 0, 255, 255]);
        assert_eq!(i.px[8..12], [0, 255, 0, 255]);
    }

    #[test]
    #[ignore = "measures the time"]
    fn time_of_a_bright_picture() {
        let (w, h) = (2560, 1440);
        let px: Vec<u16> = (0..w * h * 4).map(|i| 0x3C00 + (i % 2039) as u16).collect();
        let t = std::time::Instant::now();
        let i = Image::from_light(Light::new(w, h, px, 1.0), 1.0);
        println!("bright picture {} ms {}", t.elapsed().as_millis(), i.px[9]);
    }

    #[test]
    fn four_turns_give_the_same_and_drawn_pixels_lose_their_light() {
        let mut px = vec![0u16; 3 * 2 * 4];
        px.iter_mut().enumerate().for_each(|(i, v)| *v = i as u16);
        let mut img = Image::black(3, 2, 1.0);
        img.px
            .iter_mut()
            .enumerate()
            .for_each(|(i, v)| *v = i as u8);
        img.light = vec![Light::new(3, 2, px, 1.0)];
        let one = img.turned_left();
        assert_eq!((one.w, one.h, one.light[0].w), (2, 3, 2));
        // The right top corner goes to the left top corner.
        assert_eq!(one.px[..4], img.px[8..12]);
        let back = one.turned_left().turned_left().turned_left();
        assert_eq!(back.px, img.px);
        assert_eq!(back.light[0].px, img.light[0].px);

        let mut new = img.px.clone();
        new[4] = 200;
        let drawn = img.drawn_over(new);
        assert!(drawn.light[0].at(1, 0).is_none());
        assert!(drawn.light[0].at(0, 0).is_some());
    }

    #[test]
    fn hdr_file_keeps_the_bright_parts() {
        let px = F.iter().flat_map(|v| [*v, *v, *v, 0x3C00]).collect();
        let i = Image::from_light(Light::new(4, 1, px, 2.0), 1.0);
        // The bright part must stay on its pixel after a cut and a frame.
        let m = i.crop(1, 0, 3, 1).as_window(0.0, false);
        let mut buf = Vec::new();
        m.write_hdr_png(&mut buf).unwrap();
        assert!(
            buf.windows(8)
                .any(|w| w == [b'c', b'I', b'C', b'P', 9, 16, 0, 1])
        );
        let mut r = png::Decoder::new(std::io::Cursor::new(buf))
            .read_info()
            .unwrap();
        let mut out = vec![0; r.output_buffer_size().unwrap()];
        r.next_frame(&mut out).unwrap();
        let green = |x: usize| {
            let o = (m.w as usize + x) * 8 + 2;
            u16::from_be_bytes([out[o], out[o + 1]]) as i32
        };
        // PQ: 203 nits is 58.1%, 812 nits is 72.8%.
        assert!((green(2) - 38055).abs() < 60, "white {}", green(2));
        assert!((green(3) - 47700).abs() < 120, "bright {}", green(3));
    }
}
