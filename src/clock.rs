//! Time on the display's own beat, and priority for the parts that a person feels.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posts `msg` one time for each frame of the fastest display, until it is dropped.
/// A Windows timer stops at 64 times per second, whatever the display can do.
pub struct Clock {
    stop: Arc<AtomicBool>,
    waiting: Arc<AtomicBool>,
}

impl Clock {
    pub fn start(target: HWND, msg: u32) -> Clock {
        let clock = Clock {
            stop: Arc::default(),
            waiting: Arc::default(),
        };
        let (stop, waiting) = (clock.stop.clone(), clock.waiting.clone());
        let target = target.0 as isize;
        std::thread::spawn(move || {
            urgent();
            while !stop.load(SeqCst) {
                let t = std::time::Instant::now();
                unsafe { DCompositionWaitForCompositorClock(None, 100) };
                if t.elapsed().as_micros() < 500 {
                    // No display is on: do not run in circles.
                    std::thread::sleep(std::time::Duration::from_millis(4));
                }
                // Late messages must not pile up; one that waits is enough.
                if !waiting.swap(true, SeqCst) {
                    let h = HWND(target as _);
                    if unsafe { PostMessageW(Some(h), msg, WPARAM(0), LPARAM(0)) }.is_err() {
                        return;
                    }
                }
            }
        });
        clock
    }
    /// Call this for each message, before its work.
    pub fn seen(&self) {
        self.waiting.store(false, SeqCst);
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
    }
}

/// For a thread that works for a moment and then waits, like the interface and the
/// keyboard hook: it runs before other programs, also when they use every core.
pub fn urgent() {
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
}

pub fn normal() {
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_NORMAL) };
}

/// Windows slows down programs without a visible window. We need the full speed in the
/// moment of a shortcut.
pub fn full_speed() {
    let s = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    let _ = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &s as *const _ as _,
            size_of_val(&s) as u32,
        )
    };
}
