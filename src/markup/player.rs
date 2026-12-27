//! Plays a video on a layer of a window, with its sound. The player of Windows does the work,
//! and `frames.rs` shows its frames.

use super::frames::Frames;
use crate::gfx::*;
use crate::msg::*;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Foundation::{TypedEventHandler, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::*;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::*;

/// What MSG_PLAYER says in `wparam`.
pub const OPENED: usize = 0;
pub const FAILED: usize = 1;
pub const SOUGHT: usize = 2;
pub const ENDED: usize = 3;
/// It started or stopped.
pub const TURNED: usize = 4;

/// A jump that takes longer than this does not stop the next one.
const PATIENCE: Duration = Duration::from_millis(700);
/// The player ignores a jump that is shorter than one frame, and still says that it is
/// complete. Then it goes this far away first. Nobody sees that.
const AWAY: i64 = 2_000_000;
/// A little after the start of a frame, so that a rounded number can't show the one before.
const INSIDE: i64 = 5000;

/// How a jump goes to its place.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Direct,
    /// It goes away from the place first.
    Away,
    Back,
}

pub struct Player {
    frames: Arc<Frames>,
    media: MediaPlayer,
    session: MediaPlaybackSession,
    pub sprite: SpriteVisual,
    /// The present place, if the video does not play.
    at: i64,
    pub playing: bool,
    /// It must stop, but it still plays.
    pub stopping: bool,
    way: Way,
    /// The jump that is on its way, and the next one.
    seeking: Option<Instant>,
    next: Option<i64>,
    /// The last place that the player said, and when. It says a new one only now and then.
    clock: Option<(i64, Instant)>,
}

