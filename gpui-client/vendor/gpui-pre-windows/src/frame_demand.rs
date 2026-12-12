// Added for the FAForever native client: frames on demand. Not part of
// upstream GPUI.
//
// Upstream, the vsync thread invalidates every window on every vsync, so an
// idle window still wakes the main thread 60 to 240 times a second to find
// that nothing changed. Here a window asks for frames through GPUI's frame
// waker (the same hook the macOS platform pauses its display link with), and
// the vsync thread sleeps while no visible window wants one.

use std::{
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// Whether a window wants frames. Shared by the window (main thread) and the
/// vsync thread.
pub(crate) struct FrameDemand {
    /// The vsync thread invalidates the window while this is set.
    wanted: AtomicBool,
    /// GPUI asked for a frame since the current frame began.
    woken: AtomicBool,
    /// The current frame drew or presented.
    drew: AtomicBool,
}

impl FrameDemand {
    pub(crate) fn new() -> Self {
        Self {
            wanted: AtomicBool::new(true),
            woken: AtomicBool::new(false),
            drew: AtomicBool::new(false),
        }
    }

    /// GPUI wants another frame: keep or start invalidating the window.
    pub(crate) fn wake(&self) {
        self.woken.store(true, Ordering::Release);
        self.wanted.store(true, Ordering::Release);
        // Also when it already wanted frames: the window may have been
        // minimized, and the vsync thread asleep, since it asked.
        wake_vsync();
    }

    pub(crate) fn is_wanted(&self) -> bool {
        self.wanted.load(Ordering::Acquire)
    }

    pub(crate) fn begin_frame(&self) {
        self.woken.store(false, Ordering::Release);
        self.drew.store(false, Ordering::Release);
    }

    pub(crate) fn mark_drawn(&self) {
        self.drew.store(true, Ordering::Release);
    }

    /// Ends a frame; the window stops asking for frames when this one neither
    /// drew nor asked for another, as macOS pauses its display link. Frames
    /// and wakes both run on the main thread, so they cannot interleave.
    pub(crate) fn end_frame(&self) {
        if !self.drew.load(Ordering::Acquire) && !self.woken.load(Ordering::Acquire) {
            self.wanted.store(false, Ordering::Release);
        }
    }
}

/// How long the vsync thread sleeps at most while no shown window wants a
/// frame, so it still notices a device loss or a window shown without a
/// message.
pub(crate) const IDLE_CHECK: Duration = Duration::from_millis(250);

/// Every shown window is invalidated this often even without a request, so a
/// change that asked for no frame shows within a second.
pub(crate) const REFRESH: Duration = Duration::from_secs(1);

static VSYNC_WAKE: Mutex<bool> = Mutex::new(false);
static VSYNC_WAKE_SIGNAL: Condvar = Condvar::new();

fn wake_vsync() {
    if let Ok(mut woken) = VSYNC_WAKE.lock() {
        *woken = true;
        VSYNC_WAKE_SIGNAL.notify_all();
    }
}

/// Blocks the vsync thread until a window wants a frame, or `timeout`.
pub(crate) fn wait_for_demand(timeout: Duration) {
    let Ok(mut woken) = VSYNC_WAKE.lock() else {
        std::thread::sleep(timeout);
        return;
    };
    if !*woken {
        woken = match VSYNC_WAKE_SIGNAL.wait_timeout(woken, timeout) {
            Ok((woken, _)) => woken,
            Err(_) => return,
        };
    }
    *woken = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_idle_frame_stops_the_demand_and_a_wake_restarts_it() {
        let demand = FrameDemand::new();
        assert!(demand.is_wanted());

        demand.begin_frame();
        demand.mark_drawn();
        demand.end_frame();
        assert!(
            demand.is_wanted(),
            "a frame that drew asks for the next one"
        );

        demand.begin_frame();
        demand.end_frame();
        assert!(!demand.is_wanted(), "an idle frame stops the demand");

        demand.wake();
        assert!(demand.is_wanted());

        demand.begin_frame();
        demand.wake();
        demand.end_frame();
        assert!(demand.is_wanted(), "a wake during a frame keeps the demand");
    }
}
