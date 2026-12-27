//! The MP4 file: H.264 from the graphics card, and AAC for the sound. Windows needs about
//! a third of a second to open the encoder, so that happens on a thread of its own. Frames
//! and sound wait until then. After that they go to the encoder step by step: all at once
//! would keep the graphics card so busy that Windows leaves out frames of the screen.

use super::gpu::{Canvas, Convert, Gpu};
use super::mix::RATE;
use super::plan::{self, Compression};
use crate::log;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::*;

/// Pictures that the encoder can hold at the same time. When all are in use, the recording
/// leaves out a frame, so its memory never grows.
const MOST_HELD: u32 = 16;
/// The memory of the graphics card for the frames that wait while the encoder opens. It is
/// free again after that.
const MOST_WAITING: i64 = 384 << 20;
/// The most waiting frames that the encoder gets at once.
const MOST_AT_ONCE: u128 = 3;
/// So many textures stay out of the queue when the encoder is open.
const SPARE: u32 = 4;

/// How many frames can wait while the encoder opens, and the most frames per second until
/// then. Half a second is enough, but Windows gives some frames twice. If the memory is too
/// small for that, fewer frames come.
fn waiting(size: (i32, i32), fps: u32) -> (u32, u32) {
    let one = size.0 as i64 * size.1 as i64 * 3 / 2;
    let room = (MOST_WAITING / one).clamp(MOST_HELD as i64, 240) as u32;
    let mut first = fps;
    while first > 30 && first / 2 > room {
        first /= 2;
    }
    (room.min(first * 2 / 3 + 4).max(MOST_HELD), first)
}

/// How to write the video. The first way that works is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// With the encoder of the graphics card.
    pub card: bool,
    pub most_side: i32,
    pub fps: u32,
}

pub fn ways(size: (i32, i32), fps: u32) -> Vec<Way> {
    let card = |most_side, fps| Way {
        card: true,
        most_side,
        fps,
    };
    let mut out = Vec::new();
    if size.0.min(size.1) >= plan::LEAST_FOR_CARD {
        out.push(card(4096, fps));
        if fps > 60 {
            out.push(card(4096, 60));
        }
        if size.0.max(size.1) > 1920 {
            out.push(card(1920, fps.min(60)));
        }
    }
    // The processor is too slow for more.
    out.push(Way {
        card: false,
        most_side: 1920,
        fps: fps.min(60),
    });
    out
}

/// Media Foundation and Direct3D objects of this program work on all threads.
pub struct Moved<T>(pub T);
unsafe impl<T> Send for Moved<T> {}

/// The open file with its encoder.
struct Sink {
    out: IMFSinkWriter,
    video: u32,
    sound: Option<u32>,
}

enum State {
    /// Another thread opens the encoder.
    Opens(JoinHandle<Result<Moved<Sink>>>),
    Open(Sink),
    Failed,
}

enum Kind {
    Video,
    Sound,
}

pub struct Writer {
    state: State,
    /// What the encoder did not get yet.
    queue: VecDeque<(Kind, IMFSample)>,
    /// When the encoder got the last frame of the queue.
    fed: Instant,
    pool: IMFVideoSampleAllocatorEx,
    /// The most textures of the pool for the start.
    most: u32,
    /// The smaller pool for the time after the start.
    later: Option<IMFVideoSampleAllocatorEx>,
    convert: Convert,
    /// How long one frame stays.
    frame: i64,
    /// No frame stays longer than until this time.
    pub until: i64,
    /// The most frames per second while the encoder opens.
    pub first_fps: u32,
    pub frames: u64,
    pub left_out: u64,
}

pub fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// Lets Media Foundation use our graphics device.
pub fn manager(g: &Gpu) -> Result<IMFDXGIDeviceManager> {
    unsafe {
        let (mut token, mut m) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut m)?;
        let m = m.ok_or(Error::from(E_FAIL))?;
        m.ResetDevice(&g.d3d, token)?;
        Ok(m)
    }
}

pub fn attributes(n: u32) -> Result<IMFAttributes> {
    let mut a = None;
    unsafe { MFCreateAttributes(&mut a, n)? };
    a.ok_or(Error::from(E_FAIL))
}

