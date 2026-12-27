//! Everything that hands a picture to other programs: drag, share window, sound.

use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::*;
use windows::core::*;
use windows_collections::{IIterable, IIterable_Impl, IIterator, IIterator_Impl};

/// Moves the thumbnail window with the pointer during a drag.
/// (Windows' own drag picture shows only over apps that support it.)
#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        // Another app has the focus, so Esc comes from the keyboard hook.
        if escape.as_bool() || crate::hook::escaped() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Drags the file out. Returns true after a drop that another app accepted.
/// Blocks until the button goes up, so no app state may be borrowed.
pub fn drag_file(file: &Path) -> Result<bool> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let source: IDropSource = Source.into();
        let mut effect = DROPEFFECT_NONE;
        crate::hook::grab(crate::hook::ESC_ONLY);
        let r = DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect);
        crate::hook::grab(crate::hook::OFF);
        r.ok()?;
        Ok(r == DRAGDROP_S_DROP && effect != DROPEFFECT_NONE)
    }
}

/// Windows documents storage files as agile: every thread can use them directly.
#[derive(Clone)]
struct AgileItem(IStorageItem);
unsafe impl Send for AgileItem {}
unsafe impl Sync for AgileItem {}

/// A WinRT list with one item.
#[implement(IIterable<IStorageItem>)]
struct One(AgileItem);
#[implement(IIterator<IStorageItem>)]
struct OneStep(AgileItem, AtomicBool);

impl IIterable_Impl<IStorageItem> for One_Impl {
    fn First(&self) -> Result<IIterator<IStorageItem>> {
        Ok(OneStep(self.0.clone(), true.into()).into())
    }
}
impl IIterator_Impl<IStorageItem> for OneStep_Impl {
    fn Current(&self) -> Result<IStorageItem> {
        if self.1.load(SeqCst) {
            Ok(self.0.0.clone())
        } else {
            Err(E_BOUNDS.into())
        }
    }
    fn HasCurrent(&self) -> Result<bool> {
        Ok(self.1.load(SeqCst))
    }
    fn MoveNext(&self) -> Result<bool> {
        self.1.store(false, SeqCst);
        Ok(false)
    }
    fn GetMany(&self, to: &mut [Option<IStorageItem>]) -> Result<u32> {
        match to.first_mut() {
            Some(t) if self.1.swap(false, SeqCst) => {
                *t = Some(self.0.0.clone());
                Ok(1)
            }
            _ => Ok(0),
        }
    }
}

/// The Windows share window: mail, WhatsApp, nearby devices and so on.
pub fn share_window(hwnd: HWND, file: &Path) -> Result<()> {
    let path = HSTRING::from(file.as_os_str());
    let name = HSTRING::from(file.file_stem().unwrap_or_default());
    unsafe {
        let i = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
        let m: DataTransferManager = i.GetForWindow(hwnd)?;
        let token = std::sync::Arc::new(std::sync::Mutex::new(0i64));
        let mine = token.clone();
        *token.lock().unwrap() = m.DataRequested(&TypedEventHandler::<
            DataTransferManager,
            DataRequestedEventArgs,
        >::new(move |from, args| {
            if let (Some(from), Some(args)) = (from.as_ref(), args.as_ref()) {
                from.RemoveDataRequested(*mine.lock().unwrap())?;
                let request = args.Request()?;
                // Windows waits for the deferral while the file object is made.
                let wait = request.GetDeferral()?;
                let (path, name) = (path.clone(), name.clone());
                std::thread::spawn(move || {
                    let r = (|| -> Result<()> {
                        let f: IStorageItem =
                            StorageFile::GetFileFromPathAsync(&path)?.join()?.cast()?;
                        let d = request.Data()?;
                        d.Properties()?.SetTitle(&name)?;
                        d.SetStorageItemsReadOnly(&IIterable::<IStorageItem>::from(One(AgileItem(
                            f,
                        ))))
                    })();
                    if let Err(e) = r {
                        crate::log(&format!("share: {e}"));
                    }
                    let _ = wait.Complete();
                });
            }
            Ok(())
        }))?;
        i.ShowShareUIForWindow(hwnd)
    }
}

/// Opens the folder with the file selected.
pub fn reveal(file: &Path) -> Result<()> {
    unsafe {
        let mut id = std::ptr::null_mut();
        SHParseDisplayName(&HSTRING::from(file.as_os_str()), None, &mut id, 0, None)?;
        let r = SHOpenFolderAndSelectItems(id, None, 0);
        CoTaskMemFree(Some(id as _));
        r
    }
}

/// The name of the app that opens files of this type, for example "Photos" for ".png".
pub fn viewer_name(end: &str) -> Option<String> {
    let mut b = [0u16; 128];
    let mut n = b.len() as u32;
    unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_FRIENDLYAPPNAME,
            &HSTRING::from(end),
            w!("open"),
            Some(PWSTR(b.as_mut_ptr())),
            &mut n,
        )
    }
    .ok()
    .ok()?;
    let s = String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1)]);
    (!s.is_empty()).then_some(s)
}

/// A short camera shutter, made here: two soft clicks of filtered noise.
fn shutter_wav() -> Vec<u8> {
    const RATE: u32 = 44100;
    let n = (RATE as f32 * 0.16) as usize;
    let mut seed = 0x2545_F491u32;
    let mut low = 0.0f32;
    let mut pcm = Vec::with_capacity(n * 2);
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
        let hit = |at: f32, fade: f32| {
            if t < at {
                0.0
            } else {
                (-(t - at) / fade).exp()
            }
        };
        low += (noise * (hit(0.0, 0.006) + 0.75 * hit(0.062, 0.013)) - low) * 0.42;
        pcm.extend_from_slice(&((low * 0.4 * 32767.0) as i16).to_le_bytes());
    }
    let mut w = Vec::with_capacity(44 + pcm.len());
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes());
    for v in [2u16, 16] {
        w.extend_from_slice(&v.to_le_bytes());
    }
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    w.extend_from_slice(&pcm);
    w
}

pub fn shutter() {
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    let w = WAV.get_or_init(shutter_wav);
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(w.as_ptr() as _),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}
