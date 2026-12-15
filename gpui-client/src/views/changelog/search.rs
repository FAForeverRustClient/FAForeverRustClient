//! Searching every game patch's text, in a dialog: descriptions, unit names
//! and blueprint ids. The core does the work (`ChangelogCommand::Search`) and
//! reports progress; a result opens its patch at the matching block. Ported
//! from `PatchSearch.tsx`.

use std::ops::Range;

use faf_domain::protocol::changelog::{ChangelogRelease, ChangelogSearchMatch};
use faf_domain::state::changelog::ChangelogSearchState;
use faf_domain::state::{ChangelogCommand, ChangelogStatus};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::text::{historical_kind_key, iso_day, release_label};
use super::widgets::{self, Tone};
use super::ChangelogView;
use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::tokens;

/// The longest query the core is sent, as the web field's `maxLength`.
const MAX_QUERY: usize = 128;

/// Open the search dialog.
pub fn open(
    core: Entity<Core>,
    view: WeakEntity<ChangelogView>,
    window: &mut Window,
    cx: &mut App,
) {
    let search = cx.new(|cx| ArchiveSearch::new(core, view, window, cx));
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            search.read(cx).input.focus_handle(cx).focus(window, cx);
        }
        let on_close = search.clone();
        dialog
            .title(t("changelog.archive.open"))
            .width(px((f32::from(window.viewport_size().width) - 32.).min(760.)))
            .on_close(move |_, _, cx| on_close.update(cx, |search, cx| search.stop_if_running(cx)))
            .child(search.clone())
    });
}

/// One result: the head line, 4 px, the excerpt, 12 px above and below.
const ROW_HEIGHT: f32 = 70.;

/// Every place the query occurs in `text`, ignoring case, as byte ranges.
pub fn match_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    let query = query.to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut lower = String::new();
    let mut boundaries = Vec::new();
    for (at, ch) in text.char_indices() {
        boundaries.push((lower.len(), at));
        lower.extend(ch.to_lowercase());
    }
    boundaries.push((lower.len(), text.len()));
    lower
        .match_indices(&query)
        .filter_map(|(start, piece)| {
            let begin = boundaries
                .binary_search_by_key(&start, |(lower, _)| *lower)
                .ok()?;
            let end = boundaries
                .binary_search_by_key(&(start + piece.len()), |(lower, _)| *lower)
                .ok()?;
            Some(boundaries[begin].1..boundaries[end].1)
        })
        .collect()
}

pub struct ArchiveSearch {
    core: Entity<Core>,
    view: WeakEntity<ChangelogView>,
    input: Entity<InputState>,
    state: ChangelogSearchState,
    releases: Vec<ChangelogRelease>,
    list: UniformListScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl ArchiveSearch {
    fn new(
        core: Entity<Core>,
        view: WeakEntity<ChangelogView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx
            .new(|cx| InputState::new(window, cx).placeholder(t("changelog.archive.placeholder")));
        let input_subscription =
            cx.subscribe_in(&input, window, |this, _, event, _, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            });
        let core_subscription =
            cx.subscribe_in(&core, window, |this, _, event: &StateChanged, _, cx| {
                if event.touches(Slice::Changelog) {
                    this.refresh(cx);
                }
            });
        let mut search = Self {
            core,
            view,
            input,
            state: ChangelogSearchState::default(),
            releases: Vec::new(),
            list: UniformListScrollHandle::new(),
            _subscriptions: [input_subscription, core_subscription],
        };
        search.refresh(cx);
        search
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.core.read(cx).read(|state| {
            if self.state != state.changelog.search {
                self.state = state.changelog.search.clone();
            }
            if self.releases != state.changelog.releases {
                self.releases = state.changelog.releases.clone();
            }
        });
        cx.notify();
    }

    fn query(&self, cx: &App) -> String {
        self.input
            .read(cx)
            .value()
            .chars()
            .take(MAX_QUERY)
            .collect()
    }

