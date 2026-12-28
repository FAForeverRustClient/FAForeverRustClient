//! The client's processor time, memory and image cache in the client log.
//!
//! Settings, Diagnostics, Performance shows the same figures, but only while
//! the client still reacts and somebody looks. A report about a client that
//! took 8 GB usually comes after a restart, so the log has to hold them.
//!
//! A thread of its own takes a sample every minute, because a window thread
//! that is stuck in a loop could not report itself. It asks that thread for
//! the figures only it has, and logs when no answer comes. One line in ten
//! minutes is enough while all is well; growth and load are logged at once.
//! The first minute is sampled every few seconds: loading the tabs and their
//! pictures is the most work the client does, and it is over soon.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui_kit::App;
use windows::Win32::{
    Foundation::FILETIME,
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
};

const SAMPLE_EVERY: Duration = Duration::from_secs(60);
const STARTUP_SAMPLE_EVERY: Duration = Duration::from_secs(5);
/// How many samples the startup pace covers: one minute.
const STARTUP_SAMPLES: u32 = 12;
/// Samples between two lines while nothing stands out.
const QUIET_SAMPLES: u32 = 10;
/// How long the window thread may take to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);
/// Processor cores kept busy over a whole sample. A redraw loop or a stuck
/// thread takes about one, normal use far less.
const BUSY_CORES: f64 = 0.8;
/// Growth of the committed memory since the last line.
const GROWTH_BYTES: usize = 512 * 1024 * 1024;

const MIB: usize = 1024 * 1024;

/// What Windows counts for this process. `None` where it did not answer.
#[derive(Clone, Copy, Default)]
pub struct ProcessSample {
    /// Kernel and user time of all threads, in units of 100 ns.
    pub(crate) cpu_ticks: Option<u64>,
    /// Memory resident now, which shrinks when Windows takes pages back.
    pub working_set: Option<usize>,
    /// Memory allocated, resident or not: what a leak shows up in.
    committed: Option<usize>,
    /// The most memory allocated at any moment so far, also between samples.
    peak: Option<usize>,
}

impl ProcessSample {
    pub fn take() -> Self {
        let ticks = |value: FILETIME| {
            (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
        };
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        let size = std::mem::size_of_val(&memory) as u32;
        // SAFETY: the pseudo handle refers to this process. All output pointers
        // are writable for the requested structure sizes and live across the calls.
        unsafe {
            let process = GetCurrentProcess();
            let cpu_ticks = GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user)
                .ok()
                .map(|_| ticks(kernel) + ticks(user));
            let known = K32GetProcessMemoryInfo(process, &mut memory, size).as_bool();
            Self {
                cpu_ticks,
                working_set: known.then_some(memory.WorkingSetSize),
                committed: known.then_some(memory.PagefileUsage),
                peak: known.then_some(memory.PeakPagefileUsage),
            }
        }
    }

    /// Processor cores kept busy between `earlier` and this sample.
    pub fn cores_since(&self, earlier: &Self, elapsed: Duration) -> Option<f64> {
        let used = self.cpu_ticks?.checked_sub(earlier.cpu_ticks?)?;
        let seconds = elapsed.as_secs_f64();
        (seconds > 0.0).then_some(used as f64 / 10_000_000.0 / seconds)
    }
}

/// The share of the whole processor that Task Manager shows for `cores`.
pub fn percent_of_machine(cores: f64) -> Option<f64> {
    let available = std::thread::available_parallelism().ok()?.get();
    Some(100.0 * cores / available as f64)
}

/// The figures only the window thread can read.
struct WindowSample {
    screen: &'static str,
    draws: u64,
    image_bytes: usize,
    /// Pictures decoded since the start.
    decoded: u64,
}

