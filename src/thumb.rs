//! The floating thumbnail in the corner.

use crate::capture::{self, Screen};
use crate::geom::{Pt, Rect, corner, thumb_size};
use crate::gfx::*;
use crate::markup::parts::solid;
use crate::markup::{icons, p};
use crate::record::plan::time_text;
use crate::worker::Shot;

use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use windows_numerics::Vector3;
use windows_time::TimeSpan;

const MARGIN: f32 = 18.0;
/// The white frame around the picture.
const FRAME: f32 = 4.0;
/// The card of a very small picture.
const LEAST: (f32, f32) = (44.0, 36.0);
const LIFTED: f32 = 0.85;
pub const STAY_MS: u32 = 5000;
pub const LEAVE_MS: u32 = 240;
/// The card below the picture that flies to the editor.
pub const HAND_OVER_MS: u32 = 110;
/// The step aside for a notification.
const ASIDE_MS: u32 = 220;

pub struct Thumb {
    pub hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    card: ContainerVisual,
    /// None after the picture went to its place; the window then only slides away.
    pub shot: Option<Shot>,
    pub size: (f32, f32),
    /// The picture on the card: left, top, width, height.
    inner: (f32, f32, f32, f32),
    pad: f32,
    pub scale: f32,
    pub screen: Screen,
    /// Where the window rests now.
    home: Pt,
    /// Where the window would be if it followed the card.
    now: Pt,
    /// The card is in the sky.
    up: bool,
    pub lifted: bool,
    pub press: Option<Pt>,
    pub swipe: bool,
    pub hover: bool,
}

/// A clear window over all displays that lets every click through. The card is in it
/// during a drag and on its way back, so the graphics card can move it alone and no
/// window must follow.
pub struct Sky {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    origin: Pt,
}

impl Sky {
    pub fn new(g: &Gfx, hwnd: HWND) -> Result<Sky> {
        let (target, root) = g.attach(hwnd)?;
        Ok(Sky {
            hwnd,
            _target: target,
            root,
            origin: Pt::default(),
        })
    }
    /// It is there as long as a card is: a window that must first appear comes one frame
    /// too late, and the card would blink.
    pub fn show(&mut self) -> Result<()> {
        let all = capture::desktop_bounds();
        self.origin = Pt { x: all.l, y: all.t };
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                all.l,
                all.t,
                all.w(),
                all.h(),
                flags,
            )
        }
    }
    pub fn hide(&self) {
        let _ = self.root.Children().and_then(|c| c.RemoveAll());
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }
}

/// The marks of a video: a play sign, and its length if there is room.
fn film_sign(pen: &Pen, seconds: u64, k: f32, w: f32, h: f32) -> Result<()> {
    let r = (h * 0.2).clamp(9.0 * k, 17.0 * k);
    pen.disc(w / 2.0, h / 2.0, r, [0.0, 0.0, 0.0, 0.62])?;
    let size = r * 1.7 / k;
    let at = p(w / 2.0 / k - size / 2.0, h / 2.0 / k - size / 2.0);
    solid(pen, icons::PLAY, at, size, k, [1.0; 4], size * 0.09)?;
    let (text, size) = (time_text(seconds), 11.0 * k);
    let (tw, th) = (pen.text_width(&text, size)? + 10.0 * k, 17.0 * k);
    if w > tw + 16.0 * k && h > 2.0 * (r + th) + 14.0 * k {
        let edge = (FRAME + 5.0) * k;
        let (x, y) = (w - edge - tw, h - edge - th);
        pen.fill(x, y, tw, th, 4.0 * k, [0.0, 0.0, 0.0, 0.62])?;
        pen.text(&text, x, y, tw, th, size, true, [1.0; 4])?;
    }
    Ok(())
}

