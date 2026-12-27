//! The stage: a clear window over all displays that lets every click through. The panel of an
//! editor is on it while it flies from the thumbnail or gets a new size. The graphics card then
//! moves all of its parts in the same frame, and no window must follow.

use super::float;
use super::glass::see_through;
use super::shell::{Shell, Window, animate};
use crate::capture;
use crate::geom::{Pt, Rect};
use crate::gfx::*;
use crate::msg::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const FLIGHT_MS: u32 = 430;
/// The glass gets its blur back in this time after a movement.
const CALM_MS: u32 = 220;

pub struct Stage {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    /// Holds the panel and its shadow.
    pub carrier: ContainerVisual,
    origin: Pt,
}

impl Stage {
    fn new(g: &Gfx) -> Result<Stage> {
        let all = capture::desktop_bounds();
        let hwnd = float(None, WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST)?;
        unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)? };
        see_through(hwnd);
        let (target, root) = g.attach(hwnd)?;
        let carrier = g.comp.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&carrier)?;
        let stage = Stage {
            hwnd,
            _target: target,
            carrier,
            origin: Pt { x: all.l, y: all.t },
        };
        let how = SWP_SHOWWINDOW | SWP_NOACTIVATE;
        let top = Some(HWND_TOPMOST);
        unsafe { SetWindowPos(hwnd, top, all.l, all.t, all.w(), all.h(), how)? };
        Ok(stage)
    }
    /// The place on the stage for a corner on the screen.
    pub fn spot(&self, r: &Rect) -> (f32, f32) {
        ((r.l - self.origin.x) as f32, (r.t - self.origin.y) as f32)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Shell {
    /// Opens the empty stage. It shows one frame later, so the panel must not go there before.
    pub fn open_stage(&mut self) -> Result<()> {
        self.drop_stage();
        self.stage = Some(Stage::new(&self.g)?);
        Ok(())
    }

    /// Moves the panel and its shadow to the stage, at the same place.
    pub fn go_on_stage(&mut self, at: &Rect) -> Result<()> {
        let Some(s) = &self.stage else { return Ok(()) };
        let (x, y) = s.spot(at);
        s.carrier.SetOffset(v3(x, y))?;
        let q = self.shadow.reach;
        self.root.Children()?.RemoveAll()?;
        self.shade_root.Children()?.RemoveAll()?;
        self.shadow.sprite.SetOffset(v3(-q, -q))?;
        let c = s.carrier.Children()?;
        c.InsertAtTop(&self.shadow.sprite)?;
        c.InsertAtTop(&self.panel)?;
        self.glass.hold_still()
    }

    pub fn drop_stage(&mut self) {
        let _ = unsafe { KillTimer(Some(self.hwnd), T_LEAVE) };
        self.stage = None;
    }
}

/// The way from the thumbnail, for each editor.
pub trait Flight: Window {
    /// Shows the panel at the place and in the size of the thumbnail and sends it here.
    fn take_off(&mut self, from: Option<Rect>, to: Rect) -> Result<()> {
        unsafe {
            // The empty window is there from the start: it takes the keyboard at once.
            let how = SWP_SHOWWINDOW;
            SetWindowPos(self.hwnd, Some(HWND_TOP), to.l, to.t, to.w(), to.h(), how)?;
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.open_stage()?;
        self.follow();
        self.go_on_stage(&to)?;
        let Some(stage) = &self.stage else {
            return Ok(());
        };
        let carrier = &stage.carrier;
        let (x, y) = stage.spot(&to);
        let pic = self.picture().0;
        let (f, start) = match from {
            Some(r) => {
                let f = r.w() as f32 / pic.w();
                let (l, t) = stage.spot(&r);
                (f, v3(l - pic.l * f, t - pic.t * f))
            }
            None => {
                let part = |n: i32| n as f32 * 0.03;
                (0.94, v3(x + part(to.w()), y + part(to.h())))
            }
        };
        carrier.SetScale(v3s(f, f, 1.0))?;
        carrier.SetOffset(start)?;
        if let Some(r) = from {
            self.start_like(&r)?;
        }
        // The picture is there at once. The window around it appears on the way.
        for (v, late, ms) in [
            (&self.glass.root, 0.12, 220),
            (&self.bar.sprite.cast()?, 0.35, 340),
            (&self.shadow.sprite.cast()?, 0.2, 320),
        ] {
            let a = self.g.comp.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrame(0.0, 0.0)?;
            a.InsertKeyFrame(late, 0.0)?;
            a.InsertKeyFrame(1.0, 1.0)?;
            a.SetDuration(time(ms))?;
            v.StartAnimation(h!("Opacity"), &a)?;
        }
        // It starts from rest. A start at full speed is a jump in the first frame.
        let ease = self
            .g
            .comp
            .CreateCubicBezierEasingFunction(v2(0.3, 0.08), v2(0.14, 1.0))?;
        for (what, to) in [(h!("Offset"), v3(x, y)), (h!("Scale"), v3s(1.0, 1.0, 1.0))] {
            let a = self.g.comp.CreateVector3KeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, to, &ease)?;
            a.SetDuration(time(FLIGHT_MS))?;
            carrier.StartAnimation(what, &a)?;
        }
        unsafe { SetTimer(Some(self.hwnd), T_LAND, FLIGHT_MS + 15, None) };
        Ok(())
    }

    /// Puts the picture of the thumbnail over the large one, and lets it go on the way. The
    /// large picture looks rough while it is small.
    fn start_like(&self, r: &Rect) -> Result<()> {
        let Some(s) = &self.stage else { return Ok(()) };
        let (pic, img) = self.picture();
        let (w, h) = (r.w() as f32, r.h() as f32);
        let small = self.g.picture(w, h)?;
        small.draw(|p| p.image(&img, w, h))?;
        small.sprite.SetSize(v2(pic.w(), pic.h()))?;
        small.sprite.SetOffset(v3(pic.l, pic.t))?;
        s.carrier.Children()?.InsertAtTop(&small.sprite)?;
        self.g.fade(&small.sprite.cast()?, 0.0, FLIGHT_MS / 2)
    }

    /// Puts the panel back in its real window. All changes show in the same frame.
    fn land(&mut self) -> Result<()> {
        let _ = unsafe { KillTimer(Some(self.hwnd), T_LAND) };
        let Some(s) = &self.stage else { return Ok(()) };
        if s.carrier.Children()?.Count()? == 0 {
            return Ok(());
        }
        s.carrier.Children()?.RemoveAll()?;
        for v in [
            &self.glass.root,
            &self.bar.sprite.cast()?,
            &self.shadow.sprite.cast::<ContainerVisual>()?,
        ] {
            v.StopAnimation(h!("Opacity"))?;
            v.SetOpacity(1.0)?;
        }
        self.root.Children()?.InsertAtTop(&self.panel)?;
        self.shadow.sprite.SetOffset(v3(0.0, 0.0))?;
        self.shade_root
            .Children()?
            .InsertAtTop(&self.shadow.sprite)?;
        self.glass.wake(&self.g, CALM_MS)?;
        // The stage goes a moment later: Windows can remove it before the panel shows.
        unsafe { SetTimer(Some(self.hwnd), T_LEAVE, 60, None) };
        if !std::mem::replace(&mut self.arrived, true) {
            animate(self.hwnd, true);
            self.landed();
        }
        Ok(())
    }
}

impl<T: Window + ?Sized> Flight for T {}