impl WindowSample {
    fn take(cx: &App) -> Self {
        Self {
            screen: gpui_windows::recent_frames()
                .iter()
                .rev()
                .find_map(|(screen, _)| *screen)
                .unwrap_or("-"),
            draws: gpui_windows::frame_statistics().0,
            image_bytes: crate::http::pictures::snapshot(cx).bytes,
            decoded: cx
                .try_global::<crate::http::Scheduler>()
                .map_or(0, |queue| queue.snapshot().decoded),
        }
    }
}

/// Why a sample is worth a line now.
#[derive(Debug, PartialEq, Eq)]
enum Reason {
    Routine,
    NotResponding,
    Busy,
    Growing,
}

#[derive(Default)]
struct Pace {
    quiet: u32,
    logged_bytes: Option<usize>,
}

impl Pace {
    fn next(&mut self, answered: bool, cores: f64, committed: usize) -> Option<Reason> {
        let first = self.logged_bytes.is_none();
        let grown = committed.saturating_sub(self.logged_bytes.unwrap_or(committed));
        self.quiet += 1;
        let reason = if !answered {
            Reason::NotResponding
        } else if grown >= GROWTH_BYTES {
            Reason::Growing
        } else if cores >= BUSY_CORES {
            Reason::Busy
        } else if first || self.quiet >= QUIET_SAMPLES {
            Reason::Routine
        } else {
            return None;
        };
        self.quiet = 0;
        self.logged_bytes = Some(committed);
        Some(reason)
    }
}

/// Starts the log for the rest of the process.
pub fn start(cx: &mut App) {
    start_every(STARTUP_SAMPLE_EVERY, SAMPLE_EVERY, cx);
}

fn start_every(startup: Duration, later: Duration, cx: &mut App) {
    // Room for one: a window thread that hangs finds a single question
    // waiting afterwards, not one for every minute it was gone.
    let (ask, mut questions) = tokio::sync::mpsc::channel::<mpsc::Sender<WindowSample>>(1);
    cx.spawn(async move |cx| {
        while let Some(answer) = questions.recv().await {
            // Nobody waits any more when the answer comes too late.
            let _ = answer.send(cx.update(|cx| WindowSample::take(cx)));
        }
    })
    .detach();
    let started = std::thread::Builder::new()
        .name("resource-log".into())
        .spawn(move || run(&ask, startup, later));
    if let Err(error) = started {
        tracing::warn!(%error, "processor and memory use are not logged");
    }
}