fn video_type(sub: &GUID, size: (i32, i32), fps: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, sub)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.0 as u32, size.1 as u32))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}

/// What the encoder must make.
struct Plan {
    file: PathBuf,
    size: (i32, i32),
    sound: bool,
    compression: Compression,
    way: Way,
}

impl Sink {
    fn open(plan: &Plan, manager: &IMFDXGIDeviceManager) -> Result<Sink> {
        let begin = Instant::now();
        let (size, way) = (plan.size, plan.way);
        unsafe {
            let a = attributes(4)?;
            a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, way.card as u32)?;
            // The writer would stop us when one stream is late. We count for ourselves.
            a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            a.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            if way.card {
                a.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, manager)?;
            }
            let out = MFCreateSinkWriterFromURL(&HSTRING::from(plan.file.as_os_str()), None, &a)?;

            let to = video_type(&MFVideoFormat_H264, size, way.fps)?;
            let rate = plan::bit_rate(size.0, size.1, way.fps, plan.compression);
            to.SetUINT32(&MF_MT_AVG_BITRATE, rate)?;
            to.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let video = out.AddStream(&to)?;
            let from = video_type(&MFVideoFormat_NV12, size, way.fps)?;
            let p = attributes(4)?;
            // A still screen needs almost nothing, so the rate changes with the picture.
            p.SetUINT32(
                &CODECAPI_AVEncCommonRateControlMode,
                eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32,
            )?;
            p.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, rate)?;
            p.SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, rate / 2 * 3)?;
            // A complete picture each 2 seconds, so a player can jump fast.
            p.SetUINT32(&CODECAPI_AVEncMPVGOPSize, 2 * way.fps)?;
            out.SetInputMediaType(video, &from, &p)?;

            let sound = if plan.sound {
                Some(add_sound(&out)?)
            } else {
                None
            };
            out.BeginWriting()?;
            let s = Sink { out, video, sound };
            log(&format!(
                "record: {}x{}, {} fps, {} Mbit/s, with {}, open after {} ms",
                size.0,
                size.1,
                way.fps,
                rate / 1_000_000,
                s.encoder().unwrap_or("an unknown encoder".into()),
                begin.elapsed().as_millis()
            ));
            Ok(s)
        }
    }

    fn write(&self, kind: Kind, s: &IMFSample) -> Result<()> {
        let stream = match kind {
            Kind::Video => Some(self.video),
            Kind::Sound => self.sound,
        };
        match stream {
            Some(n) => unsafe { self.out.WriteSample(n, s) },
            None => Ok(()),
        }
    }

    /// The name of the encoder in use.
    fn encoder(&self) -> Option<String> {
        unsafe {
            let mut t: Option<IMFTransform> = None;
            self.out
                .GetServiceForStream(
                    self.video,
                    &GUID::zeroed(),
                    &IMFTransform::IID,
                    &mut t as *mut _ as *mut _,
                )
                .ok()?;
            let t = t?;
            let text = |key: &GUID| {
                let mut name = [0u16; 256];
                let mut n = 0;
                let a = t.GetAttributes().ok()?;
                a.GetString(key, &mut name, Some(&mut n)).ok()?;
                Some(String::from_utf16_lossy(&name[..n as usize]))
            };
            let card = text(&MFT_ENUM_HARDWARE_URL_Attribute).is_some();
            let kind = if card { "graphics card" } else { "processor" };
            let name = text(&MFT_FRIENDLY_NAME_Attribute).unwrap_or_default();
            Some(format!("the {kind} {name}"))
        }
    }
}

/// Textures for the frames, at most `most` at the same time.
fn textures(
    manager: &IMFDXGIDeviceManager,
    size: (i32, i32),
    fps: u32,
    most: u32,
) -> Result<IMFVideoSampleAllocatorEx> {
    unsafe {
        let mut pool: Option<IMFVideoSampleAllocatorEx> = None;
        MFCreateVideoSampleAllocatorEx(
            &IMFVideoSampleAllocatorEx::IID,
            &mut pool as *mut _ as *mut _,
        )?;
        let pool = pool.ok_or(Error::from(E_FAIL))?;
        pool.SetDirectXManager(manager)?;
        let a = attributes(2)?;
        a.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
        let from = video_type(&MFVideoFormat_NV12, size, fps)?;
        pool.InitializeSampleAllocatorEx(3, most, &a, &from)?;
        Ok(pool)
    }
}

