//! Finds the subject of a picture: the person, animal or object that it shows. A small model
//! (U-2-Net, see `assets/`) runs in the machine learning part of Windows. Nothing leaves the
//! computer.

use super::mark::{P, p};
use crate::image::Image;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use windows::AI::MachineLearning::*;
use windows::Storage::Streams::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::*;

const MODEL: &[u8] = include_bytes!("../../assets/u2netp.onnx");
/// The model sees each picture in this size.
const SIDE: usize = 320;
/// The longest side of the map that brings the mask back to the edges of the picture.
const FINE: usize = 1024;

/// How much each point of a picture belongs to the subject.
pub struct Subject {
    w: usize,
    h: usize,
    /// 0 to 255, one for each pixel of the picture.
    cover: Vec<u8>,
    /// The lines around it, in pixels of the picture. Each one is closed.
    pub edge: Vec<Vec<P>>,
}

/// Numbers in rows.
#[derive(Clone)]
struct Map {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

impl Map {
    fn new(w: usize, h: usize, f: impl FnMut(usize) -> f32) -> Map {
        let v = (0..w * h).map(f).collect();
        Map { w, h, v }
    }
    fn with(&self, o: &Map, f: impl Fn(f32, f32) -> f32) -> Map {
        Map::new(self.w, self.h, |i| f(self.v[i], o.v[i]))
    }
    /// The middle value of the square around each point.
    fn soft(&self, r: usize) -> Map {
        fn row(from: &[f32], r: usize, mut to: impl FnMut(usize, f32)) {
            let n = from.len();
            let mut sum: f32 = from[..r.min(n)].iter().sum();
            for i in 0..n {
                if i + r < n {
                    sum += from[i + r];
                }
                if i > r {
                    sum -= from[i - r - 1];
                }
                let many = (i + r + 1).min(n) - i.saturating_sub(r);
                to(i, sum / many as f32);
            }
        }
        // Rows two times, with the picture turned between them, are rows and columns.
        let turn = |m: &Map| {
            let mut v = vec![0.0; m.v.len()];
            for y in 0..m.h {
                let from = &m.v[y * m.w..(y + 1) * m.w];
                row(from, r, |x, s| v[x * m.h + y] = s);
            }
            Map { w: m.h, h: m.w, v }
        };
        turn(&turn(self))
    }
    /// One row of this map in another size.
    fn row(&self, y: usize, w: usize, h: usize, out: &mut Vec<f32>) {
        let place = |i: usize, n: usize, own: usize| {
            let at = ((i as f32 + 0.5) * own as f32 / n as f32 - 0.5).clamp(0.0, own as f32 - 1.0);
            (at as usize, (at as usize + 1).min(own - 1), at.fract())
        };
        let (t, b, fy) = place(y, h, self.h);
        out.clear();
        out.extend((0..w).map(|x| {
            let (l, r, fx) = place(x, w, self.w);
            let mix = |y: usize| {
                let (a, b) = (self.v[y * self.w + l], self.v[y * self.w + r]);
                a + (b - a) * fx
            };
            let (a, b) = (mix(t), mix(b));
            a + (b - a) * fy
        }));
    }
    fn sized(&self, w: usize, h: usize) -> Map {
        let (mut v, mut one) = (Vec::with_capacity(w * h), Vec::new());
        for y in 0..h {
            self.row(y, w, h, &mut one);
            v.extend_from_slice(&one);
        }
        Map { w, h, v }
    }
}

/// The colors of the picture in a smaller size: blue, green and red, 0 to 1.
fn shrink(img: &Image, w: usize, h: usize) -> [Map; 3] {
    let (iw, ih) = (img.w as usize, img.h as usize);
    let part = |i: usize, n: usize, all: usize| {
        let a = i * all / n;
        a..((i + 1) * all / n).max(a + 1)
    };
    let mut out = [0; 3].map(|_| Map::new(w, h, |_| 0.0));
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut n) = ([0u32; 3], 0);
            for y in part(y, h, ih) {
                for x in part(x, w, iw) {
                    let o = (y * iw + x) * 4;
                    (0..3).for_each(|c| sum[c] += img.px[o + c] as u32);
                    n += 1;
                }
            }
            for c in 0..3 {
                out[c].v[y * w + x] = sum[c] as f32 / (n * 255) as f32;
            }
        }
    }
    out
}

