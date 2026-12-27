//! Makes a new video from a part of an old one: a part of its time and of its picture. Also
//! takes small pictures out of a video. The frames stay on the graphics card.

use super::gpu::{Canvas, Gpu, Page};
use super::mix::RATE;
use super::plan::{self, Compression, SECOND};
use super::writer::{Writer, attributes, manager, pair, ways};
use super::{media, mp4};
use crate::geom::Rect;
use crate::image::Image;
use crate::log;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::*;

#[derive(Clone, Debug)]
pub struct Order {
    pub file: PathBuf,
    /// The new file.
    pub to: PathBuf,
    pub from: i64,
    pub until: i64,
    /// The part of the picture, with even sides.
    pub area: Rect,
    pub compression: Compression,
}

/// A new file that is on its way. When this goes away, the work stops.
pub struct Work {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicU32>,
}

impl Work {
    /// `tell` runs on another thread, one time.
    pub fn start(
        order: Order,
        tell: impl FnOnce(std::result::Result<PathBuf, String>) + Send + 'static,
    ) -> Work {
        let w = Work {
            stop: Arc::default(),
            done: Arc::default(),
        };
        let (stop, done) = (w.stop.clone(), w.done.clone());
        std::thread::spawn(move || tell(order.run(&stop, &done)));
        w
    }
    /// How much of the file is complete, from 0 to 1.
    pub fn part(&self) -> f32 {
        self.done.load(SeqCst) as f32 / 1000.0
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
    }
}

/// Media Foundation for the time of `f`, on a thread of ours.
fn with_media<R>(f: impl FnOnce() -> Result<R>) -> Result<R> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        media()?;
        let r = f();
        let _ = MFShutdown();
        r
    }
}

impl Order {
    /// Writes the file. Without success, no new file stays.
    pub fn run(&self, stop: &AtomicBool, done: &AtomicU32) -> std::result::Result<PathBuf, String> {
        let begin = Instant::now();
        let r = with_media(|| self.write(stop, done));
        match r {
            Ok(frames) => {
                let ms = begin.elapsed().as_millis();
                log(&format!("cut: {frames} frames in {ms} ms"));
                Ok(self.to.clone())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&self.to);
                log(&format!("cut: {e}"));
                Err(e.to_string())
            }
        }
    }

    fn write(&self, stop: &AtomicBool, done: &AtomicU32) -> Result<u64> {
        let table = mp4::read(&self.file).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let fps = plan::fps_of(&table.times);
        let g = Gpu::new()?;
        let canvas = Canvas::new(&g, (self.area.w(), self.area.h()))?;
        let mut last = Error::from(E_FAIL);
        for way in ways(canvas.size, fps) {
            let r = (|| {
                let source = Source::open(&g, &self.file, true)?;
                let sound = source.sound.is_some();
                let mut w = Writer::new(&g, &canvas, &self.to, sound, self.compression, way)?;
                w.wait()?;
                w.feed()?;
                w.until = self.until - self.from;
                let frame = SECOND / way.fps as i64;
                self.copy(&g, &canvas, &source, &mut w, frame, stop, done)?;
                let frames = w.frames;
                w.finish()?;
                Ok(frames)
            })();
            match r {
                Ok(n) => return Ok(n),
                Err(e) if stop.load(SeqCst) => return Err(e),
                Err(e) => {
                    log(&format!("cut: {way:?} failed: {e}"));
                    last = e;
                }
            }
        }
        Err(last)
    }

    #[allow(clippy::too_many_arguments)]
    fn copy(
        &self,
        g: &Gpu,
        canvas: &Canvas,
        source: &Source,
        w: &mut Writer,
        frame: i64,
        stop: &AtomicBool,
        done: &AtomicU32,
    ) -> Result<()> {
        let page = Page::new(g, source.size, source.size)?;
        let to = Rect::new(0, 0, canvas.size.0, canvas.size.1);
        let long = self.until - self.from;
        // The canvas has the frame that shows at the start, but it is not in the file yet.
        let mut first = false;
        let mut newest = 0;
        source.seek(self.from)?;
        let (mut film, mut ears) = (true, source.sound.is_some());
        while film || ears {
            if stop.load(SeqCst) {
                return Err(E_ABORT.into());
            }
            let (stream, news) = source.next()?;
            let mine = stream == source.film;
            let Some((t, s)) = news else {
                // One stream is at its end.
                if mine {
                    film = false;
                } else {
                    ears = false;
                }
                continue;
            };
            if mine {
                let end = t >= self.until - NEAR;
                if t > self.from + NEAR && std::mem::take(&mut first) {
                    write(w, 0, stop)?;
                }
                if end {
                    film = false;
                    source.enough(stream)?;
                    continue;
                }
                page.take(g, &s)?;
                canvas.draw(g, &page.canvas.tex, 0.0, self.area, to)?;
                if t <= self.from + NEAR {
                    first = true;
                } else {
                    newest = t - self.from;
                    write(w, newest, stop)?;
                }
                let part = (t - self.from).clamp(0, long) * 1000 / long.max(1);
                done.store(part as u32, SeqCst);
            } else {
                if t >= self.until {
                    ears = false;
                    source.enough(stream)?;
                    continue;
                }
                let samples = samples(&s)?;
                let n = samples.len() as i64 / 2;
                if let Some((skip, n, at)) = inside(t, n, self.from, self.until) {
                    let (a, z) = (skip as usize * 2, (skip + n) as usize * 2);
                    w.sound(at, &samples[a..z])?;
                }
            }
        }
        if first {
            write(w, 0, stop)?;
        }
        // The last picture stays until the end.
        if long - newest > frame * 3 / 2 {
            write(w, long - frame, stop)?;
        }
        done.store(1000, SeqCst);
        Ok(())
    }
}