/// Gives the oldest waiting frame to the encoder, and the sound before it.
fn give(sink: &Sink, queue: &mut VecDeque<(Kind, IMFSample)>) -> Result<()> {
    while let Some((kind, s)) = queue.pop_front() {
        let video = matches!(kind, Kind::Video);
        sink.write(kind, &s)?;
        if video {
            break;
        }
    }
    Ok(())
}

impl Writer {
    pub fn new(
        g: &Gpu,
        canvas: &Canvas,
        file: &Path,
        sound: bool,
        compression: Compression,
        way: Way,
    ) -> Result<Writer> {
        let size = plan::video_size(canvas.size.0, canvas.size.1, way.most_side);
        let manager = manager(g)?;
        let (most, first_fps) = waiting(size, way.fps);
        let pool = textures(&manager, size, way.fps, most)?;
        let later = textures(&manager, size, way.fps, MOST_HELD)?;
        let convert = Convert::new(g, canvas, size, way.fps)?;
        let plan = Plan {
            file: file.into(),
            size,
            sound,
            compression,
            way,
        };
        let m = Moved(manager);
        let opens = std::thread::spawn(move || {
            let m = m;
            Sink::open(&plan, &m.0).map(Moved)
        });
        Ok(Writer {
            state: State::Opens(opens),
            queue: VecDeque::new(),
            fed: Instant::now(),
            pool,
            most,
            later: Some(later),
            convert,
            frame: plan::SECOND / way.fps as i64,
            until: i64::MAX,
            first_fps,
            frames: 0,
            left_out: 0,
        })
    }

    /// Is the encoder open?
    pub fn ready(&mut self) -> Result<bool> {
        match &self.state {
            State::Opens(t) if !t.is_finished() => Ok(false),
            _ => self.wait().map(|_| true),
        }
    }

    /// Waits until the encoder is open.
    pub fn wait(&mut self) -> Result<()> {
        let failed = || Error::new(E_FAIL, "the encoder did not open");
        match std::mem::replace(&mut self.state, State::Failed) {
            State::Opens(t) => {
                self.state = State::Open(t.join().map_err(|_| failed())??.0);
                self.fed = Instant::now();
                Ok(())
            }
            State::Failed => Err(failed()),
            open => {
                self.state = open;
                Ok(())
            }
        }
    }

    /// Gives the encoder the next frame that waited, at twice the speed of the recording. The
    /// answer is the time until the next one, or None when none waits.
    pub fn feed(&mut self) -> Result<Option<Duration>> {
        let State::Open(sink) = &self.state else {
            return Ok(None);
        };
        let step = Duration::from_nanos(self.frame as u64 * 100 / 2);
        if !self.queue.is_empty() {
            let past = self.fed.elapsed();
            if past < step {
                return Ok(Some(step - past));
            }
            // After a slow moment, it gives the missed frames too, but only a few at once.
            let due = (past.as_nanos() / step.as_nanos()).min(MOST_AT_ONCE) as u32;
            self.fed = (self.fed + step * due).max(Instant::now() - step);
            for _ in 0..due {
                give(sink, &mut self.queue)?;
            }
        }
        if !self.queue.is_empty() {
            return Ok(Some(step));
        }
        if let Some(small) = self.later.take() {
            // The textures of the start go away as soon as the encoder has read them.
            let large = std::mem::replace(&mut self.pool, small);
            unsafe { large.UninitializeSampleAllocator()? };
        }
        Ok(None)
    }

    fn put(&mut self, kind: Kind, s: IMFSample) -> Result<()> {
        match &self.state {
            State::Open(sink) if self.queue.is_empty() => sink.write(kind, &s),
            _ => {
                self.queue.push_back((kind, s));
                Ok(())
            }
        }
    }