/// Asks the model. The answer says for each point how sure it is, 0 to 1.
fn ask(img: &Image) -> Result<Map> {
    let small = shrink(img, SIDE, SIDE);
    let top = small
        .iter()
        .flat_map(|m| &m.v)
        .fold(1e-3f32, |a, b| a.max(*b));
    // The model learned with these numbers: red, green, blue.
    let mut data = Vec::with_capacity(3 * SIDE * SIDE);
    for (c, mean, wide) in [(2, 0.485, 0.229), (1, 0.456, 0.224), (0, 0.406, 0.225)] {
        data.extend(small[c].v.iter().map(|v| (v / top - mean) / wide));
    }
    let file = InMemoryRandomAccessStream::new()?;
    let w = DataWriter::CreateDataWriter(&file.GetOutputStreamAt(0)?)?;
    w.WriteBytes(MODEL)?;
    w.StoreAsync()?.join()?;
    w.FlushAsync()?.join()?;
    let model =
        LearningModel::LoadFromStream(&RandomAccessStreamReference::CreateFromStream(&file)?)?;
    // The processor: the graphics card needs more time to start than it saves.
    let device = LearningModelDevice::Create(LearningModelDeviceKind::Cpu)?;
    let session = LearningModelSession::CreateFromModelOnDevice(&model, &device)?;
    let names = LearningModelBinding::CreateFromSession(&session)?;
    let side = SIDE as i64;
    let input = TensorFloat::CreateFromShapeArrayAndDataArray(&[1, 3, side, side], &data)?;
    names.Bind(&model.InputFeatures()?.GetAt(0)?.Name()?, &input)?;
    let found = session.Evaluate(&names, h!(""))?;
    let name = model.OutputFeatures()?.GetAt(0)?.Name()?;
    let out: TensorFloat = found.Outputs()?.Lookup(&name)?.cast()?;
    let mut v = vec![0f32; SIDE * SIDE];
    out.GetAsVectorView()?.GetMany(0, &mut v)?;
    Ok(Map {
        w: SIDE,
        h: SIDE,
        v,
    })
}

/// Removes small islands. False if no clear subject is left.
fn clean(m: &mut Map) -> bool {
    let mut owner = vec![0usize; m.v.len()];
    let mut size = vec![0usize];
    for i in 0..m.v.len() {
        if m.v[i] < 0.5 || owner[i] != 0 {
            continue;
        }
        let me = size.len();
        size.push(0);
        let mut todo = vec![i];
        owner[i] = me;
        while let Some(i) = todo.pop() {
            size[me] += 1;
            let (x, y) = (i % m.w, i / m.w);
            let near = [
                (x > 0).then(|| i - 1),
                (x + 1 < m.w).then(|| i + 1),
                (y > 0).then(|| i - m.w),
                (y + 1 < m.h).then(|| i + m.w),
            ];
            for n in near.into_iter().flatten() {
                if m.v[n] >= 0.5 && owner[n] == 0 {
                    owner[n] = me;
                    todo.push(n);
                }
            }
        }
    }
    let most = size.iter().max().copied().unwrap_or(0);
    let kept = |o: usize| size[o] * 12 >= most;
    let (mut n, mut sure) = (0, 0.0);
    for i in 0..m.v.len() {
        if owner[i] == 0 {
            continue;
        }
        if kept(owner[i]) {
            n += 1;
            sure += m.v[i];
        } else {
            m.v[i] = 0.0;
        }
    }
    // Faint points far away from the subject are no part of it.
    let near = Map::new(m.w, m.h, |i| (owner[i] != 0 && kept(owner[i])) as u8 as f32).soft(5);
    let mut doubt = 0;
    for i in 0..m.v.len() {
        if near.v[i] < 1e-4 {
            m.v[i] = 0.0;
        }
        doubt += (0.15..0.85).contains(&m.v[i]) as usize;
    }
    let part = n as f32 / m.v.len() as f32;
    // These limits come from photos and from pictures of app windows: a subject with much
    // doubt has bad edges.
    let clear = sure > 0.9 * n as f32 && doubt * 5 < n;
    (0.004..0.92).contains(&part) && clear
}