impl Thumb {
    /// `slide` brings the card in from the edge; without it, the card is just there.
    pub fn new(g: &Gfx, hwnd: HWND, shot: Shot, s: &Screen, slide: bool) -> Result<Thumb> {
        let k = s.scale;
        let (pw, ph) = thumb_size(shot.img.w, shot.img.h, k);
        // The picture lies on a white card, which is its frame. The clear
        // parts of a window picture show the card, below the shadow of that window.
        let f = (FRAME * k).round();
        let (w, h) = (
            (pw + 2.0 * f).max(LEAST.0 * k).round(),
            (ph + 2.0 * f).max(LEAST.1 * k).round(),
        );
        let inner = (((w - pw) / 2.0).round(), ((h - ph) / 2.0).round(), pw, ph);
        let pad = (MARGIN * k).round();
        let (target, root) = g.attach(hwnd)?;
        let card = g.comp.CreateContainerVisual()?;
        card.SetSize(v2(w, h))?;
        let base = g.picture(w, h)?;
        base.draw(|p| p.fill(0.0, 0.0, w, h, 5.0 * k, [1.0; 4]))?;
        let drop = g.comp.CreateDropShadow()?;
        drop.SetBlurRadius(14.0 * k)?;
        drop.SetOffset(v3(0.0, 3.0 * k))?;
        drop.SetOpacity(0.38)?;
        drop.SetMask(&base.brush)?;
        base.sprite.SetShadow(&drop)?;
        card.Children()?.InsertAtTop(&base.sprite)?;
        let pic = g.picture(pw, ph)?;
        pic.draw(|p| p.image(&shot.img, pw, ph))?;
        pic.sprite.SetOffset(v3(inner.0, inner.1))?;
        card.Children()?.InsertAtTop(&pic.sprite)?;
        if let Some(seconds) = shot.film {
            let sign = g.picture(w, h)?;
            sign.draw(|p| film_sign(p, seconds, k, w, h))?;
            card.Children()?.InsertAtTop(&sign.sprite)?;
        }
        root.Children()?.InsertAtTop(&card)?;
        let (ww, wh) = ((w + 2.0 * pad) as i32, (h + 2.0 * pad) as i32);
        let home = corner(s.work, ww, wh, &capture::notifications(&s.work));
        let t = Thumb {
            hwnd,
            _target: target,
            card,
            shot: Some(shot),
            size: (w, h),
            inner,
            pad,
            scale: k,
            screen: *s,
            home,
            now: home,
            lifted: false,
            up: false,
            root,
            press: None,
            swipe: false,
            hover: false,
        };
        t.card
            .SetOffset(v3(if slide { w + 2.0 * pad } else { pad }, pad))?;
        // The window ends at the screen edge, so the card can slide out past it.
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                home.x,
                home.y,
                ww,
                wh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
        }
        if slide {
            t.settle(g)?;
        }
        Ok(t)
    }

    fn slide(&self, g: &Gfx, x: f32, ms: u32, ease: (f32, f32, f32, f32)) -> Result<()> {
        let a = g.comp.CreateVector3KeyFrameAnimation()?;
        let e = g
            .comp
            .CreateCubicBezierEasingFunction(v2(ease.0, ease.1), v2(ease.2, ease.3))?;
        a.InsertKeyFrameWithEasingFunction(1.0, v3(x, self.pad), &e)?;
        a.SetDuration(TimeSpan {
            duration: ms as i64 * 10_000,
        })?;
        self.card.StartAnimation(h!("Offset"), &a)
    }
    /// Slides the card to its place.
    pub fn settle(&self, g: &Gfx) -> Result<()> {
        self.card.SetOpacity(1.0)?;
        self.slide(g, self.pad, 340, (0.16, 1.0, 0.3, 1.0))
    }
    pub fn leave(&self, g: &Gfx) -> Result<()> {
        self.slide(
            g,
            self.size.0 + 3.0 * self.pad,
            LEAVE_MS - 20,
            (0.4, 0.0, 0.9, 0.6),
        )
    }
    /// The editor takes the picture; the white card fades away below it.
    pub fn hand_over(&self, g: &Gfx) -> Result<()> {
        g.fade(&self.card, 0.0, HAND_OVER_MS - 20)
    }
    pub fn follow(&self, dx: i32) -> Result<()> {
        self.card.StopAnimation(h!("Offset"))?;
        self.card
            .SetOffset(v3(self.pad + dx.max(0) as f32, self.pad))
    }
    /// Moves the card from its small window to the sky, at the same place.
    fn rise(&mut self, sky: &mut Sky) -> Result<()> {
        if !self.up {
            sky.show()?;
            self.card.StopAnimation(h!("Offset"))?;
            self.root.Children()?.Remove(&self.card)?;
            self.up = true;
            self.place(sky, self.home, 1.0)?;
            sky.root.Children()?.InsertAtTop(&self.card)?;
        }
        Ok(())
    }
    /// Puts the card back in its small window. Both changes show in the same frame.
    pub fn land(&mut self, sky: &Sky) -> Result<()> {
        if self.up {
            for name in [h!("Offset"), h!("Scale"), h!("Opacity")] {
                self.card.StopAnimation(name)?;
            }
            sky.root.Children()?.Remove(&self.card)?;
            self.card.SetScale(v3s(1.0, 1.0, 1.0))?;
            self.card.SetOffset(v3(self.pad, self.pad))?;
            self.card.SetOpacity(1.0)?;
            self.root.Children()?.InsertAtTop(&self.card)?;
            self.up = false;
        }
        if self.lifted {
            self.lifted = false;
            self.pass_clicks(false)?;
        }
        Ok(())
    }
    /// Lifts the card for a drag: clicks and drops go through it to the app below.
    pub fn lift(&mut self, sky: &mut Sky) -> Result<()> {
        self.lifted = true;
        self.pass_clicks(true)?;
        self.rise(sky)?;
        self.card.SetOpacity(LIFTED)
    }
    fn pass_clicks(&self, on: bool) -> Result<()> {
        let bits = (WS_EX_TRANSPARENT | WS_EX_LAYERED).0 as isize;
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                self.hwnd,
                GWL_EXSTYLE,
                if on { ex | bits } else { ex & !bits },
            );
            if on {
                SetLayeredWindowAttributes(self.hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            }
        }
        Ok(())
    }
    /// The place in the sky for a card whose window would be at `at`.
    fn spot(&self, sky: &Sky, at: Pt, f: f32) -> Vector3 {
        v3(
            (at.x - sky.origin.x) as f32 + self.pad * f,
            (at.y - sky.origin.y) as f32 + self.pad * f,
        )
    }
    fn place(&mut self, sky: &Sky, at: Pt, f: f32) -> Result<()> {
        self.now = at;
        self.card.SetScale(v3s(f, f, 1.0))?;
        self.card.SetOffset(self.spot(sky, at, f))
    }
    /// Keeps the card under the pointer during a drag. On a display with another
    /// scale it changes its size, so it always looks equally large.
    pub fn follow_pointer(&mut self, sky: &Sky, p: Pt) -> Result<()> {
        let hold = self.press.unwrap_or_default();
        let f = capture::screen_at(p).scale / self.scale;
        let at = |n: i32| (n as f32 * f).round() as i32;
        self.place(
            sky,
            Pt {
                x: p.x - at(hold.x),
                y: p.y - at(hold.y),
            },
            f,
        )
    }
    /// Sends the card from here to the corner after a drag. Returns the time it needs.
    pub fn go_home(&mut self, g: &Gfx, sky: &Sky) -> Result<u32> {
        let far = ((self.now.x - self.home.x) as f32).hypot((self.now.y - self.home.y) as f32);
        self.fly(g, sky, 360 + (far * 0.07).min(140.0) as u32)
    }
    fn fly(&mut self, g: &Gfx, sky: &Sky, ms: u32) -> Result<u32> {
        // A soft start, because the card is at rest, and a long soft end.
        let e = g
            .comp
            .CreateCubicBezierEasingFunction(v2(0.3, 0.05), v2(0.2, 1.0))?;
        let time = TimeSpan {
            duration: ms as i64 * 10_000,
        };
        let v = |to: Vector3| -> Result<Vector3KeyFrameAnimation> {
            let a = g.comp.CreateVector3KeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, to, &e)?;
            a.SetDuration(time)?;
            Ok(a)
        };
        let o = g.comp.CreateScalarKeyFrameAnimation()?;
        o.InsertKeyFrameWithEasingFunction(1.0, 1.0, &e)?;
        o.SetDuration(time)?;
        self.card
            .StartAnimation(h!("Offset"), &v(self.spot(sky, self.home, 1.0))?)?;
        self.card
            .StartAnimation(h!("Scale"), &v(v3s(1.0, 1.0, 1.0))?)?;
        self.card.StartAnimation(h!("Opacity"), &o)?;
        self.now = self.home;
        Ok(ms)
    }
    /// The place of the picture on the screen.
    pub fn picture_rect(&self) -> Rect {
        let (x, y, w, h) = self.inner;
        let l = self.home.x + (self.pad + x) as i32;
        let t = self.home.y + (self.pad + y) as i32;
        Rect::new(l, t, l + w as i32, t + h as i32)
    }
    pub fn busy(&self) -> bool {
        self.press.is_some() || self.lifted
    }
    /// Steps aside for a notification, and returns after it. Returns the time it needs.
    pub fn avoid(&mut self, g: &Gfx, sky: &mut Sky) -> Result<Option<u32>> {
        let side = |n: f32| (n + 2.0 * self.pad) as i32;
        let work = self.screen.work;
        let notes = capture::notifications(&work);
        let to = corner(work, side(self.size.0), side(self.size.1), &notes);
        // It does not move away from below the pointer without a reason.
        if to == self.home || (notes.is_empty() && self.hover) {
            return Ok(None);
        }
        self.rise(sky)?;
        self.home = to;
        let flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER;
        unsafe { SetWindowPos(self.hwnd, None, to.x, to.y, 0, 0, flags)? };
        self.fly(g, sky, ASIDE_MS).map(Some)
    }
    /// Is the point (in window pixels) on the card?
    pub fn on_card(&self, p: Pt) -> bool {
        let q = self.pad as i32;
        Rect::new(q, q, q + self.size.0 as i32, q + self.size.1 as i32).has(p)
    }
}
