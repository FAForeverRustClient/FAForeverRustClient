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

    pub(crate) fn record_draw_time(&self, hwnd: isize, elapsed: Duration) {
        if self.drew.load(Ordering::Acquire) {
            let label = MAIN_SCREEN.with(|screen| {
                let (window, label) = screen.get();
                (hwnd == window).then_some(label)
            });
            RECENT.with_borrow_mut(|samples| {
                if samples.len() == SAMPLE_LIMIT {
                    samples.pop_front();
                }
                samples.push_back((label, elapsed));
            });
            DRAW_TIMES.with(|times| {
                let (count, total, slow) = times.get();
                times.set((
                    count + 1,
                    total + elapsed,
                    slow + u64::from(elapsed > Duration::from_millis(16)),
                ));
            });
        }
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

/// How long the vsync thread sleeps at most while a shown window is idle, so
/// it still notices a device loss.
pub(crate) const IDLE_CHECK: Duration = Duration::from_secs(2);

/// How long the vsync thread sleeps while every window is hidden or minimized.
/// Restoring or showing a window wakes it immediately via `wake_vsync`.
pub(crate) const HIDDEN_IDLE_CHECK: Duration = Duration::from_secs(10);

/// Every shown window is invalidated this often even without a request, as a
/// slow safety net for any change that asked for no frame.
pub(crate) const REFRESH: Duration = Duration::from_secs(10);

static VSYNC_WAKE: Mutex<bool> = Mutex::new(false);
static VSYNC_WAKE_SIGNAL: Condvar = Condvar::new();

pub(crate) fn wake_vsync() {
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

// FAForever native client. All windows draw on the same UI thread.
const SAMPLE_LIMIT: usize = 2048;
type Sample = (Option<&'static str>, Duration);
/// Associate future draws with a static screen key for the main window only.
pub fn set_main_screen(hwnd: isize, label: &'static str) {
    MAIN_SCREEN.with(|screen| screen.set((hwnd, label)));
}

/// A bounded snapshot, including unlabelled secondary windows.
pub fn recent_frames() -> Vec<Sample> {
    RECENT.with_borrow(|samples| samples.iter().copied().collect())
}

thread_local! {
    static MAIN_SCREEN: std::cell::Cell<(isize, &'static str)> = const { std::cell::Cell::new((0, "")) };
    static RECENT: std::cell::RefCell<std::collections::VecDeque<Sample>> =
        std::cell::RefCell::new(std::collections::VecDeque::with_capacity(SAMPLE_LIMIT));
    static DRAW_TIMES: std::cell::Cell<(u64, Duration, u64)> =
        const { std::cell::Cell::new((0, Duration::ZERO, 0)) };
}

/// Drawn frame count, cumulative callback time and frames exceeding 16 ms.
pub fn frame_statistics() -> (u64, Duration, u64) {
    DRAW_TIMES.with(std::cell::Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timings_count_drawn_frames_and_skip_idle_ticks() {
        let demand = FrameDemand::new();
        let (count, time, slow) = frame_statistics();
        demand.begin_frame();
        demand.record_draw_time(1, Duration::from_millis(50));
        demand.end_frame();
        demand.begin_frame();
        demand.mark_drawn();
        demand.record_draw_time(1, Duration::from_millis(20));
        demand.end_frame();
        assert_eq!(
            frame_statistics(),
            (count + 1, time + Duration::from_millis(20), slow + 1)
        );
    }

    #[test]
    fn recent_samples_drop_oldest_and_distinguish_secondary_windows() {
        let demand = FrameDemand::new();
        set_main_screen(3, "play");
        demand.mark_drawn();
        for _ in 0..SAMPLE_LIMIT {
            demand.record_draw_time(3, Duration::ZERO);
        }
        demand.record_draw_time(4, Duration::from_millis(20));
        set_main_screen(3, "chat");
        demand.record_draw_time(3, Duration::from_millis(5));
        let samples = recent_frames();
        assert_eq!(samples.len(), SAMPLE_LIMIT);
        assert_eq!(samples[0].0, Some("play"));
        assert_eq!(samples[SAMPLE_LIMIT - 2].0, None);
        assert_eq!(samples[SAMPLE_LIMIT - 1].0, Some("chat"));
    }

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
