//! The question of Windows about the line around captures, and our card that points to "Yes".
//!
//! Windows asks only in the version from the Store. The card is only a help: the mouse goes
//! through it, and the person gives the answer.

use crate::capture;
use crate::geom::{Rect, pt};
use crate::gfx::*;
use crate::log;
use crate::markup::Shade;
use crate::msg::MSG_ASK;
use crate::system::from_store;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;
use windows::Graphics::Capture::{GraphicsCaptureAccess, GraphicsCaptureAccessKind};
use windows::Security::Authorization::AppCapabilityAccess::{
    AppCapability, AppCapabilityAccessStatus,
};
use windows::UI::Composition::AnimationIterationBehavior;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const TITLE: &str = "Click “Yes”";
const WHY: &str = "It lets you record without a border around the screen.";

/// True if Windows did not ask yet, and will ask at the next request.
pub fn needed() -> bool {
    from_store()
        && AppCapability::Create(h!("graphicsCaptureWithoutBorder"))
            .and_then(|c| c.CheckAccess())
            .is_ok_and(|s| s == AppCapabilityAccessStatus::UserPromptRequired)
}

/// Lets a Store app capture without the line of Windows around the window or display.
/// Windows asks the user one time, and remembers the answer. Other programs need no
/// permission. While the question is open, `main` gets its place.
pub fn for_captures(main: HWND) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if !from_store() || BUSY.swap(true, SeqCst) {
        return;
    }
    let main = main.0 as isize;
    std::thread::spawn(move || {
        match wait(HWND(main as _)) {
            Ok(AppCapabilityAccessStatus::Allowed) => {}
            r => log(&format!("capture without a line: {r:?}")),
        }
        BUSY.store(false, SeqCst);
    });
}

