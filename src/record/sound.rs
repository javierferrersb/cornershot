//! Listens to the computer (all that plays), to one app, and to the microphone.

use super::mix::{Frame, Mix, RATE};
use crate::{clock, log};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::*;

/// Windows keeps this much if we are late. In 100 ns.
const BUFFER: i64 = 5_000_000;
/// Sound that is younger than this can still be on its way.
pub const LATE: i64 = 2_000_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ear {
    Computer,
    /// A process and all that it started.
    App(u32),
    Microphone,
}

/// None until the first picture gives the start of the time.
pub type Line = Arc<Mutex<Option<Mix>>>;

pub struct Sound {
    stop: Arc<AtomicBool>,
    pub line: Line,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Sound {
    /// `lost` runs one time if there is no microphone or Windows does not allow it.
    pub fn start(ears: Vec<Ear>, lost: impl Fn() + Send + 'static) -> Sound {
        let (stop, line) = (Arc::new(AtomicBool::new(false)), Line::default());
        let (end, to) = (stop.clone(), line.clone());
        let thread = std::thread::spawn(move || listen(&ears, &end, &to, lost));
        Sound {
            stop,
            line,
            thread: Some(thread),
        }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Device {
    client: IAudioClient,
    packets: IAudioCaptureClient,
    id: String,
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

/// The device that Windows uses now for this.
fn chosen(all: &IMMDeviceEnumerator, ear: Ear) -> Result<IMMDevice> {
    let flow = if ear == Ear::Microphone {
        eCapture
    } else {
        eRender
    };
    unsafe { all.GetDefaultAudioEndpoint(flow, eConsole) }
}

/// A name that changes when a person chooses another device.
fn name(all: &IMMDeviceEnumerator, ear: Ear) -> Result<String> {
    if let Ear::App(process) = ear {
        // Windows follows the device of the app for us.
        return Ok(process.to_string());
    }
    unsafe {
        let p = chosen(all, ear)?.GetId()?;
        let id = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        Ok(id)
    }
}

/// Rings when Windows finished the work.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Finished(std::sync::mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Finished_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// The sound of one process and all that it started.
fn app(process: u32) -> Result<IAudioClient> {
    let mut how = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let mut v = PROPVARIANT::default();
    // `v` only points to `how`, so Windows must not free it: nothing clears `v`.
    let inner = unsafe { &mut *v.Anonymous.Anonymous };
    inner.vt = VT_BLOB;
    inner.Anonymous.blob = BLOB {
        cbSize: size_of_val(&how) as u32,
        pBlobData: &mut how as *mut _ as *mut u8,
    };
    let v = std::mem::ManuallyDrop::new(v);
    let (tx, rx) = std::sync::mpsc::channel();
    let done: IActivateAudioInterfaceCompletionHandler = Finished(tx).into();
    unsafe {
        let work = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*v),
            &done,
        )?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|_| Error::new(E_FAIL, "Windows gave no answer"))?;
        let (mut r, mut client) = (HRESULT(0), None);
        work.GetActivateResult(&mut r, &mut client)?;
        r.ok()?;
        client.ok_or(Error::from(E_FAIL))?.cast()
    }
}

fn open(all: &IMMDeviceEnumerator, ear: Ear) -> Result<Device> {
    unsafe {
        let id = name(all, ear)?;
        let client: IAudioClient = match ear {
            Ear::App(process) => app(process)?,
            _ => chosen(all, ear)?.Activate(CLSCTX_ALL, None)?,
        };
        // Windows changes every device to this format.
        let how = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: 2,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let mut flags =
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if ear != Ear::Microphone {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &how, None)?;
        let packets = client.GetService()?;
        client.Start()?;
        Ok(Device {
            client,
            packets,
            id,
        })
    }
}

/// Moves all packets that wait to the line.
fn empty(d: &Device, source: usize, line: &Line) -> Result<()> {
    unsafe {
        while d.packets.GetNextPacketSize()? > 0 {
            let (mut data, mut n, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0u64);
            d.packets
                .GetBuffer(&mut data, &mut n, &mut flags, None, Some(&mut time))?;
            if let Some(mix) = &mut *line.lock().unwrap() {
                let quiet = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                if !quiet && n > 0 {
                    let all = std::slice::from_raw_parts(data as *const Frame, n as usize);
                    mix.add(source, time as i64, all);
                }
            }
            d.packets.ReleaseBuffer(n)?;
        }
        Ok(())
    }
}

fn listen(ears: &[Ear], stop: &AtomicBool, line: &Line, lost: impl Fn()) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    clock::urgent();
    let all: IMMDeviceEnumerator =
        match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(a) => a,
            Err(e) => return log(&format!("record: no sound: {e}")),
        };
    let mut open_now: Vec<Option<Device>> = ears.iter().map(|_| None).collect();
    let mut told = false;
    let mut look: Option<Instant> = None;
    while !stop.load(SeqCst) {
        // A person can plug in headphones at any time, so look for a change now and then.
        if look.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            for (ear, d) in ears.iter().zip(&mut open_now) {
                let new = name(&all, *ear).ok();
                if d.as_ref().map(|d| &d.id) == new.as_ref() && new.is_some() {
                    continue;
                }
                *d = None;
                match open(&all, *ear) {
                    Ok(new) => *d = Some(new),
                    Err(e) => {
                        if look.is_none() {
                            log(&format!("record: {ear:?}: {e}"));
                        }
                        if *ear == Ear::Microphone && !told {
                            told = true;
                            lost();
                        }
                    }
                }
            }
            look = Some(Instant::now());
        }
        for (i, d) in open_now.iter_mut().enumerate() {
            if let Some(Err(e)) = d.as_ref().map(|d| empty(d, i, line)) {
                log(&format!("record: {:?} stopped: {e}", ears[i]));
                *d = None;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
