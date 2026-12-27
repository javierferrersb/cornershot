//! The layer that shows the frames of a video. The player of Windows can do this too, but it
//! does not read which colors a video has. It takes BT.601 for a small video, and at first
//! also for a large one. So it gives us the frames as they are, and we change the colors.

use crate::gfx::*;
use crate::record::{Convert, raw_frame};
use std::sync::{Mutex, PoisonError};
use windows::Graphics::DirectX::Direct3D11::IDirect3DSurface;
use windows::Media::Playback::MediaPlayer;
use windows::UI::Composition::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::ICompositorInterop;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface;
use windows::core::*;

/// The last frame, as it is in the video.
struct Page {
    size: (u32, u32),
    surface: IDirect3DSurface,
    convert: Convert,
}

struct Chain {
    d3d: ID3D11Device,
    chain: IDXGISwapChain1,
    page: Option<Page>,
    size: (u32, u32),
    /// The player gave a frame.
    live: bool,
    /// Only the frame of this time may show.
    only: Option<i64>,
}
// The device takes calls from all threads, and the lock lets only one of them in.
unsafe impl Send for Chain {}

/// Frames come on threads of the player, and a new size comes from the window.
pub struct Frames(Mutex<Chain>);

impl Frames {
    pub fn new() -> Result<Frames> {
        unsafe {
            let d3d = d3d_device()?;
            let _ = d3d
                .GetImmediateContext()?
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let maker: IDXGIFactory2 = d3d.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let size = (16, 16);
            let how = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let chain = maker.CreateSwapChainForComposition(&d3d, &how, None)?;
            Ok(Frames(Mutex::new(Chain {
                d3d,
                page: None,
                chain,
                size,
                live: false,
                only: None,
            })))
        }
    }

    pub fn sprite(&self, g: &Gfx) -> Result<SpriteVisual> {
        let to: ICompositorInterop = g.comp.cast()?;
        let chain = &self.lock().chain;
        let surface = unsafe { to.CreateCompositionSurfaceForSwapChain(chain)? };
        let brush = g.comp.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        let sprite = g.comp.CreateSpriteVisual()?;
        sprite.SetBrush(&brush)?;
        Ok(sprite)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Chain> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Shows the frame that the player has now.
    pub fn show(&self, from: &MediaPlayer) -> Result<()> {
        let mut c = self.lock();
        c.live = true;
        match c.only {
            Some(t) if from.PlaybackSession()?.Position()?.duration != t => Ok(()),
            _ => c.show(from),
        }
    }

    /// From now on, only the frame of the time `t` shows.
    pub fn only(&self, t: i64) {
        self.lock().only = Some(t);
    }
    /// All frames show again.
    pub fn all(&self) {
        self.lock().only = None;
    }

    /// The size of the pictures in pixels.
    pub fn resize(&self, w: u32, h: u32, from: &MediaPlayer) -> Result<()> {
        let mut c = self.lock();
        if c.size == (w, h) {
            return Ok(());
        }
        let same = DXGI_SWAP_CHAIN_FLAG(0);
        unsafe { c.chain.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, same)? };
        c.size = (w, h);
        c.page = None;
        if c.live { c.show(from) } else { Ok(()) }
    }
}

impl Chain {
    fn show(&mut self, from: &MediaPlayer) -> Result<()> {
        let now = from.PlaybackSession()?;
        let size = (now.NaturalVideoWidth()?, now.NaturalVideoHeight()?);
        let page = match self.page.take() {
            Some(p) if p.size == size => p,
            _ => Page::new(&self.d3d, size, self.size)?,
        };
        let page = self.page.insert(page);
        from.CopyFrameToVideoSurface(&page.surface)?;
        unsafe {
            page.convert.run(&self.chain.GetBuffer(0)?, 0)?;
            // One picture for each refresh of the display, so the steps are even.
            self.chain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }
}

impl Page {
    fn new(d3d: &ID3D11Device, size: (u32, u32), to: (u32, u32)) -> Result<Page> {
        let tex = raw_frame(d3d, (size.0 as i32, size.1 as i32))?;
        let surface =
            unsafe { CreateDirect3D11SurfaceFromDXGISurface(&tex.cast::<IDXGISurface>()?)? };
        Ok(Page {
            size,
            surface: surface.cast()?,
            convert: Convert::back(d3d, &tex, (to.0 as i32, to.1 as i32))?,
        })
    }
}