    /// Writes the present canvas as the frame of the time `t`. Leaves it out when the
    /// encoder is behind; then the answer is false.
    pub fn picture(&mut self, t: i64) -> Result<bool> {
        // Without a free texture, Windows waits one second for one. But the textures in the
        // queue become free only through this thread, so some must always be out of it.
        if self.later.is_some() {
            let waits = |q: &VecDeque<(Kind, IMFSample)>| {
                q.iter().filter(|(k, _)| matches!(k, Kind::Video)).count() as u32
            };
            if let State::Open(sink) = &self.state {
                while waits(&self.queue) + SPARE > self.most {
                    give(sink, &mut self.queue)?;
                }
            } else if waits(&self.queue) >= self.most {
                self.left_out += 1;
                return Ok(false);
            }
        }
        unsafe {
            let s = match self.pool.AllocateSample() {
                Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => {
                    self.left_out += 1;
                    return Ok(false);
                }
                r => r?,
            };
            let b: IMFDXGIBuffer = s.GetBufferByIndex(0)?.cast()?;
            let mut tex: Option<ID3D11Texture2D> = None;
            b.GetResource(&ID3D11Texture2D::IID, &mut tex as *mut _ as *mut _)?;
            let tex = tex.ok_or(Error::from(E_FAIL))?;
            self.convert.run(&tex, b.GetSubresourceIndex()?)?;
            let b: IMFMediaBuffer = b.cast()?;
            b.SetCurrentLength(b.GetMaxLength()?)?;
            s.SetSampleTime(t)?;
            s.SetSampleDuration(self.frame.min(self.until - t).max(1))?;
            self.put(Kind::Video, s)?;
            self.frames += 1;
            Ok(true)
        }
    }

    pub fn sound(&mut self, t: i64, samples: &[i16]) -> Result<()> {
        let n = size_of_val(samples);
        unsafe {
            let b = MFCreateMemoryBuffer(n as u32)?;
            let mut to = std::ptr::null_mut();
            b.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(samples.as_ptr().cast::<u8>(), to, n);
            b.Unlock()?;
            b.SetCurrentLength(n as u32)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&b)?;
            s.SetSampleTime(t)?;
            s.SetSampleDuration(samples.len() as i64 / 2 * plan::SECOND / RATE)?;
            self.put(Kind::Sound, s)
        }
    }

    /// Completes the file.
    pub fn finish(mut self) -> Result<()> {
        self.wait()?;
        match &self.state {
            State::Open(sink) => {
                for (kind, s) in self.queue.drain(..) {
                    sink.write(kind, &s)?;
                }
                unsafe { sink.out.Finalize() }
            }
            _ => Err(E_FAIL.into()),
        }
    }
}

fn add_sound(out: &IMFSinkWriter) -> Result<u32> {
    let kind = |sub: &GUID, bytes: u32| -> Result<IMFMediaType> {
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, sub)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
            Ok(t)
        }
    };
    unsafe {
        // 192 kbit/s, the most that the encoder of Windows gives.
        let n = out.AddStream(&kind(&MFAudioFormat_AAC, 24_000)?)?;
        let from = kind(&MFAudioFormat_PCM, RATE as u32 * 4)?;
        from.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        out.SetInputMediaType(n, &from, None)?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_that_wait_have_a_limit() {
        // More than half a second at the full rate, if it fits.
        assert_eq!(waiting((1280, 720), 60), (44, 60));
        assert_eq!(waiting((1920, 1080), 120), (84, 120));
        assert_eq!(waiting((3840, 2160), 60), (32, 60));
        assert_eq!(waiting((3840, 2160), 120), (32, 60));
        for size in [(64, 64), (2560, 1440), (3840, 2160), (4096, 2304)] {
            for fps in [30, 60, 120, 165, 240] {
                let (n, first) = waiting(size, fps);
                let bytes = n as i64 * size.0 as i64 * size.1 as i64 * 3 / 2;
                assert!(bytes <= MOST_WAITING, "{size:?} {fps}: {n}");
                assert!(n >= first / 2, "{size:?} {fps}: {n} at {first}");
            }
        }
    }

    #[test]
    fn small_pictures_go_to_the_processor() {
        assert_eq!(ways((100, 1000), 60).len(), 1);
        assert!(!ways((100, 1000), 60)[0].card);
        assert_eq!(ways((1920, 1080), 60).len(), 2);
        assert_eq!(ways((1920, 1080), 165)[1].fps, 60);
        let w = ways((3840, 2160), 60);
        assert!(w.len() == 3 && w[0].card && w[1].most_side == 1920 && !w[2].card);
    }
}