    fn search(&self, query: String, cx: &App) {
        self.core
            .read(cx)
            .dispatch(ChangelogCommand::Search { query });
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        if !query.trim().is_empty() {
            self.search(query, cx);
        }
    }

    fn loading(&self) -> bool {
        self.state.status == ChangelogStatus::Loading
    }

    /// Closing the dialog stops a search still running.
    fn stop_if_running(&self, cx: &App) {
        if self.loading() {
            self.search(String::new(), cx);
        }
    }

    fn choose(&self, found: ChangelogSearchMatch, window: &mut Window, cx: &mut App) {
        self.stop_if_running(cx);
        window.close_dialog(cx);
        let _ = self.view.update(cx, |view, cx| view.open_match(found, cx));
    }

    fn status_line(&self) -> String {
        if self.loading() {
            if self.state.total > 0 {
                t_args(
                    "changelog.archive.progress",
                    &[
                        ("done", &self.state.scanned.to_string()),
                        ("total", &self.state.total.to_string()),
                    ],
                )
            } else {
                t("changelog.archive.preparing")
            }
        } else if !self.state.query.is_empty() {
            t_args(
                "changelog.archive.count",
                &[("count", &self.state.matches.len().to_string())],
            )
        } else {
            String::new()
        }
    }

    fn render_results(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let colors = tokens(cx).clone();
        let query = self.state.query.clone();
        range
            .filter_map(|ix| {
                let found = self.state.matches.get(ix)?.clone();
                let release = self
                    .releases
                    .iter()
                    .find(|release| release.id == found.release_id);
                let historical = release
                    .and_then(|release| historical_kind_key(&release.kind))
                    .map(t);
                let date = release
                    .map(|release| crate::datetime::short_date_of(iso_day(&release.date), ""))
                    .unwrap_or_default();
                let occurrences = t_args(
                    "changelog.archive.occurrences",
                    &[("count", &found.occurrences.to_string())],
                );
                let label = release_label(&found.release_id);
                let highlights: Vec<(Range<usize>, HighlightStyle)> =
                    match_ranges(&found.excerpt, &query)
                        .into_iter()
                        .map(|range| {
                            (
                                range,
                                HighlightStyle {
                                    background_color: Some(colors.surface_hover),
                                    color: Some(colors.text),
                                    font_weight: Some(FontWeight::SEMIBOLD),
                                    ..Default::default()
                                },
                            )
                        })
                        .collect();
                let aria = [
                    label.clone(),
                    historical.clone().unwrap_or_default(),
                    date.clone(),
                    occurrences.clone(),
                ]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
                let excerpt = found.excerpt.clone();
                Some(
                    div()
                        .id(("changelog-archive-result", ix))
                        .role(Role::Button)
                        .aria_label(aria)
                        .aria_description(excerpt.clone())
                        // `.changelog-archive-result`: a borderless row, 12 by 8 px
                        // inside, rounded where the pointer lights it.
                        .h(px(ROW_HEIGHT))
                        .w_full()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(colors.space(1))
                        .px(colors.space(2))
                        .rounded(colors.radius("sm"))
                        .cursor_pointer()
                        .hover(|row| row.bg(colors.surface_hover))
                        .focusable()
                        .focus_visible(|row| {
                            row.bg(colors.surface_hover)
                                .border_1()
                                .border_color(colors.accent)
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(colors.space(2))
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(colors.text)
                                        .child(label),
                                )
                                .when_some(historical, |line, kind| {
                                    line.child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(colors.muted)
                                            .child(kind),
                                    )
                                })
                                .when(!date.is_empty(), |line| {
                                    line.child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(colors.muted)
                                            .child(date),
                                    )
                                })
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(colors.muted)
                                        .child(occurrences),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(colors.text)
                                .truncate()
                                .child(StyledText::new(excerpt).with_highlights(highlights)),
                        )
                        .on_click({
                            let found = found.clone();
                            cx.listener(move |this, _, window, cx| {
                                this.choose(found.clone(), window, cx)
                            })
                        })
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                && !event.keystroke.modifiers.modified()
                            {
                                this.choose(found.clone(), window, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

impl Render for ArchiveSearch {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let query = self.query(cx);
        let loading = self.loading();
        let status = self.status_line();
        let retry_query = self.state.query.clone();
        let count = self.state.matches.len();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .text_size(px(13.))
            .text_color(colors.text)
            .child(widgets::muted_line(t("changelog.archive.hint"), cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(colors.space(2))
                    .child(div().flex_1().min_w(px(200.)).child(widgets::search_field(
                        &self.input,
                        "changelog.archive.open",
                        &colors,
                    )))
                    .child(
                        crate::controls::button("changelog-archive-submit")
                            .primary()
                            .h(px(32.))
                            .label(t("changelog.archive.submit"))
                            .disabled(query.trim().is_empty())
                            .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                    )
                    .when(loading, |row| {
                        row.child(
                            crate::controls::button("changelog-archive-cancel")
                                .h(px(32.))
                                .label(t("changelog.archive.cancel"))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.search(String::new(), cx)),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .id("changelog-archive-status")
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .min_h(px(18.))
                    .text_size(px(13.))
                    .text_color(colors.muted)
                    .child(status),
            )
            .when(!self.state.query.is_empty(), |body| {
                body.child(widgets::muted_line(
                    t_args(
                        "changelog.archive.resultsFor",
                        &[("query", &self.state.query)],
                    ),
                    cx,
                ))
            })
            .when_some(
                match &self.state.status {
                    ChangelogStatus::Failed { reason } => Some(reason.clone()),
                    _ => None,
                },
                |body, reason| {
                    let query = retry_query.clone();
                    body.child(widgets::notice(
                        "changelog-archive-failed",
                        Tone::Error,
                        t("changelog.archive.failed"),
                        Some(reason),
                        Some(
                            widgets::action_button(
                                "changelog-archive-retry",
                                t("changelog.archive.submit"),
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.search(query.clone(), cx)),
                            ),
                        ),
                        &colors,
                    ))
                },
            )
            .when(self.state.failed > 0, |body| {
                let query = retry_query.clone();
                body.child(widgets::notice(
                    "changelog-archive-partial",
                    Tone::Info,
                    t_args(
                        "changelog.archive.partial",
                        &[("count", &self.state.failed.to_string())],
                    ),
                    None,
                    Some(
                        widgets::action_button(
                            "changelog-archive-partial-retry",
                            t("changelog.archive.submit"),
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.search(query.clone(), cx)),
                        ),
                    ),
                    &colors,
                ))
            })
            .when(
                self.state.status == ChangelogStatus::Ready && count == 0,
                |body| body.child(div().child(t("changelog.archive.empty"))),
            )
            .when(count > 0, |body| {
                body.child(
                    div()
                        .id("changelog-archive-results")
                        .role(Role::List)
                        .aria_label(t("changelog.archive.open"))
                        .h(px((count as f32 * ROW_HEIGHT).min(380.)))
                        .overflow_hidden()
                        .child(
                            crate::scrollbars::uniform(
                                uniform_list(
                                    "changelog-archive-rows",
                                    count,
                                    cx.processor(|this, range, _, cx| {
                                        this.render_results(range, cx)
                                    }),
                                )
                                .track_scroll(&self.list)
                                .size_full(),
                                Some(&self.list),
                            )
                            .with_gutter(),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    #[test]
    fn matches_are_found_ignoring_case() {
        assert_eq!(
            match_ranges("Cooper and cooper", "COOPER"),
            vec![0..6, 11..17]
        );
        assert!(match_ranges("text", "").is_empty());
        assert_eq!(match_ranges("Größe", "größe"), vec![0..7]);
    }
}