/// Brings the edge of the rough mask to the edges in the picture (a guided filter), in the
/// full size of the picture.
fn fit(rough: &Map, img: &Image) -> Vec<u8> {
    let (w, h) = (img.w as usize, img.h as usize);
    let k = (FINE as f32 / w.max(h) as f32).min(1.0);
    let side = |n: usize| ((n as f32 * k) as usize).max(1);
    let (sw, sh) = (side(w), side(h));
    let [b, g, r] = shrink(img, sw, sh);
    let gray = Map::new(sw, sh, |i| b.v[i] * 0.2 + g.v[i] * 0.5 + r.v[i] * 0.3);
    let mask = rough.sized(sw, sh);
    let near = (sw.max(sh) / 110).max(2);
    let (mi, mp) = (gray.soft(near), mask.soft(near));
    let ii = gray.with(&gray, |a, b| a * b).soft(near);
    let ip = gray.with(&mask, |a, b| a * b).soft(near);
    let var = ii.with(&mi, |a, m| a - m * m);
    let both = mi.with(&mp, |a, b| a * b);
    let cov = ip.with(&both, |a, b| a - b);
    let a = cov.with(&var, |c, v| c / (v + 4e-4));
    let c = mp.with(&a.with(&mi, |a, i| a * i), |p, ai| p - ai);
    let (a, c) = (a.soft(near), c.soft(near));

    let mut out = Vec::with_capacity(w * h);
    let (mut ra, mut rc, mut rp) = (Vec::new(), Vec::new(), Vec::new());
    for y in 0..h {
        a.row(y, w, h, &mut ra);
        c.row(y, w, h, &mut rc);
        rough.row(y, w, h, &mut rp);
        for x in 0..w {
            let q = &img.px[(y * w + x) * 4..][..4];
            let gray = (q[0] as f32 * 0.2 + q[1] as f32 * 0.5 + q[2] as f32 * 0.3) / 255.0;
            // Where the model is sure, colors change nothing.
            let v = match rp[x] {
                p if p > 0.97 => 1.0,
                p if p < 0.03 => 0.0,
                _ => ((ra[x] * gray + rc[x] - 0.3) / 0.4).clamp(0.0, 1.0),
            };
            out.push((v * v * (3.0 - 2.0 * v) * 255.0 + 0.5) as u8);
        }
    }
    out
}

/// The lines around all points of a grid that are in, smooth and without small ones.
fn outline(w: usize, h: usize, is_in: impl Fn(usize, usize) -> bool) -> Vec<Vec<P>> {
    let has = |x: i32, y: i32| {
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && is_in(x as usize, y as usize)
    };
    // The sides of each point that have nothing next to them, clockwise.
    let mut next: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if !has(x, y) {
                continue;
            }
            for (dx, dy, a, b) in [
                (0, -1, (x, y), (x + 1, y)),
                (1, 0, (x + 1, y), (x + 1, y + 1)),
                (0, 1, (x + 1, y + 1), (x, y + 1)),
                (-1, 0, (x, y + 1), (x, y)),
            ] {
                if !has(x + dx, y + dy) {
                    next.entry(a).or_default().push(b);
                }
            }
        }
    }
    let mut starts: Vec<_> = next.keys().copied().collect();
    starts.sort();
    let mut out = Vec::new();
    for from in starts {
        while let Some(mut at) = next.get_mut(&from).and_then(Vec::pop) {
            let mut line = vec![p(from.0 as f32, from.1 as f32)];
            while at != from {
                line.push(p(at.0 as f32, at.1 as f32));
                match next.get_mut(&at).and_then(Vec::pop) {
                    Some(b) => at = b,
                    None => break,
                }
            }
            if line.len() * 14 < w + h {
                continue;
            }
            for _ in 0..3 {
                let n = line.len();
                line = (0..n)
                    .map(|i| {
                        let all = (0..7).fold(p(0.0, 0.0), |s, j| s + line[(i + n + j - 3) % n]);
                        all * (1.0 / 7.0)
                    })
                    .collect();
            }
            out.push(line.into_iter().step_by(2).collect());
        }
    }
    out
}

impl Subject {
    fn find(img: &Image) -> Result<Option<Subject>> {
        if img.w < 32 || img.h < 32 {
            return Ok(None);
        }
        let mut rough = ask(img)?;
        Ok(clean(&mut rough).then(|| Subject::new(fit(&rough, img), img)))
    }

    fn new(cover: Vec<u8>, img: &Image) -> Subject {
        let (w, h) = (img.w as usize, img.h as usize);
        let k = (w.max(h) as f32 / 720.0).max(1.0);
        let small = |n: usize| ((n as f32 / k) as usize).max(1);
        let at = |i: usize, n: usize| (((i as f32 + 0.5) * k) as usize).min(n - 1);
        let edge = outline(small(w), small(h), |x, y| {
            cover[at(y, h) * w + at(x, w)] > 127
        });
        let edge = edge
            .into_iter()
            .map(|l| l.into_iter().map(|q| q * k).collect())
            .collect();
        Subject { w, h, cover, edge }
    }

