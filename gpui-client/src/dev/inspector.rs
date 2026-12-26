//! The panel F9 opens over the client: what crossed the core, what each
//! update changed, and recordings (`ui/src/dev/Inspector.tsx`).

use std::cell::Cell;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::*;
use tokio::sync::mpsc::UnboundedReceiver;

use super::recording::{self, Player, Recorder, RECORDING_LIMIT};
use super::state_diff::Change;
use super::traffic::{slice_json, Log, Traffic, SLICES};
use crate::controls::{button, Button};
use crate::core::{Core, Slice};
use crate::menu::AccessibleMenu;
use crate::theme::{tokens, Tokens};

/// The panel's share of the window's height.
const HEIGHT: f32 = 0.42;
const ENTRY_HEIGHT: f32 = 22.;
const LINE_HEIGHT: f32 = 18.;
/// Longer lines go on in the next one, as rows of a list do not wrap.
const LINE_LENGTH: usize = 120;
/// How often the current state is written out anew while it changes.
const STATE_PACE: Duration = Duration::from_millis(250);
const SPEEDS: [u32; 4] = [1, 4, 20, 1000];

/// One row of the right-hand side.
enum Row {
    Heading(&'static str),
    Change(Change),
    Line(SharedString),
}

/// What came of the last thing done with a recording.
enum Message {
    Note(&'static str),
    Error(String),
}

pub struct Inspector {
    core: Entity<Core>,
    open: bool,
    log: Log,
    filter: Entity<InputState>,
    selected: Option<u64>,
    /// The slice shown while no entry is selected.
    slice: &'static str,
    rows: Vec<Row>,
    /// Writes `rows` on another thread. A newer one replaces it.
    writing: Option<Task<()>>,
    /// The current state changed since it was last written.
    stale: bool,
    recorder: Option<Recorder>,
    /// The last recording's text, and how many entries it has.
    finished: Option<(Arc<String>, usize)>,
    player: Option<Player>,
    speed: u32,
    playing: Option<Task<()>>,
    message: Option<Message>,
    list_scroll: UniformListScrollHandle,
    detail_scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
    _traffic: Task<()>,
}

impl Inspector {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter, e.g. Lobby"));
        let weak = cx.weak_entity();
        let main_window = window.window_handle();
        let subscriptions = vec![
            cx.subscribe(&filter, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            // Before any view sees the key, so it works from a text field too.
            cx.intercept_keystrokes(move |event, window, cx| {
                let key = &event.keystroke;
                if key.key == "f9"
                    && !key.modifiers.modified()
                    && window.window_handle() == main_window
                {
                    cx.stop_propagation();
                    let _ = weak.update(cx, |this, cx| {
                        this.open = !this.open;
                        this.write_state(cx);
                        cx.notify();
                    });
                }
            }),
        ];
        let (first, received) = {
            let tap = &core.read(cx).dev;
            (tap.first.clone(), Cell::take(&tap.received))
        };
        let traffic = cx.spawn(async move |this, cx| {
            let Some(mut received) = received else {
                return;
            };
            while let Some(batch) = next_batch(&mut received).await {
                if this.update(cx, |this, cx| this.take(batch, cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            core,
            open: false,
            log: Log::new(first),
            filter,
            selected: None,
            slice: SLICES[0],
            rows: Vec::new(),
            writing: None,
            stale: false,
            recorder: None,
            finished: None,
            player: None,
            speed: 1,
            playing: None,
            message: None,
            list_scroll: UniformListScrollHandle::new(),
            detail_scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
            _traffic: traffic,
        }
    }

    fn take(&mut self, batch: Vec<Traffic>, cx: &mut Context<Self>) {
        for traffic in batch {
            // The real client goes on behind a recording. What it does would
            // not follow from the recorded state, so only what the screen
            // asks for is listed.
            if self.player.is_some() && !traffic.is_command() {
                continue;
            }
            if let Some(recorder) = &mut self.recorder {
                recorder.add(&traffic);
            }
            self.log.add(traffic, false);
        }
        self.traffic_changed(cx);
    }

    /// A closed panel does not redraw for traffic nobody is watching.
    fn traffic_changed(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.write_state(cx);
            cx.notify();
        }
    }

    /// Write the chosen slice of the current state, unless an entry is shown.
    /// While one is being written the next waits, or a busy client would
    /// start over for ever.
    fn write_state(&mut self, cx: &mut Context<Self>) {
        if !self.open || self.selected.is_some() {
            return;
        }
        if self.writing.is_some() {
            self.stale = true;
            return;
        }
        self.stale = false;
        let write = self
            .core
            .read(cx)
            .read(|state| slice_json(state, self.slice));
        let write = cx
            .background_executor()
            .spawn(async move { lines(&write()).collect() });
        self.writing = Some(cx.spawn(async move |this, cx| {
            let rows = write.await;
            let shown = this.update(cx, |this, cx| {
                this.rows = rows;
                cx.notify();
            });
            if shown.is_err() {
                return;
            }
            cx.background_executor().timer(STATE_PACE).await;
            let _ = this.update(cx, |this, cx| {
                this.writing = None;
                if this.stale {
                    this.write_state(cx);
                }
            });
        }));
    }

    fn select(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        self.selected = id;
        self.writing = None;
        self.rows.clear();
        self.detail_scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
        let Some((id, traffic)) = id.and_then(|id| {
            let entry = self.log.entries().iter().find(|entry| entry.id == id)?;
            Some((id, entry.traffic.clone()))
        }) else {
            self.selected = None;
            self.write_state(cx);
            return;
        };
        let changes = (!traffic.is_command()).then(|| self.log.changes(id));
        let write = cx.background_executor().spawn(async move {
            let mut rows = Vec::new();
            if let Some(changes) = changes {
                let changes = changes();
                rows.push(Row::Heading(if changes.is_empty() {
                    "Changed: nothing"
                } else {
                    "Changed"
                }));
                rows.extend(changes.into_iter().map(Row::Change));
            }
            rows.push(Row::Heading(match traffic {
                Traffic::Snapshot(_) => "State",
                _ => "Payload",
            }));
            rows.extend(lines(&traffic.json()));
            rows
        });
        self.writing = Some(cx.spawn(async move |this, cx| {
            let rows = write.await;
            let _ = this.update(cx, |this, cx| {
                this.rows = rows;
                this.writing = None;
                cx.notify();
            });
        }));
    }

    // -- recordings ---------------------------------------------------------

    fn record(&mut self, cx: &mut Context<Self>) {
        self.recorder = Some(Recorder::start(self.log.state()));
        self.finished = None;
        self.message = None;
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        self.message = Some(Message::Note("Taking the names out\u{2026}"));
        cx.notify();
        let count = recorder.len();
        let text = cx
            .background_executor()
            .spawn(async move { recorder.finish() });
        cx.spawn(async move |this, cx| {
            let text = text.await;
            let _ = this.update(cx, |this, cx| {
                match text {
                    Ok(text) => {
                        this.finished = Some((Arc::new(text), count));
                        this.message = None;
                    }
                    Err(reason) => this.message = Some(Message::Error(reason)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_recording(&mut self, cx: &mut Context<Self>) {
        let Some((text, _)) = self.finished.clone() else {
            return;
        };
        let folder = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let now = jiff::Timestamp::now().strftime("%Y-%m-%dT%H-%M-%S");
        let name = format!("faf-recording-{now}.json");
        let path = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let saved = cx
                .background_executor()
                .spawn(async move { std::fs::write(path, text.as_bytes()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.message = Some(match saved {
                    Ok(()) => Message::Note("Saved"),
                    Err(error) => Message::Error(error.to_string()),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn open_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = crate::file_picker::Pick::file("Open recording").filter("Recording", &["json"]);
        crate::file_picker::pick(pick, window, cx, |_, path, _, cx| {
            let read = cx.background_executor().spawn(async move {
                let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
                recording::parse(&text)
            });
            cx.spawn(async move |this, cx| {
                let read = read.await;
                let _ = this.update(cx, |this, cx| match read {
                    Ok(recording) => this.show_recording(Player::new(recording), cx),
                    Err(reason) => {
                        this.message = Some(Message::Error(reason));
                        cx.notify();
                    }
                });
            })
            .detach();
        });
    }

    fn show_recording(&mut self, player: Player, cx: &mut Context<Self>) {
        self.message = None;
        self.recorder = None;
        self.player = Some(player);
        self.restart(cx);
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.playing = None;
        let Some(player) = &mut self.player else {
            return;
        };
        player.restart();
        let initial = player.initial();
        self.replay(vec![Traffic::Snapshot(initial)], cx);
    }

    /// Put entries of the recording on screen. Its commands are only listed.
    fn replay(&mut self, entries: Vec<Traffic>, cx: &mut Context<Self>) {
        if entries.iter().any(|traffic| !traffic.is_command()) {
            self.core.update(cx, |core, cx| {
                let mut state = Arc::new(core.read(Clone::clone));
                for traffic in &entries {
                    traffic.step(&mut state);
                }
                core.dev.show(Some(Box::new(Arc::unwrap_or_clone(state))));
                core.announce([Slice::All].into(), cx);
            });
        }
        for traffic in entries {
            self.log.add(traffic, true);
        }
        self.traffic_changed(cx);
        cx.notify();
    }

    fn step(&mut self, cx: &mut Context<Self>) {
        self.playing = None;
        if let Some(traffic) = self.player.as_mut().and_then(Player::step) {
            self.replay(vec![traffic], cx);
        }
        cx.notify();
    }

    fn play_or_pause(&mut self, cx: &mut Context<Self>) {
        let Some(player) = &mut self.player else {
            return;
        };
        if player.playing() {
            player.pause();
            self.playing = None;
        } else {
            self.play(cx);
        }
        cx.notify();
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        let speed = self.speed;
        let Some(player) = &mut self.player else {
            return;
        };
        player.play(speed, Instant::now());
        self.playing = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let goes_on = this.update(cx, |this, cx| {
                let Some(player) = &mut this.player else {
                    return false;
                };
                // A busy second at full speed is drawn once, not per entry.
                let now = Instant::now();
                let due: Vec<_> = std::iter::from_fn(|| player.due(now)).take(500).collect();
                let playing = player.playing();
                if !due.is_empty() || !playing {
                    this.replay(due, cx);
                }
                playing
            });
            if !goes_on.unwrap_or(false) {
                break;
            }
        }));
    }

    fn set_speed(&mut self, speed: u32, cx: &mut Context<Self>) {
        self.speed = speed;
        if self.player.as_ref().is_some_and(Player::playing) {
            self.play(cx);
        }
        cx.notify();
    }

    fn close_recording(&mut self, cx: &mut Context<Self>) {
        self.playing = None;
        self.player = None;
        let live = self.core.update(cx, |core, cx| {
            core.dev.show(None);
            core.announce([Slice::All].into(), cx);
            core.live_state()
        });
        self.log.add(Traffic::Snapshot(Arc::new(live)), false);
        self.traffic_changed(cx);
        cx.notify();
    }

    // -- drawing ------------------------------------------------------------

    fn bar(&self, colors: &Tokens, cx: &mut Context<Self>) -> Div {
        let hint = |text: String| div().text_color(colors.muted).child(text);
        let press = |id: &'static str,
                     label: String,
                     act: fn(&mut Self, &mut Window, &mut Context<Self>),
                     cx: &mut Context<Self>| {
            small(button(id))
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
        };
        let recording = self.recorder.is_some();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .p(colors.space(2))
            .border_b_1()
            .border_color(colors.border)
            .child(div().font_weight(FontWeight::BOLD).child("Inspector"))
            .child(
                div().w(px(200.)).child(
                    Input::new(&self.filter)
                        .small()
                        .text_size(px(12.))
                        .cleanable(true)
                        .aria_label("Filter"),
                ),
            )
            .child(press(
                "dev-clear",
                "Clear".into(),
                |this, _, cx| {
                    this.log.clear();
                    this.select(None, cx);
                },
                cx,
            ))
            .when(recording, |bar| {
                bar.child(
                    press(
                        "dev-record-stop",
                        "Stop recording".into(),
                        |this, _, cx| this.stop_recording(cx),
                        cx,
                    )
                    .text_color(colors.color("error-text")),
                )
            })
            .when(!recording && self.player.is_none(), |bar| {
                bar.child(press(
                    "dev-record",
                    "Record".into(),
                    |this, _, cx| this.record(cx),
                    cx,
                ))
            })
            .when_some(self.finished.as_ref(), |bar, (_, count)| {
                let full = if *count >= RECORDING_LIMIT {
                    " (limit reached)"
                } else {
                    ""
                };
                bar.child(press(
                    "dev-record-save",
                    format!("Save {count} entries{full}"),
                    |this, _, cx| this.save_recording(cx),
                    cx,
                ))
                .child(press(
                    "dev-record-copy",
                    "Copy recording".into(),
                    |this, _, cx| {
                        if let Some((text, _)) = &this.finished {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                        }
                    },
                    cx,
                ))
                .child(hint(
                    "Names, ids and messages are replaced. Read it through before sharing.".into(),
                ))
            })
            .when(!recording, |bar| {
                bar.child(press(
                    "dev-open",
                    "Open recording".into(),
                    |this, window, cx| this.open_recording(window, cx),
                    cx,
                ))
            })
            .when_some(self.player.as_ref(), |bar, player| {
                let view = cx.weak_entity();
                let speed = self.speed;
                bar.child(press(
                    "dev-play",
                    if player.playing() { "Pause" } else { "Play" }.into(),
                    |this, _, cx| this.play_or_pause(cx),
                    cx,
                ))
                .child(press(
                    "dev-step",
                    "Step".into(),
                    |this, _, cx| this.step(cx),
                    cx,
                ))
                .child(press(
                    "dev-restart",
                    "Restart".into(),
                    |this, _, cx| this.restart(cx),
                    cx,
                ))
                .child(
                    small(button("dev-speed"))
                        .label(format!("{speed}x"))
                        .select_arrow()
                        .accessible_menu(move |menu, _, _| {
                            SPEEDS.iter().fold(menu, |menu, &option| {
                                let view = view.clone();
                                menu.item(
                                    PopupMenuItem::new(format!("{option}x"))
                                        .checked(option == speed)
                                        .on_click(move |_, _, cx| {
                                            let _ = view.update(cx, |this, cx| {
                                                this.set_speed(option, cx);
                                            });
                                        }),
                                )
                            })
                        }),
                )
                .child(format!("{}/{}", player.position, player.len()))
                .child(press(
                    "dev-live",
                    "Back to the client".into(),
                    |this, _, cx| this.close_recording(cx),
                    cx,
                ))
            })
            .children(self.message.as_ref().map(|message| {
                match message {
                    Message::Note(text) => hint((*text).to_owned()),
                    Message::Error(text) => div()
                        .text_color(colors.color("error-text"))
                        .child(text.clone()),
                }
            }))
            .child(hint("F9 closes".into()))
    }

    fn entries(&self, colors: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let wanted = self.filter.read(cx).value().trim().to_lowercase();
        // The latest first.
        let shown: Vec<usize> = self
            .log
            .entries()
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, entry)| entry.name.to_lowercase().contains(&wanted))
            .map(|(index, _)| index)
            .collect();
        let list = uniform_list(
            "dev-entries",
            shown.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let colors = tokens(cx).clone();
                range
                    .filter_map(|row| {
                        let entry = this.log.entries().get(*shown.get(row)?)?;
                        let id = entry.id;
                        let command = entry.traffic.is_command();
                        let selected = this.selected == Some(id);
                        Some(
                            div()
                                .id(("dev-entry", id))
                                .role(Role::Button)
                                .aria_label(entry.name.clone())
                                .h(px(ENTRY_HEIGHT))
                                .w_full()
                                .px(colors.space(2))
                                .flex()
                                .items_center()
                                .gap(colors.space(2))
                                .rounded(colors.radius("sm"))
                                .cursor_pointer()
                                .when(selected, |row| row.bg(colors.surface_hover))
                                .hover(|row| row.bg(colors.surface_hover))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(colors.muted)
                                        .child(entry.time.clone()),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .when(command, |name| {
                                            name.text_color(colors.color("warn-text"))
                                        })
                                        .child(format!(
                                            "{} {}",
                                            if command { "\u{2192}" } else { "\u{2190}" },
                                            entry.name
                                        )),
                                )
                                .when(entry.recorded, |row| {
                                    row.child(
                                        div()
                                            .flex_none()
                                            .italic()
                                            .text_color(colors.muted)
                                            .child("recorded"),
                                    )
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    // A second click goes back to the state.
                                    let next = (this.selected != Some(id)).then_some(id);
                                    this.select(next, cx);
                                })),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.list_scroll)
        .flex_1()
        .p(colors.space(1));
        crate::scrollbars::uniform(list, Some(&self.list_scroll))
    }

    fn detail(&self, colors: &Tokens, cx: &mut Context<Self>) -> Div {
        let head = div().flex_none().p(colors.space(1)).flex().items_center();
        let head = if self.selected.is_some() {
            head.child(
                small(button("dev-copy"))
                    .label("Copy JSON")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let entry = this
                            .log
                            .entries()
                            .iter()
                            .find(|entry| Some(entry.id) == this.selected);
                        if let Some(entry) = entry {
                            let text = entry.traffic.whole_json();
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                    })),
            )
        } else {
            let view = cx.weak_entity();
            let slice = self.slice;
            head.gap(colors.space(2)).child("Current state").child(
                small(button("dev-slice"))
                    .label(slice)
                    .select_arrow()
                    .accessible_menu(move |menu, _, _| {
                        SLICES
                            .iter()
                            .fold(menu.max_h(px(360.)).scrollable(true), |menu, &name| {
                                let view = view.clone();
                                menu.item(PopupMenuItem::new(name).checked(name == slice).on_click(
                                    move |_, _, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            this.slice = name;
                                            this.select(None, cx);
                                        });
                                    },
                                ))
                            })
                    }),
            )
        };
        let list = uniform_list(
            "dev-detail",
            self.rows.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                let colors = tokens(cx).clone();
                this.rows[range]
                    .iter()
                    .map(|row| {
                        let line = div().h(px(LINE_HEIGHT)).w_full().whitespace_nowrap();
                        match row {
                            Row::Heading(text) => line.font_weight(FontWeight::BOLD).child(*text),
                            Row::Line(text) => line.child(text.clone()),
                            Row::Change(change) => line
                                .flex()
                                .gap(colors.space(3))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(colors.muted)
                                        .child(change.path.clone()),
                                )
                                .child(
                                    div()
                                        .max_w(relative(0.4))
                                        .truncate()
                                        .child(change.before.clone()),
                                )
                                .child(div().flex_none().text_color(colors.muted).child("\u{2192}"))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(change.after.clone()),
                                ),
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.detail_scroll)
        .flex_1()
        .p(colors.space(1));
        div()
            .flex_grow(2.)
            .flex_basis(px(0.))
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(crate::scrollbars::uniform(list, Some(&self.detail_scroll))),
            )
    }
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let colors = tokens(cx).clone();
        let list = div()
            .flex_grow(1.)
            .flex_basis(px(0.))
            .min_w(px(260.))
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(colors.border)
            .child(self.entries(&colors, cx));
        // Above every dialog, so a client that is stuck in one can be looked at.
        deferred(
            div()
                .id("dev-inspector")
                .role(Role::Region)
                .aria_label("Inspector")
                .occlude()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(window.viewport_size().height * HEIGHT)
                .flex()
                .flex_col()
                .bg(colors.surface)
                .border_t_1()
                .border_color(colors.border_strong)
                .text_color(colors.text)
                .text_size(px(12.))
                .child(self.bar(&colors, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .font_family(colors.mono_font_family.clone())
                        .child(list)
                        .child(self.detail(&colors, cx)),
                ),
        )
        .with_priority(1000)
        .into_any_element()
    }
}

fn small(button: Button) -> Button {
    button.h(px(24.)).px(px(8.)).text_size(px(12.))
}

/// Everything that is waiting, so a burst is handled at once.
async fn next_batch(received: &mut UnboundedReceiver<Traffic>) -> Option<Vec<Traffic>> {
    let mut batch = vec![received.recv().await?];
    while let Ok(next) = received.try_recv() {
        batch.push(next);
    }
    Some(batch)
}

fn lines(text: &str) -> impl Iterator<Item = Row> + '_ {
    text.lines().flat_map(|line| {
        let mut rest = line;
        std::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let end = rest
                .char_indices()
                .nth(LINE_LENGTH)
                .map_or(rest.len(), |(at, _)| at);
            let (now, later) = rest.split_at(end);
            rest = later;
            Some(Row::Line(now.to_owned().into()))
        })
    })
}