fn wait(main: HWND) -> Result<AppCapabilityAccessStatus> {
    let answer = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)?;
    let mut shown = None;
    // 0 means that there is no answer yet.
    while answer.Status()?.0 == 0 {
        let now = question();
        if now != shown {
            tell(main, now);
            shown = now;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    if shown.is_some() {
        tell(main, None);
    }
    answer.join()
}

fn tell(main: HWND, at: Option<Rect>) {
    let b = Box::into_raw(Box::new(at));
    if unsafe { PostMessageW(Some(main), MSG_ASK, WPARAM(0), LPARAM(b as isize)) }.is_err() {
        drop(unsafe { Box::from_raw(b) });
    }
}

/// The window of the question. In each language, its title has the name of the app.
fn question() -> Option<Rect> {
    let mut last = None;
    loop {
        let h = unsafe { FindWindowExW(None, last, w!("Shell_SystemDialog"), None) }.ok()?;
        let mut name = [0u16; 300];
        let n = unsafe { GetWindowTextW(h, &mut name) } as usize;
        let ours = String::from_utf16_lossy(&name[..n]).contains("Cornershot");
        if ours && unsafe { IsWindowVisible(h) }.as_bool() {
            let mut r = RECT::default();
            unsafe { GetWindowRect(h, &mut r) }.ok()?;
            let r = Rect::new(r.left, r.top, r.right, r.bottom);
            return (!r.empty()).then_some(r);
        }
        last = Some(h);
    }
}

/// True for a Windows in Arabic or Hebrew, where the first button is at the right.
fn from_right() -> bool {
    let mut v = [0u16; 4];
    let n = unsafe {
        let lang = GetUserDefaultUILanguage() as u32;
        GetLocaleInfoW(lang, LOCALE_IREADINGLAYOUT, Some(&mut v))
    };
    n > 0 && v[0] == b'1' as u16
}

/// The space for the arrow between the question and the card, in points.
const ARROW: f32 = 58.0;
/// The width of the arrow head, in points.
const HEAD: f32 = 28.0;
/// How far the arrow moves, in points.
const NUDGE: f32 = 6.0;
const PAD: f32 = 18.0;

/// The middle of "Yes" across the question. The two buttons have the same width.
fn yes(q: &Rect, k: f32, from_right: bool) -> f32 {
    // The space at the sides of the buttons, and between them.
    let (side, gap) = (20.0 * k, 7.0 * k);
    let button = (q.w() as f32 - 2.0 * side - gap) / 2.0;
    let x = side + button / 2.0;
    if from_right { q.w() as f32 - x } else { x }
}

/// The card below the question.
pub struct Card {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    _pics: [Picture; 2],
    _shade: Shade,
}

impl Card {
    /// `hwnd` must let the mouse through.
    pub fn open(g: &Gfx, hwnd: HWND, q: Rect) -> Result<Card> {
        let made = Self::make(g, hwnd, q);
        if made.is_err() {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
        made
    }

    fn make(g: &Gfx, hwnd: HWND, q: Rect) -> Result<Card> {
        let k = capture::screen_at(pt(q.mid().x, q.mid().y)).scale;
        let (w, arrow, round) = (q.w() as f32, (ARROW * k).round(), 8.0 * k);
        let shade = Shade::new(g, round, k, true)?;
        // Around the card, for its shadow.
        let room = shade.reach;
        let wide = w - 2.0 * PAD * k;
        let title = block(&g.dwrite, TITLE, wide, 18.0 * k, true)?;
        let why = block(&g.dwrite, WHY, wide, 14.0 * k, false)?;
        let below = 14.0 * k + block_height(&title)? + 3.0 * k;
        let high = (below + block_height(&why)? + 16.0 * k).ceil();

        // Windows puts a dark layer over all apps, and also over this card. So the card is
        // light in each theme, and the arrow is white with a dark edge.
        let (target, root) = g.attach(hwnd)?;
        shade.size(w, high)?;
        shade.sprite.SetOffset(v3(0.0, arrow - room))?;
        let card = g.picture(w, high)?;
        card.draw(|p| {
            p.fill(0.0, 0.0, w, high, round, [1.0; 4])?;
            let ink = p.ink([0.0, 0.0, 0.0, 1.0])?;
            for (l, y) in [(&title, 14.0 * k), (&why, below)] {
                let at = v2(PAD * k, y);
                unsafe { p.ctx.DrawTextLayout(at, l, &ink, Default::default()) };
            }
            Ok(())
        })?;
        card.sprite.SetOffset(v3(room, arrow))?;

        let head = g.picture((HEAD + 8.0) * k, arrow)?;
        head.draw(|p| {
            let (mid, top) = ((HEAD / 2.0 + 4.0) * k, 5.0 * k);
            let (side, down) = (HEAD / 2.0 * k, top + HEAD / 2.0 * k);
            let end = arrow - (NUDGE + 6.0) * k;
            for (line, ink) in [(8.5, [0.0, 0.0, 0.0, 0.55]), (5.5, [1.0; 4])] {
                for to in [(mid, end), (mid - side, down), (mid + side, down)] {
                    p.line((mid, top), to, line * k, ink)?;
                    for (x, y) in [(mid, top), to] {
                        p.disc(x, y, line * k / 2.0, ink)?;
                    }
                }
            }
            Ok(())
        })?;
        let x = room + yes(&q, k, from_right()) - (HEAD / 2.0 + 4.0) * k;
        let rest = v3(x.round(), (NUDGE * k).round());
        head.sprite.SetOffset(rest)?;

        let all = root.Children()?;
        all.InsertAtTop(&shade.sprite)?;
        all.InsertAtTop(&card.sprite)?;
        all.InsertAtTop(&head.sprite)?;
        unsafe {
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let (w, h) = (w + 2.0 * room, arrow + high + room);
            let l = q.l - room as i32;
            SetWindowPos(hwnd, Some(HWND_TOPMOST), l, q.b, w as i32, h as i32, how)?;
        }
        root.SetOpacity(0.0)?;
        g.fade(&root, 1.0, 200)?;
        // The arrow taps three times, and then it rests.
        let a = g.comp.CreateVector3KeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, rest)?;
        a.InsertKeyFrameWithEasingFunction(0.45, v3(x.round(), 0.0), &g.ease()?)?;
        a.InsertKeyFrameWithEasingFunction(1.0, rest, &g.ease()?)?;
        a.SetDuration(time(1000))?;
        a.SetDelayTime(time(300))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Count)?;
        a.SetIterationCount(3)?;
        head.sprite.StartAnimation(h!("Offset"), &a)?;
        Ok(Card {
            hwnd,
            _target: target,
            _pics: [card, head],
            _shade: shade,
        })
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_points_to_the_first_button() {
        // Measured at 150 %: the question is 648 wide, and "Yes" goes from 31 to 319.
        let q = Rect::new(756, 551, 1404, 828);
        assert!((yes(&q, 1.5, false) - 175.0).abs() < 3.0);
        assert!((yes(&q, 1.5, true) - 473.0).abs() < 3.0);
    }
}