/// Writes the canvas. The encoder has only some pictures at a time, so this waits for it.
fn write(w: &mut Writer, t: i64, stop: &AtomicBool) -> Result<()> {
    while !w.picture(t)? {
        if stop.load(SeqCst) {
            return Err(E_ABORT.into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// Two times that are nearer than this are the same frame.
const NEAR: i64 = SECOND / 2000;

/// The part of a packet of `n` samples from the time `t` that is between two times: how many
/// samples to leave out, how many to keep, and the time of the first one from `from`.
fn inside(t: i64, n: i64, from: i64, until: i64) -> Option<(i64, i64, i64)> {
    let place = |t: i64| (t * RATE + SECOND / 2).div_euclid(SECOND);
    let skip = place(from - t).clamp(0, n);
    let end = place(until - t).clamp(0, n);
    let at = (t + skip * SECOND / RATE - from).max(0);
    (end > skip).then_some((skip, end - skip, at))
}

fn samples(s: &IMFSample) -> Result<Vec<i16>> {
    unsafe {
        let b = s.ConvertToContiguousBuffer()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        b.Lock(&mut p, None, Some(&mut n))?;
        let all = std::slice::from_raw_parts(p, n as usize & !3);
        let out = all
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        b.Unlock()?;
        Ok(out)
    }
}

/// An open video. Its frames come as they are in the file, because the color change of the
/// reader takes BT.601 for each small video. `Page` changes the colors.
struct Source {
    reader: IMFSourceReader,
    film: u32,
    sound: Option<u32>,
    /// The size of the frames that it gives.
    size: (i32, i32),
}

impl Source {
    fn open(g: &Gpu, file: &Path, sound: bool) -> Result<Source> {
        unsafe {
            let a = attributes(2)?;
            a.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager(g)?)?;
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(file.as_os_str()), &a)?;
            let all = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
            reader.SetStreamSelection(all, false)?;
            let (mut film, mut ears, mut size) = (None, None, (0, 0));
            for i in 0.. {
                let Ok(t) = reader.GetNativeMediaType(i, 0) else {
                    break;
                };
                let kind = t.GetMajorType()?;
                match () {
                    () if kind == MFMediaType_Video && film.is_none() => {
                        let n = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
                        size = ((n >> 32) as i32, n as u32 as i32);
                        let to = MFCreateMediaType()?;
                        to.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                        to.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                        to.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.0 as u32, size.1 as u32))?;
                        reader.SetCurrentMediaType(i, None, &to)?;
                        film = Some(i);
                    }
                    () if kind == MFMediaType_Audio && sound && ears.is_none() => {
                        let to = MFCreateMediaType()?;
                        to.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                        to.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
                        to.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                        to.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
                        to.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                        reader.SetCurrentMediaType(i, None, &to)?;
                        ears = Some(i);
                    }
                    _ => continue,
                }
                reader.SetStreamSelection(i, true)?;
            }
            Ok(Source {
                reader,
                film: film.ok_or(Error::new(E_FAIL, "the file has no video"))?,
                sound: ears,
                size,
            })
        }
    }

    /// Goes to the last complete picture before this time.
    fn seek(&self, t: i64) -> Result<()> {
        let at = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(t);
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &at) }
    }
    /// This stream is not necessary any more.
    fn enough(&self, stream: u32) -> Result<()> {
        unsafe { self.reader.SetStreamSelection(stream, false) }
    }
    /// The next frame or sound, with its stream and its time. None is the end of the stream.
    fn next(&self) -> Result<(u32, Option<(i64, IMFSample)>)> {
        loop {
            let (mut stream, mut flags, mut t, mut s) = (0, 0, 0, None);
            unsafe {
                self.reader.ReadSample(
                    MF_SOURCE_READER_ANY_STREAM.0 as u32,
                    0,
                    Some(&mut stream),
                    Some(&mut flags),
                    Some(&mut t),
                    Some(&mut s),
                )?
            };
            if let Some(s) = s {
                return Ok((stream, Some((t, s))));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok((stream, None));
            }
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(E_FAIL.into());
            }
        }
    }
}