    /// Only the subject, without the rest of the picture.
    pub fn cut(&self, img: &Image) -> Image {
        if (img.w as usize, img.h as usize) != (self.w, self.h) {
            return img.clone();
        }
        let (mut l, mut t, mut r, mut b) = (self.w, self.h, 0, 0);
        for (i, _) in self.cover.iter().enumerate().filter(|c| *c.1 > 8) {
            let (x, y) = (i % self.w, i / self.w);
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
        }
        let mut px = Vec::with_capacity(img.px.len());
        for (q, c) in img.px.as_chunks::<4>().0.iter().zip(&self.cover) {
            px.extend(q.map(|v| (v as u32 * *c as u32 / 255) as u8));
        }
        let all = Image {
            px,
            light: Vec::new(),
            ..*img
        };
        let n = |v: usize| v as i32;
        all.crop(n(l), n(t), n(r.max(l)) - n(l), n(b.max(t)) - n(t))
    }
}

/// Looks for the subject in the background, then calls `done`.
pub fn start(img: Arc<Image>, done: impl FnOnce(Option<Subject>) + Send + 'static) {
    std::thread::spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        // A person waits for the window, not for this.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        let t = Instant::now();
        let found = Subject::find(&img).unwrap_or_else(|e| {
            crate::log(&format!("subject: {e}"));
            None
        });
        let ms = t.elapsed().as_millis();
        crate::log(&format!("subject: {} after {ms} ms", found.is_some()));
        done(found);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc(w: i32, h: i32) -> Image {
        let mut img = Image::black(w, h, 1.0);
        for i in 0..w * h {
            let (x, y) = (i % w - w / 2, i / w - h / 2);
            let c = if x * x + y * y < h * h / 9 {
                [40, 60, 220]
            } else {
                [230, 235, 230]
            };
            img.px[i as usize * 4..][..3].copy_from_slice(&c);
        }
        img
    }

    #[test]
    fn the_model_finds_a_disc_and_cuts_it_out() {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let img = disc(640, 480);
        let s = Subject::find(&img).unwrap().expect("a subject");
        let cut = s.cut(&img);
        assert!(
            (cut.w - 320).abs() < 12 && (cut.h - 320).abs() < 12,
            "{} {}",
            cut.w,
            cut.h
        );
        let at = |x: i32, y: i32| &cut.px[((y * cut.w + x) * 4) as usize..][..4];
        assert_eq!(at(cut.w / 2, cut.h / 2), [40, 60, 220, 255]);
        assert_eq!(at(1, 1), [0; 4]);
        assert_eq!(s.edge.len(), 1);
        for q in &s.edge[0] {
            assert!(((*q - p(320.0, 240.0)).len() - 160.0).abs() < 7.0);
        }
    }

    #[test]
    fn a_picture_without_a_subject_has_none() {
        let mut m = Map::new(100, 100, |i| if i % 100 < 40 { 0.6 } else { 0.0 });
        assert!(!clean(&mut m), "not sure enough");
        let mut m = Map::new(100, 100, |_| 0.99);
        assert!(!clean(&mut m), "all of it");
        // A small island goes away, and the subject stays.
        let mut m = Map::new(100, 100, |i| match (i % 100, i / 100) {
            (20..60, 20..60) => 0.95,
            (90..93, 90..93) => 0.95,
            _ => 0.0,
        });
        assert!(clean(&mut m));
        assert_eq!((m.v[91 * 100 + 91], m.v[30 * 100 + 30]), (0.0, 0.95));
    }

    /// For a look at the result: SUBJECT_IN and SUBJECT_OUT are PNG files.
    #[test]
    #[ignore]
    fn cut_a_file() {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let file = std::fs::File::open(std::env::var("SUBJECT_IN").unwrap()).unwrap();
        let mut r = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut px = vec![0; r.output_buffer_size().unwrap()];
        let i = r.next_frame(&mut px).unwrap();
        let mut img = Image::black(i.width as i32, i.height as i32, 1.0);
        let n = i.color_type.samples();
        for (to, q) in img.px.chunks_mut(4).zip(px.chunks(n)) {
            to[..3].copy_from_slice(&[q[2], q[1], q[0]]);
        }
        let t = Instant::now();
        let s = Subject::find(&img).unwrap();
        println!("found {} in {} ms", s.is_some(), t.elapsed().as_millis());
        if let Some(s) = s {
            println!("{} lines", s.edge.len());
            let f = std::fs::File::create(std::env::var("SUBJECT_OUT").unwrap()).unwrap();
            s.cut(&img).write_png(f).unwrap();
        }
    }
}