fn run(
    ask: &tokio::sync::mpsc::Sender<mpsc::Sender<WindowSample>>,
    startup: Duration,
    later: Duration,
) {
    let mut pace = Pace::default();
    let mut before = (Instant::now(), ProcessSample::take());
    let mut draws_before = 0;
    let mut samples = 0u32;
    loop {
        std::thread::sleep(if samples < STARTUP_SAMPLES {
            startup
        } else {
            later
        });
        samples = samples.saturating_add(1);
        let now = (Instant::now(), ProcessSample::take());
        let cores = now
            .1
            .cores_since(&before.1, now.0.duration_since(before.0))
            .unwrap_or_default();
        before = now;

        let (answer, answered) = mpsc::channel();
        if let Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) = ask.try_send(answer) {
            return;
        }
        let window = answered.recv_timeout(ANSWER_WITHIN).ok();
        let draws = window.as_ref().map(|window| {
            let drawn = window.draws.saturating_sub(draws_before);
            draws_before = window.draws;
            drawn
        });

        let committed = now.1.committed.unwrap_or_default();
        let Some(reason) = pace.next(window.is_some(), cores, committed) else {
            continue;
        };
        let cpu_percent = format!("{:.1}", percent_of_machine(cores).unwrap_or_default());
        let cpu_cores = format!("{cores:.2}");
        let ram_mib = now.1.working_set.unwrap_or_default() / MIB;
        let committed_mib = committed / MIB;
        let peak_mib = now.1.peak.unwrap_or_default() / MIB;
        let images_mib = window.as_ref().map(|window| window.image_bytes / MIB);
        let decoded = window.as_ref().map(|window| window.decoded);
        let screen = window.as_ref().map(|window| window.screen);
        // One set of fields for both levels, so a search finds every line.
        macro_rules! line {
            ($level:ident) => {
                tracing::$level!(
                    ?reason,
                    %cpu_percent,
                    %cpu_cores,
                    ram_mib,
                    committed_mib,
                    peak_mib,
                    images_mib,
                    decoded,
                    draws,
                    screen,
                    "resource usage"
                )
            };
        }
        if reason == Reason::Routine {
            line!(info);
        } else {
            line!(warn);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calm_client_logs_the_first_sample_and_then_every_tenth() {
        let mut pace = Pace::default();
        let lines = (0..21)
            .filter(|_| pace.next(true, 0.01, 300 * MIB).is_some())
            .count();
        assert_eq!(lines, 3);
    }

    #[test]
    fn load_growth_and_a_stuck_window_are_logged_at_once() {
        let mut pace = Pace::default();
        assert_eq!(pace.next(true, 0.0, 300 * MIB), Some(Reason::Routine));
        assert_eq!(pace.next(true, 1.0, 300 * MIB), Some(Reason::Busy));
        assert_eq!(
            pace.next(false, 1.0, 300 * MIB),
            Some(Reason::NotResponding)
        );
        // Slow growth adds up across the samples that were not logged.
        assert_eq!(pace.next(true, 0.0, 600 * MIB), None);
        assert_eq!(pace.next(true, 0.0, 900 * MIB), Some(Reason::Growing));
        assert_eq!(pace.next(true, 0.0, 900 * MIB), None);
    }

    #[test]
    fn processor_time_becomes_busy_cores() {
        let at = |ticks| ProcessSample {
            cpu_ticks: Some(ticks),
            ..Default::default()
        };
        let cores = at(30_000_000).cores_since(&at(10_000_000), Duration::from_secs(1));
        assert_eq!(cores, Some(2.0));
        assert_eq!(at(1).cores_since(&at(2), Duration::from_secs(1)), None);
    }

    #[test]
    fn windows_reports_this_process() {
        let sample = ProcessSample::take();
        assert!(sample.cpu_ticks.is_some());
        assert!(sample.working_set.is_some_and(|bytes| bytes > MIB));
        assert!(sample.committed.is_some_and(|bytes| bytes > 0));
        assert!(sample.peak >= sample.committed);
    }

    /// The whole path without a window: the thread asks, the application
    /// answers, and a line says so when the application is stuck.
    #[test]
    #[ignore = "starts a windowless application and keeps a core busy for 8 of 22 seconds"]
    fn live_log_names_a_stuck_window_thread() {
        use std::sync::{Arc, Mutex};

        #[derive(Clone, Default)]
        struct Log(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Log {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let log = Log::default();
        let writer = log.clone();
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .init();
        gpui_kit::application().run(move |cx| {
            start_every(Duration::from_secs(1), Duration::from_secs(1), cx);
            cx.spawn(async move |cx| {
                let pause = |seconds: u64| {
                    cx.background_executor()
                        .timer(Duration::from_millis(seconds * 1000 + 500))
                };
                let lines = || String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
                pause(1).await;
                let calm = lines();
                let stuck = Instant::now();
                while stuck.elapsed() < Duration::from_secs(8) {
                    std::hint::spin_loop();
                }
                // Long enough for the next quiet line, which needs answers again.
                pause(QUIET_SAMPLES.into()).await;
                pause(2).await;
                let all = lines();
                println!("{all}");
                // A failed assertion would not end the application by itself.
                let passed = calm.contains("reason=Routine")
                    && calm.contains("images_mib=0")
                    && all.lines().any(|line| {
                        line.contains("reason=NotResponding")
                            && (line.contains("cpu_cores=0.9") || line.contains("cpu_cores=1."))
                    })
                    && all.matches("reason=Routine").count() > 1;
                std::process::exit(i32::from(!passed));
            })
            .detach();
        });
    }
}