/// Small pictures of a video, on a thread of their own. When this goes away, it stops.
pub struct Pictures(Arc<AtomicBool>);

impl Drop for Pictures {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
    }
}

impl Pictures {
    /// `times` go upwards. `tell` gets the number of the time with its picture.
    pub fn start(
        file: PathBuf,
        times: Vec<i64>,
        size: (i32, i32),
        tell: impl Fn(usize, Image) + Send + 'static,
    ) -> Pictures {
        let stop: Arc<AtomicBool> = Arc::default();
        let end = stop.clone();
        std::thread::spawn(move || {
            let begin = Instant::now();
            // The video that plays is more important.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
            let r = with_media(|| {
                let g = Gpu::new()?;
                let source = Source::open(&g, &file, false)?;
                let page = Page::new(&g, source.size, size)?;
                // In a long video, the nearest complete picture is good enough and fast.
                let far = times.windows(2).all(|w| w[1] - w[0] > 2 * SECOND);
                for (i, want) in times.iter().enumerate() {
                    // A jump starts at a complete picture. For a near one, it is faster to go on.
                    if i == 0 || far {
                        source.seek(*want)?;
                    }
                    while let (_, Some((t, s))) = source.next()? {
                        if end.load(SeqCst) {
                            return Ok(());
                        }
                        if far || t >= want - NEAR {
                            page.take(&g, &s)?;
                            tell(i, page.canvas.picture(&g, 1.0)?);
                            break;
                        }
                    }
                }
                Ok(())
            });
            if let Err(e) = r {
                return log(&format!("small pictures: {e}"));
            }
            let ms = begin.elapsed().as_millis();
            log(&format!("small pictures after {ms} ms"));
        });
        Pictures(stop)
    }
}

/// The texture of a decoded frame, and its number in it.
pub fn texture(s: &IMFSample) -> Result<(ID3D11Texture2D, u32)> {
    unsafe {
        let b: IMFDXGIBuffer = s.GetBufferByIndex(0)?.cast()?;
        let mut tex: Option<ID3D11Texture2D> = None;
        b.GetResource(&ID3D11Texture2D::IID, &mut tex as *mut _ as *mut _)?;
        Ok((tex.ok_or(Error::from(E_FAIL))?, b.GetSubresourceIndex()?))
    }
}

/// For tests without the interface, only with CORNERSHOT_DEBUG:
/// `cornershot --cut <file.mp4> <from> <until> <l,t,r,b> <new file.mp4>`, in seconds.
pub fn try_out() {
    let a: Vec<String> = std::env::args().skip(2).collect();
    let time = |i: usize| Some((a.get(i)?.parse::<f64>().ok()? * SECOND as f64) as i64);
    let order = || {
        let n: Vec<i32> = a
            .get(3)?
            .split(',')
            .filter_map(|n| n.parse().ok())
            .collect();
        let [l, t, r, b] = n[..] else { return None };
        Some(Order {
            file: a.first()?.into(),
            to: a.get(4)?.into(),
            from: time(1)?,
            until: time(2)?,
            area: Rect::new(l, t, r, b),
            compression: Compression::Normal,
        })
    };
    match order() {
        Some(o) => drop(o.run(&AtomicBool::new(false), &AtomicU32::new(0))),
        None => log("cut: wrong words after --cut"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_ends_at_the_exact_sample() {
        // A packet of 1024 samples from one second on.
        let (t, n) = (SECOND, 1024);
        assert_eq!(inside(t, n, 0, 9 * SECOND), Some((0, 1024, SECOND)));
        // 100 samples of it are before the start, or after the end.
        let edge = SECOND + 100 * SECOND / RATE;
        assert_eq!(inside(t, n, edge, 9 * SECOND), Some((100, 924, 0)));
        assert_eq!(inside(t, n, 0, edge), Some((0, 100, SECOND)));
        assert_eq!(inside(t, n, 2 * SECOND, 9 * SECOND), None);
        assert_eq!(inside(t, n, 0, SECOND), None);
    }

    #[test]
    fn packets_after_a_cut_have_no_gap() {
        let (from, until) = (SECOND / 3, 2 * SECOND / 3);
        let mut next = 0;
        for i in 0..60 {
            let t = i * 1024 * SECOND / RATE;
            if let Some((_, n, at)) = inside(t, 1024, from, until) {
                assert!((at - next).abs() < SECOND / RATE, "{at} {next}");
                next = at + n * SECOND / RATE;
            }
        }
        assert!((next - (until - from)).abs() < 2 * SECOND / RATE);
    }
}