/// The address of a file. Each unusual letter becomes a number.
fn address(file: &Path) -> String {
    let mut s = String::from("file:///");
    for b in file.to_string_lossy().bytes() {
        match b {
            b'\\' => s.push('/'),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b':' | b'/' => {
                s.push(b as char)
            }
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

impl Player {
    /// The window `h` gets MSG_PLAYER.
    pub fn open(g: &Gfx, h: HWND, file: &Path) -> Result<Player> {
        let h = h.0 as isize;
        let tell = move |what: usize| {
            let h = Some(HWND(h as _));
            let _ = unsafe { PostMessageW(h, MSG_PLAYER, WPARAM(what), LPARAM(0)) };
        };
        let media = MediaPlayer::new()?;
        media.SetAutoPlay(false)?;
        // The keys for music belong to the music of the person.
        media.CommandManager()?.SetIsEnabled(false)?;
        media.MediaOpened(&TypedEventHandler::new(move |_, _| {
            tell(OPENED);
            Ok(())
        }))?;
        media.MediaEnded(&TypedEventHandler::new(move |_, _| {
            tell(ENDED);
            Ok(())
        }))?;
        media.MediaFailed(&TypedEventHandler::new(
            move |_, e: Ref<MediaPlayerFailedEventArgs>| {
                if let Some(e) = e.as_ref() {
                    crate::log(&format!(
                        "player: {:?} {:?}",
                        e.Error(),
                        e.ExtendedErrorCode()
                    ));
                }
                tell(FAILED);
                Ok(())
            },
        ))?;
        let session = media.PlaybackSession()?;
        session.SeekCompleted(&TypedEventHandler::new(move |_, _| {
            tell(SOUGHT);
            Ok(())
        }))?;
        session.PlaybackStateChanged(&TypedEventHandler::new(move |_, _| {
            tell(TURNED);
            Ok(())
        }))?;
        media.SetIsVideoFrameServerEnabled(true)?;
        let frames = Arc::new(Frames::new()?);
        let sprite = frames.sprite(g)?;
        let to = frames.clone();
        media.VideoFrameAvailable(&TypedEventHandler::new(move |m: Ref<MediaPlayer>, _| {
            if let Err(e) = to.show(m.ok()?) {
                crate::log(&format!("player: a frame is lost: {e}"));
            }
            Ok(())
        }))?;
        let from = Uri::CreateUri(&HSTRING::from(address(file)))?;
        media.SetSource(&MediaSource::CreateFromUri(&from)?)?;
        Ok(Player {
            frames,
            media,
            session,
            sprite,
            at: 0,
            playing: false,
            stopping: false,
            way: Way::Direct,
            seeking: None,
            next: None,
            clock: None,
        })
    }

    /// The size of the picture that the player makes.
    pub fn sharp(&self, w: f32, h: f32) -> Result<()> {
        let n = |v: f32| v.round().max(1.0) as u32;
        self.frames.resize(n(w), n(h), &self.media)
    }

    /// The time that shows now.
    pub fn now(&mut self) -> i64 {
        if !self.playing {
            return self.at;
        }
        let said = self.said();
        let runs = self.runs();
        let time = |c: &(i64, Instant)| c.0 + c.1.elapsed().as_nanos() as i64 / 100;
        match &self.clock {
            Some(c) if runs && (time(c) - said).abs() < 600_000 => self.at = time(c),
            _ => {
                self.clock = runs.then(|| (said, Instant::now()));
                self.at = said;
            }
        }
        self.at
    }

    /// Shows the frame of this time. Only one jump is on its way; the last one always comes.
    pub fn seek(&mut self, t: i64) {
        self.at = t;
        self.clock = None;
        if self.seeking.is_some_and(|s| s.elapsed() < PATIENCE) {
            self.next = Some(t);
            return;
        }
        self.next = None;
        self.way = Way::Direct;
        self.frames.all();
        self.jump(t);
    }
    fn jump(&mut self, t: i64) {
        self.seeking = Some(Instant::now());
        ok(self.session.SetPosition(windows_time::TimeSpan {
            duration: t + INSIDE,
        }));
    }
    /// The player started or stopped. True if it stands still now, after a pause.
    pub fn turned(&mut self) -> bool {
        if !self.stopping || self.runs() {
            return false;
        }
        self.stopping = false;
        self.seeking = None;
        match self.next.take() {
            Some(t) => self.seek(t),
            None => self.at = self.said(),
        }
        true
    }
    fn said(&self) -> i64 {
        self.session.Position().map_or(self.at, |t| t.duration)
    }
    fn runs(&self) -> bool {
        self.session.PlaybackState() == Ok(MediaPlaybackState::Playing)
    }
    /// Something is still on its way. After some time without an answer, it goes on.
    pub fn waits(&mut self) -> bool {
        let open = self.stopping || self.next.is_some() || self.way != Way::Direct;
        if open && !self.stopping && self.seeking.is_none_or(|s| s.elapsed() > PATIENCE) {
            self.sought();
        }
        open
    }
    /// A jump is complete.
    pub fn sought(&mut self) {
        if self.stopping {
            return;
        }
        self.seeking = None;
        if let Some(t) = self.next.take() {
            return self.seek(t);
        }
        if self.playing {
            return;
        }
        let there = self.said() == self.at + INSIDE;
        match self.way {
            Way::Direct if !there => {
                self.way = Way::Away;
                self.frames.only(self.at + INSIDE);
                let back = self.at >= AWAY;
                self.jump(self.at + if back { -AWAY } else { AWAY });
            }
            Way::Direct => {}
            Way::Away => {
                self.way = Way::Back;
                self.jump(self.at);
            }
            Way::Back => {
                self.way = Way::Direct;
                self.frames.all();
            }
        }
    }
    /// The file is open: a jump before that had no effect.
    pub fn opened(&mut self) {
        self.seeking = None;
        self.seek(self.next.unwrap_or(self.at));
    }

    pub fn play(&mut self) {
        self.playing = true;
        self.stopping = false;
        let away = self.way != Way::Direct;
        let to = self.next.take().or(away.then_some(self.at));
        if let Some(t) = to {
            self.seeking = None;
            self.seek(t);
        }
        self.clock = None;
        ok(self.media.Play());
    }
    pub fn pause(&mut self) {
        if self.playing {
            self.at = self.said();
            self.playing = false;
            ok(self.media.Pause());
            if self.runs() {
                // The next jump must wait for this.
                self.stopping = true;
                self.seeking = Some(Instant::now());
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // The file is free after this.
        let _ = self.media.Close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_of_a_file() {
        let a = address(Path::new(r"C:\Añ 1\50% #2.mp4"));
        assert_eq!(a, "file:///C:/A%C3%B1%201/50%25%20%232.mp4");
    }
}
