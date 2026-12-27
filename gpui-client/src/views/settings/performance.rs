//! A manual snapshot. Reading counters here avoids an always-on frame timer.
use std::time::Duration;

use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::controls::{format_bytes, setting_block, setting_row, settings_group};
use crate::http::{disk::DiskCache, pictures, Scheduler};
use crate::i18n::{label, t};

#[derive(IntoElement)]
pub(super) struct Performance;

impl RenderOnce for Performance {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        window.use_keyed_state("performance-panel", cx, |_, _| Panel::default())
    }
}

#[derive(Default)]
struct Panel {
    open: bool,
    measuring: bool,
    disk: Option<u64>,
    #[cfg(windows)]
    frames: Frames,
    #[cfg(windows)]
    process: Option<Process>,
    #[cfg(windows)]
    sampling: bool,
}

fn average(total: Duration, count: u64) -> String {
    if count == 0 {
        return "-".into();
    }
    format!("{:.2} ms", total.as_secs_f64() * 1000.0 / count as f64)
}

fn rate(hits: u64, misses: u64) -> String {
    let count = hits + misses;
    if count == 0 {
        return "-".into();
    }
    format!(
        "{:.1}%  ({hits}/{count})",
        100.0 * hits as f64 / count as f64
    )
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct Frames {
    count: usize,
    p95: Duration,
    p99: Duration,
    screens: Vec<(&'static str, u64, Duration, Duration)>,
}

#[cfg(any(windows, test))]
impl Frames {
    /// Nearest-rank percentiles. Sorting happens only on Show or Refresh.
    fn summarize(mut samples: Vec<(Option<&'static str>, Duration)>) -> Self {
        let count = samples.len();
        if count == 0 {
            return Self::default();
        }
        samples.sort_unstable_by_key(|s| s.1);
        let mut screens = std::collections::BTreeMap::new();
        for &(label, time) in &samples {
            let item = screens
                .entry(label.unwrap_or("settings.perf.other"))
                .or_insert((0, Duration::ZERO, Duration::ZERO));
            item.0 += 1;
            item.1 += time;
            item.2 = time;
        }
        let mut screens: Vec<_> = screens
            .into_iter()
            .map(|(key, (n, total, max))| (key, n, total, max))
            .collect();
        screens.sort_by_key(|s| std::cmp::Reverse(s.3));
        Self {
            count,
            p95: samples[(count * 95).div_ceil(100) - 1].1,
            p99: samples[(count * 99).div_ceil(100) - 1].1,
            screens,
        }
    }

    /// The same figures in the client log, so a report or a measurement
    /// keeps them without reading the panel.
    #[cfg(windows)]
    fn log(&self) {
        let (count, time, slow) = gpui_windows::frame_statistics();
        let screens = self
            .screens
            .iter()
            .map(|&(key, n, total, max)| {
                format!("{key} {} / {} (n={n})", average(total, n), average(max, 1))
            })
            .collect::<Vec<_>>()
            .join("; ");
        tracing::info!(
            draws = count,
            average = %average(time, count),
            over_16ms = slow,
            recent = self.count,
            p95 = %average(self.p95, 1),
            p99 = %average(self.p99, 1),
            %screens,
            "frame draw times"
        );
    }
}

#[cfg(windows)]
struct Process {
    cpu: Option<f64>,
    bytes: Option<usize>,
}

#[cfg(windows)]
pub(crate) fn process_sample() -> (Option<u64>, Option<usize>) {
    use windows::Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };
    let ticks =
        |value: FILETIME| (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime);
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    let mut memory = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of_val(&memory) as u32;
    // SAFETY: the pseudo handle refers to this process. All output pointers
    // are writable for the requested structure sizes and live across the calls.
    unsafe {
        let process = GetCurrentProcess();
        let cpu = GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user)
            .ok()
            .map(|_| ticks(kernel) + ticks(user));
        let bytes = K32GetProcessMemoryInfo(process, &mut memory, size)
            .as_bool()
            .then_some(memory.WorkingSetSize);
        (cpu, bytes)
    }
}

impl Panel {
    fn busy(&self) -> bool {
        #[cfg(windows)]
        if self.sampling {
            return true;
        }
        self.measuring
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            self.frames = Frames::summarize(gpui_windows::recent_frames());
            self.frames.log();
            self.sampling = true;
            self.process = None;
            let (before, _) = process_sample();
            let start = std::time::Instant::now();
            cx.spawn(async move |panel, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let (after, bytes) = process_sample();
                let elapsed = start.elapsed().as_secs_f64();
                let cpu = before.zip(after).and_then(|(a, b)| {
                    // GetProcessTimes counts 100 ns units across all threads.
                    let cpus = std::thread::available_parallelism().ok()?.get();
                    Some(100.0 * b.checked_sub(a)? as f64 / (10_000_000.0 * elapsed * cpus as f64))
                });
                let _ = panel.update(cx, |panel, cx| {
                    panel.process = Some(Process { cpu, bytes });
                    panel.sampling = false;
                    cx.notify();
                });
            })
            .detach();
        }
        if let Some(cache) = cx.try_global::<DiskCache>().cloned() {
            self.measuring = true;
            cx.spawn(async move |panel, cx| {
                let usage = cache.inspect(false).await;
                let _ = panel.update(cx, |panel, cx| {
                    panel.measuring = false;
                    panel.disk = usage.map(|info| info.bytes);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = crate::theme::tokens(cx).clone();
        let toggle = if self.open {
            "settings.perf.hide"
        } else {
            "settings.perf.show"
        };
        let buttons = div()
            .flex()
            .gap(colors.space(2))
            .when(self.open, |row| {
                row.child(
                    crate::controls::button("perf-refresh")
                        .label(label("settings.game.refreshCache"))
                        .disabled(self.busy())
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                )
            })
            .child(
                crate::controls::button("perf-toggle")
                    .label(label(toggle))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open = !this.open;
                        if this.open && !this.busy() {
                            this.refresh(cx);
                        } else {
                            cx.notify();
                        }
                    })),
            );
        let mut rows = vec![setting_row(
            t("settings.perf.title"),
            Some(t("settings.perf.hint")),
            None,
            None,
            buttons,
            &colors,
        )
        .into_any_element()];
        if self.open {
            let cache = pictures::snapshot(cx);
            let queue = cx
                .try_global::<Scheduler>()
                .map(Scheduler::snapshot)
                .unwrap_or_default();
            let mut list = Vec::new();
            let mut metric = |key: &'static str, value: String| {
                let row = div()
                    .flex()
                    .justify_between()
                    .gap(colors.space(3))
                    .text_size(px(13.))
                    .child(div().text_color(colors.muted).child(label(key)))
                    .child(div().flex_none().text_color(colors.text).child(value));
                list.push(row);
            };
            #[cfg(windows)]
            {
                let (count, time, slow) = gpui_windows::frame_statistics();
                metric("settings.perf.draw", average(time, count));
                metric("settings.perf.slow", format!("{slow} / {count}"));
                let frames = &self.frames;
                if frames.count > 0 {
                    metric(
                        "settings.perf.tails",
                        format!(
                            "{} / {}  (n={})",
                            average(frames.p95, 1),
                            average(frames.p99, 1),
                            frames.count
                        ),
                    );
                    metric("settings.perf.screens", String::new());
                    for &(key, n, total, max) in &frames.screens {
                        metric(
                            key,
                            format!("{} / {}  (n={n})", average(total, n), average(max, 1)),
                        );
                    }
                }
                let pending = || {
                    if self.sampling {
                        t("embed.loading")
                    } else {
                        "-".into()
                    }
                };
                metric(
                    "settings.perf.cpu",
                    self.process
                        .as_ref()
                        .and_then(|s| s.cpu)
                        .map_or_else(pending, |pct| format!("{pct:.1}%")),
                );
                metric(
                    "settings.perf.ram",
                    self.process
                        .as_ref()
                        .and_then(|s| s.bytes)
                        .map_or_else(pending, |bytes| format_bytes(bytes as f64)),
                );
            }
            if let Some(startup) = cx.try_global::<crate::Startup>() {
                if let Some(&ready) = startup.ready.get() {
                    metric("settings.perf.startup", average(ready - startup.started, 1));
                    metric(
                        "settings.perf.kit",
                        average(startup.kit - startup.started, 1),
                    );
                    metric("settings.perf.core", average(startup.core - startup.kit, 1));
                    metric("settings.perf.ready", average(ready - startup.core, 1));
                }
            }
            metric(
                "settings.perf.tab",
                average(cache.switch_time, cache.switches),
            );
            metric(
                "settings.perf.decode",
                average(queue.processing, queue.decoded),
            );
            metric("settings.perf.memory", format_bytes(cache.bytes as f64));
            metric(
                "settings.perf.disk",
                self.disk.map_or_else(
                    || {
                        if self.measuring {
                            t("embed.loading")
                        } else {
                            "-".into()
                        }
                    },
                    |bytes| format_bytes(bytes as f64),
                ),
            );
            metric("settings.perf.memoryHits", rate(cache.hits, cache.misses));
            metric(
                "settings.perf.diskHits",
                rate(queue.disk_hits, queue.disk_misses),
            );
            metric(
                "settings.perf.preloaded",
                format!("{} / {}", cache.reused, cache.warmed),
            );
            metric(
                "settings.perf.network",
                format!("{} / {} / {}", queue.active, queue.waiting, queue.downloads),
            );
            rows.push(setting_block(&colors).children(list).into_any_element());
        }
        settings_group("settings-group-performance", None, rows, &colors)
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Frames};
    #[test]
    fn frame_ranks_and_screen_peaks_include_popups_separately() {
        assert_eq!(Frames::summarize(vec![]).count, 0);
        let samples = (1..=100)
            .rev()
            .map(|i| ((i < 100).then_some("chat"), Duration::from_millis(i)))
            .collect();
        let frames = Frames::summarize(samples);
        assert_eq!(frames.p95, Duration::from_millis(95));
        assert_eq!(frames.p99, Duration::from_millis(99));
        assert_eq!(frames.screens[0].0, "settings.perf.other");
        assert_eq!(
            frames.screens[1],
            (
                "chat",
                99,
                Duration::from_millis(4950),
                Duration::from_millis(99)
            )
        );
    }
}
