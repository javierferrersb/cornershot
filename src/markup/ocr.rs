//! Finds the text in a picture with the text recognition of Windows. Nothing leaves the
//! computer.

use super::mark::{Bx, P, p};
use crate::image::Image;
use std::sync::Arc;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub bx: Bx,
    pub text: String,
    pub line: usize,
}

/// Small letters are easier to read in a larger picture.
fn larger(img: &Image) -> Vec<u8> {
    let row = (img.w * 4) as usize;
    let mut out = Vec::with_capacity(img.px.len() * 4);
    for y in 0..img.h as usize {
        let from = &img.px[y * row..(y + 1) * row];
        let start = out.len();
        for q in from.as_chunks::<4>().0 {
            out.extend_from_slice(q);
            out.extend_from_slice(q);
        }
        out.extend_from_within(start..);
    }
    out
}

fn read(img: &Image) -> Result<Vec<Word>> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let most = OcrEngine::MaxImageDimension()? as i32;
    let side = img.w.max(img.h);
    if side > most {
        return Ok(Vec::new());
    }
    let k = if img.scale < 2.0 && side * 2 <= most.min(8000) {
        2
    } else {
        1
    };
    let bigger;
    let px: &[u8] = if k == 2 {
        bigger = larger(img);
        &bigger
    } else {
        &img.px
    };
    let w = windows::Storage::Streams::DataWriter::new()?;
    w.WriteBytes(px)?;
    let map = SoftwareBitmap::CreateCopyFromBuffer(
        &w.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        img.w * k,
        img.h * k,
    )?;
    let found = engine.RecognizeAsync(&map)?.join()?;
    // Windows turns the picture until the text is level, and the boxes are for that picture.
    // This angle brings them back.
    let angle = found.TextAngle().and_then(|a| a.Value()).unwrap_or(0.0) as f32;
    let (sin, cos) = angle.to_radians().sin_cos();
    let middle = p(img.w as f32, img.h as f32) * 0.5;
    let mut out = Vec::new();
    for (line, l) in found.Lines()?.into_iter().enumerate() {
        for word in l.Words()? {
            let r = word.BoundingRect()?;
            let k = k as f32;
            let c = p(r.X + r.Width / 2.0, r.Y + r.Height / 2.0) * (1.0 / k) - middle;
            let c = p(c.x * cos - c.y * sin, c.x * sin + c.y * cos) + middle;
            out.push(Word {
                bx: Bx::around(c, r.Width / k, r.Height / k),
                text: word.Text()?.to_string_lossy(),
                line,
            });
        }
    }
    Ok(out)
}

/// Reads in the background, then calls `done`.
pub fn start(img: Arc<Image>, done: impl FnOnce(Vec<Word>) + Send + 'static) {
    std::thread::spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let t = std::time::Instant::now();
        let words = read(&img).unwrap_or_else(|e| {
            crate::log(&format!("text recognition: {e}"));
            Vec::new()
        });
        let ms = t.elapsed().as_millis();
        crate::log(&format!("{} words after {ms} ms", words.len()));
        done(words);
    });
}

/// The word at a place, or the nearest one if `far` is true.
pub fn word_at(words: &[Word], q: P, far: bool) -> Option<usize> {
    let off = |b: &Bx| {
        let c = p(q.x.clamp(b.l, b.r), q.y.clamp(b.t, b.b));
        // A step to another line counts more than a step along the line.
        (q.x - c.x).abs() + (q.y - c.y).abs() * 4.0
    };
    words
        .iter()
        .enumerate()
        .map(|(i, w)| (i, off(&w.bx), w.bx.h()))
        .filter(|(_, d, h)| far || *d <= h * 0.35)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|w| w.0)
}

/// The text of some words, with a line break after each line.
pub fn text(words: &[Word]) -> String {
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            out.push(if words[i - 1].line == w.line {
                ' '
            } else {
                '\n'
            });
        }
        out.push_str(&w.text);
    }
    out
}

/// One box for each line of the words.
pub fn rows(words: &[Word]) -> Vec<Bx> {
    let mut out: Vec<(usize, Bx)> = Vec::new();
    for w in words {
        match out.last_mut() {
            Some((l, b)) if *l == w.line => {
                b.l = b.l.min(w.bx.l);
                b.t = b.t.min(w.bx.t);
                b.r = b.r.max(w.bx.r);
                b.b = b.b.max(w.bx.b);
            }
            _ => out.push((w.line, w.bx)),
        }
    }
    out.into_iter().map(|r| r.1.grow(r.1.h() * 0.12)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_become_rows_and_text() {
        let w = |text: &str, line, l: f32| Word {
            bx: Bx::new(l, line as f32 * 20.0, l + 30.0, line as f32 * 20.0 + 10.0),
            text: text.into(),
            line,
        };
        let all = [w("The", 0, 0.), w("quick", 0, 40.), w("fox", 1, 0.)];
        assert_eq!(text(&all), "The quick\nfox");
        assert_eq!(rows(&all).len(), 2);
        assert_eq!(word_at(&all, p(45., 5.), false), Some(1));
        assert_eq!(word_at(&all, p(200., 24.), false), None);
        assert_eq!(word_at(&all, p(200., 24.), true), Some(2));
    }
}
