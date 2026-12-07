//! The game's patch notes: the release list grouped by year, and one
//! release's note on the shared reading surface. Ported from
//! `GameChangelogView` in `ChangelogView.tsx`.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use faf_domain::protocol::changelog::{ChangelogEntry, ChangelogRelease, ChangelogSearchMatch};
use faf_domain::state::{ChangelogCommand, ChangelogEntryStatus, ChangelogStatus};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::note::{self, NoteReader, ReaderHost, CONTENTS_FROM};
use super::text::{
    current_year, folded_by_default, group_label, is_patch, iso_day, kind_label, note_title,
    release_group, release_label,
};
use super::widgets::{self, Step, StepAction, Tone};
use crate::core::{Core, Slice, StateChanged};
use crate::i18n::t;
use crate::theme::{icon, tokens};

const SEARCH_KEY: &str = "changelog.search";

/// A row of the release list.
#[derive(Clone, PartialEq)]
enum ListRow {
    Year {
        group: String,
        count: usize,
        folded: bool,
    },
    Release(usize),
}

pub struct GamePanel {
    core: Entity<Core>,
    reader: NoteReader,
    search: Entity<InputState>,
    releases: Vec<ChangelogRelease>,
    status: ChangelogStatus,
    entry_status: ChangelogEntryStatus,
    selected: String,
    entry: Option<ChangelogEntry>,
    index_unavailable: Option<String>,
    /// The years the reader has flipped from their default.
    toggled: HashSet<String>,
    rows: Vec<ListRow>,
    list: UniformListScrollHandle,
    focus: HashMap<String, FocusHandle>,
    listed_selection: String,
    jump: Option<ChangelogSearchMatch>,
    title: String,
    wide: bool,
    last_query: String,
    current_year: i32,
    _subscriptions: [Subscription; 2],
}

impl GamePanel {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = core.read(cx).read(|state| {
            widgets::stored_filter(state, SEARCH_KEY)
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default()
        });
        let saved_query = saved.trim().to_lowercase();
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("changelog.searchPlaceholder"))
                .default_value(saved)
        });
        let search_subscription = cx.subscribe_in(&search, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                let value = state.read(cx).value().to_string();
                this.last_query = value.trim().to_lowercase();
                widgets::persist_filter(&this.core, SEARCH_KEY, value.into(), cx);
                this.rebuild_rows();
                cx.notify();
            }
        });
        let core_subscription =
            cx.subscribe_in(&core, window, |this, _, event: &StateChanged, _, cx| {
                if event.touches(Slice::Changelog) {
                    this.refresh(cx);
                }
            });
        let mut panel = Self {
            core,
            reader: NoteReader::new("game"),
            search,
            releases: Vec::new(),
            status: ChangelogStatus::Idle,
            entry_status: ChangelogEntryStatus::Idle,
            selected: String::new(),
            entry: None,
            index_unavailable: None,
            toggled: HashSet::new(),
            rows: Vec::new(),
            list: UniformListScrollHandle::new(),
            focus: HashMap::new(),
            listed_selection: String::new(),
            jump: None,
            title: String::new(),
            wide: false,
            last_query: saved_query,
            current_year: current_year(),
            _subscriptions: [search_subscription, core_subscription],
        };
        panel.refresh(cx);
        panel
    }

    /// The section came on screen: read the list again, unless a search
    /// result is about to open a release.
    pub fn shown(&mut self, cx: &mut Context<Self>) {
        if self.jump.is_none() {
            self.core.read(cx).dispatch(ChangelogCommand::Load);
        }
    }

    /// Open a search result's block once its note is on screen.
    pub fn jump_to(&mut self, found: ChangelogSearchMatch, cx: &mut Context<Self>) {
        self.jump = Some(found);
        self.try_jump();
        cx.notify();
    }

    pub fn forget_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.last_query.clear();
        self.rebuild_rows();
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let previous = self.selected.clone();
        let mut entry_changed = false;
        self.core.read(cx).read(|state| {
            let changelog = &state.changelog;
            if self.releases != changelog.releases {
                self.releases = changelog.releases.clone();
            }
            self.status = changelog.status.clone();
            self.entry_status = changelog.entry_status.clone();
            self.selected = changelog.selected.clone();
            self.index_unavailable = changelog.index_unavailable.clone();
            let entry = changelog.selected_entry();
            if self.entry.as_ref() != entry {
                self.entry = entry.cloned();
                entry_changed = true;
            }
        });
        let selected = self.release(&self.selected).cloned();
        let has_date = selected
            .as_ref()
            .is_some_and(|release| !release.date.is_empty());
        let fallback = self
            .entry
            .as_ref()
            .map(|entry| entry.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| self.selected.clone());
        // The note is rebuilt only when it changed: search progress and the
        // list arrive as changelog events too.
        let note_changed = entry_changed || previous != self.selected;
        match &self.entry {
            Some(entry) => {
                let (title, skip_first) = note_title(&entry.blocks, &fallback, has_date);
                self.title = title;
                if note_changed {
                    self.reader.set_note(
                        &self.selected,
                        entry.blocks.clone(),
                        skip_first,
                        &t("changelog.historicalBalance"),
                        cx,
                    );
                }
            }
            None => {
                self.title = release_label(&self.selected);
                if note_changed {
                    self.reader.clear(&self.selected);
                }
            }
        }
        // A search result or the step buttons can choose a folded year:
        // open it, so clearing the filter does not hide the selection again.
        if previous != self.selected || self.listed_selection != self.selected {
            if let Some(release) = &selected {
                let group = release_group(release);
                if self.is_folded(&group) {
                    if folded_by_default(&group, self.current_year) {
                        self.toggled.insert(group);
                    } else {
                        self.toggled.remove(&group);
                    }
                }
            }
        }
        self.rebuild_rows();
        if self.listed_selection != self.selected {
            if let Some(row) = self.selected_row() {
                self.list.scroll_to_item(row, ScrollStrategy::Nearest);
                self.listed_selection = self.selected.clone();
            }
        }
        self.try_jump();
        self.reader.remeasure_lead();
        cx.notify();
    }

    fn try_jump(&mut self) {
        let Some(found) = &self.jump else {
            return;
        };
        let loading = matches!(self.entry_status, ChangelogEntryStatus::Loading { .. });
        let ready = self
            .entry
            .as_ref()
            .is_some_and(|entry| entry.id == found.release_id);
        if ready && !loading {
            let path = found.block_path.clone();
            self.reader.jump_to_path(&path);
            self.jump = None;
        }
    }

    fn release(&self, id: &str) -> Option<&ChangelogRelease> {
        self.releases.iter().find(|release| release.id == id)
    }

    fn is_folded(&self, group: &str) -> bool {
        folded_by_default(group, self.current_year) != self.toggled.contains(group)
    }

    fn rebuild_rows_with(&mut self, query: &str) {
        let matches = |release: &ChangelogRelease| {
            query.is_empty()
                || release.id.to_lowercase().contains(query)
                || release.kind.to_lowercase().contains(query)
                || kind_label(&release.kind).to_lowercase().contains(query)
                || release.date.contains(query)
        };
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        for (index, release) in self.releases.iter().enumerate() {
            if !matches(release) {
                continue;
            }
            let group = release_group(release);
            match groups.iter_mut().find(|(key, _)| *key == group) {
                Some((_, members)) => members.push(index),
                None => groups.push((group, vec![index])),
            }
        }
        let mut rows = Vec::new();
        for (group, members) in groups {
            // A search looks through folded years too.
            let folded = query.is_empty() && self.is_folded(&group);
            rows.push(ListRow::Year {
                group: group.clone(),
                count: members.len(),
                folded,
            });
            if !folded {
                rows.extend(members.into_iter().map(ListRow::Release));
            }
        }
        self.rows = rows;
    }

    fn rebuild_rows(&mut self) {
        // The query is read where a context is at hand; keep the last one.
        let query = self.last_query.clone();
        self.rebuild_rows_with(&query);
    }

    fn selected_row(&self) -> Option<usize> {
        self.rows.iter().position(|row| {
            matches!(row, ListRow::Release(index) if self.releases[*index].id == self.selected)
        })
    }

    fn select(&self, id: &str, cx: &App) {
        self.core
            .read(cx)
            .dispatch(ChangelogCommand::Select { id: id.to_string() });
    }

    fn toggle(&mut self, group: &str) {
        if !self.toggled.remove(group) {
            self.toggled.insert(group.to_string());
        }
        self.rebuild_rows();
    }

    fn row_key(&self, row: &ListRow) -> String {
        match row {
            ListRow::Year { group, .. } => format!("y:{group}"),
            ListRow::Release(index) => format!("r:{}", self.releases[*index].id),
        }
    }

    fn focus_for(&mut self, key: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.focus
            .entry(key.to_string())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let colors = tokens(cx).clone();
        let selected_row = self.selected_row();
        range
            .filter_map(|ix| {
                let row = self.rows.get(ix)?.clone();
                let key = self.row_key(&row);
                let tab_stop = selected_row.map_or(ix == 0, |selected| selected == ix);
                let focus = self.focus_for(&key, cx).tab_stop(tab_stop);
                let element = match &row {
                    ListRow::Year {
                        group,
                        count,
                        folded,
                    } => {
                        let label = group_label(group);
                        let group = group.clone();
                        div()
                            .id(SharedString::from(format!("game-row-{key}")))
                            .role(Role::Button)
                            .aria_label(format!("{label} ({count})"))
                            .aria_expanded(!folded)
                            .track_focus(&focus)
                            .h(px(widgets::LIST_ROW))
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .pl(px(6.))
                            .pr(colors.space(2))
                            .rounded(colors.radius("sm"))
                            .text_size(px(12.))
                            .font_weight(FontWeight(650.))
                            .text_color(colors.text)
                            .cursor_pointer()
                            .hover(|row| row.bg(colors.surface_hover))
                            .focus_visible(|row| row.border_1().border_color(colors.accent))
                            .child(
                                icon(if *folded {
                                    "chevronRight"
                                } else {
                                    "chevronDown"
                                })
                                .size(px(13.))
                                .text_color(colors.subtle),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(label))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors.subtle)
                                    .child(count.to_string()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle(&group);
                                cx.notify();
                            }))
                            .into_any_element()
                    }
                    ListRow::Release(index) => {
                        let release = self.releases[*index].clone();
                        let current = release.id == self.selected;
                        let id = release.id.clone();
                        let branch = release.is_rolling();
                        let kind = kind_label(&release.kind);
                        let date = crate::datetime::day_month_of(iso_day(&release.date), "");
                        let label = if branch {
                            release.id.clone()
                        } else {
                            [release_label(&release.id), kind.clone(), date.clone()]
                                .into_iter()
                                .filter(|part| !part.is_empty())
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        // Set in under the year, as `.changelog-release`.
                        let row = widgets::list_row(
                            SharedString::from(format!("game-row-{key}")),
                            label,
                            current,
                            &focus,
                            &colors,
                        )
                        .pl(px(22.));
                        let row = if branch {
                            let note = match release.id.as_str() {
                                "fafbeta" => Some(t("lobby.host.mod.fafbetaDesc")),
                                "fafdevelop" => Some(t("lobby.host.mod.fafdevelopDesc")),
                                _ => None,
                            };
                            row.child(
                                div()
                                    .flex_none()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(release.id.clone()),
                            )
                            .when_some(note, |row, note| {
                                row.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(colors.muted)
                                        .child(note),
                                )
                            })
                        } else {
                            row.child(
                                // `4.5ch` of the 13 px digits.
                                div()
                                    .w(px(33.))
                                    .flex_none()
                                    .child(release_label(&release.id)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .when(!is_patch(&release.kind), |kind| {
                                        kind.text_color(colors.subtle)
                                    })
                                    .child(kind),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(colors.subtle)
                                    .child(date),
                            )
                        };
                        let select_id = id.clone();
                        row.on_click(cx.listener(move |this, _, _, cx| this.select(&select_id, cx)))
                            .into_any_element()
                    }
                };
                Some(
                    div()
                        .id(SharedString::from(format!("game-key-{key}")))
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                            this.row_key_down(ix, event, window, cx)
                        }))
                        .child(element)
                        .into_any_element(),
                )
            })
            .collect()
    }

    /// Up and down walk the releases and open what they land on, the way a
    /// reader pages through patches; on a year they move the focus. Enter or
    /// space opens a year or a release.
    fn row_key_down(
        &mut self,
        ix: usize,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let Some(row) = self.rows.get(ix).cloned() else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let target = match (key, &row) {
            ("enter" | "space", ListRow::Year { group, .. }) => {
                self.toggle(group);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            ("enter" | "space", ListRow::Release(index)) => {
                let id = self.releases[*index].id.clone();
                self.select(&id, cx);
                cx.stop_propagation();
                return;
            }
            (
                "left",
                ListRow::Year {
                    group,
                    folded: false,
                    ..
                },
            )
            | (
                "right",
                ListRow::Year {
                    group,
                    folded: true,
                    ..
                },
            ) => {
                self.toggle(&group.clone());
                cx.notify();
                cx.stop_propagation();
                return;
            }
            ("down", ListRow::Release(_)) => (ix + 1..self.rows.len())
                .find(|next| matches!(self.rows[*next], ListRow::Release(_))),
            ("up", ListRow::Release(_)) => (0..ix)
                .rev()
                .find(|next| matches!(self.rows[*next], ListRow::Release(_))),
            ("down", _) => (ix + 1 < self.rows.len()).then_some(ix + 1),
            ("up", _) => ix.checked_sub(1),
            ("home", _) => (!self.rows.is_empty()).then_some(0),
            ("end", _) => self.rows.len().checked_sub(1),
            _ => return,
        };
        cx.stop_propagation();
        let Some(next) = target else {
            return;
        };
        if let (ListRow::Release(_), ListRow::Release(index)) = (&row, &self.rows[next]) {
            let id = self.releases[*index].id.clone();
            self.select(&id, cx);
        }
        let next_key = self.row_key(&self.rows[next].clone());
        self.list.scroll_to_item(next, ScrollStrategy::Nearest);
        self.focus_for(&next_key, cx).focus(window, cx);
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let loading = self.status == ChangelogStatus::Loading && self.releases.is_empty();
        let no_match = self.status == ChangelogStatus::Ready && self.rows.is_empty();
        // Fills its column, so the release list below has room to draw.
        widgets::panel(&colors)
            .flex_1()
            .p(colors.space(3))
            .gap(colors.space(2))
            .child(widgets::search_field(
                &self.search,
                "changelog.searchAria",
                &colors,
            ))
            .when_some(self.index_unavailable.clone(), |side, reason| {
                let core = self.core.clone();
                side.child(widgets::notice(
                    "game-index",
                    Tone::Info,
                    t("changelog.indexUnavailable"),
                    Some(reason),
                    Some(
                        widgets::action_button("game-index-retry", t("changelog.retry")).on_click(
                            move |_, _, cx| core.read(cx).dispatch(ChangelogCommand::Load),
                        ),
                    ),
                    &colors,
                ))
            })
            .when(loading, |side| {
                side.child(widgets::muted_line(t("changelog.loading"), cx).px(colors.space(2)))
            })
            .when(no_match, |side| {
                side.child(widgets::muted_line(t("changelog.noMatch"), cx).px(colors.space(2)))
            })
            .child(
                div()
                    .id("game-releases")
                    .role(Role::List)
                    .aria_label(t("changelog.releases"))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list(
                            "game-release-rows",
                            self.rows.len(),
                            cx.processor(|this, range, _, cx| this.render_rows(range, cx)),
                        )
                        .track_scroll(&self.list)
                        .flex_1()
                        .min_h_0(),
                    ),
            )
            .into_any_element()
    }

    fn head(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let Some(index) = self.releases.iter().position(|r| r.id == self.selected) else {
            return if self.status != ChangelogStatus::Ready {
                widgets::head_skeleton(&colors)
            } else {
                div().into_any_element()
            };
        };
        let selected = &self.releases[index];
        let newer = index.checked_sub(1).map(|i| self.releases[i].clone());
        let older = self.releases.get(index + 1).cloned();
        let title = if self.entry.is_some() {
            self.title.clone()
        } else {
            release_label(&selected.id)
        };
        let mut meta: Vec<AnyElement> = Vec::new();
        if !selected.is_rolling() {
            meta.push(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if is_patch(&selected.kind) {
                        colors.color("event-patch")
                    } else {
                        colors.text
                    })
                    .child(kind_label(&selected.kind))
                    .into_any_element(),
            );
        }
        let day = crate::datetime::long_date_of(iso_day(&selected.date), "");
        if !day.is_empty() {
            meta.push(div().child(day).into_any_element());
        } else if !selected.is_rolling() {
            meta.push(
                div()
                    .child(t("changelog.historical.dateUnknown"))
                    .into_any_element(),
            );
        }
        let step = |id: &'static str,
                    glyph: gpui_kit::component::Icon,
                    other: &Option<ChangelogRelease>,
                    dated_key: &str,
                    undated_key: &str| {
            let key = if !selected.date.is_empty()
                && other.as_ref().is_some_and(|o| !o.date.is_empty())
            {
                dated_key
            } else {
                undated_key
            };
            let label = t(key);
            let tooltip = match other {
                Some(other) => format!("{label}: {}", release_label(&other.id)),
                None => t(dated_key),
            };
            Step {
                id,
                icon: glyph,
                label,
                tooltip,
                enabled: other.is_some(),
            }
        };
        let core = self.core.clone();
        let newer_id = newer.as_ref().map(|r| r.id.clone());
        let older_id = older.as_ref().map(|r| r.id.clone());
        let open = move |id: Option<String>| -> StepAction {
            let core = core.clone();
            Box::new(move |_, cx| {
                if let Some(id) = &id {
                    core.read(cx)
                        .dispatch(ChangelogCommand::Select { id: id.clone() });
                }
            })
        };
        widgets::note_head(
            title,
            meta,
            [
                (
                    step(
                        "game-newer",
                        icon("chevronUp"),
                        &newer,
                        "changelog.newer",
                        "changelog.historical.previous",
                    ),
                    open(newer_id),
                ),
                (
                    step(
                        "game-older",
                        icon("chevronDown"),
                        &older,
                        "changelog.older",
                        "changelog.historical.next",
                    ),
                    open(older_id),
                ),
            ],
            (
                t("changelog.openOnSite"),
                super::text::openable_link(&selected.web_url),
            ),
            &colors,
        )
    }
}

impl ReaderHost for GamePanel {
    fn reader(&self) -> &NoteReader {
        &self.reader
    }

    fn reader_mut(&mut self) -> &mut NoteReader {
        &mut self.reader
    }

    fn core(&self) -> &Entity<Core> {
        &self.core
    }

    fn render_lead(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let jump = (!self.wide).then(|| note::jump_row(self, cx)).flatten();
        let selected = self.release(&self.selected).is_some();
        let loading = matches!(self.entry_status, ChangelogEntryStatus::Loading { .. })
            && self.entry.is_none();
        let failed = match &self.entry_status {
            ChangelogEntryStatus::Failed { reason } if self.entry.is_none() && selected => {
                Some(reason.clone())
            }
            _ => None,
        };
        let pick = !selected && self.status == ChangelogStatus::Ready;
        let id = self.selected.clone();
        div()
            .flex()
            .flex_col()
            .children(jump)
            .when(loading, |lead| {
                lead.child(
                    div()
                        .id("game-note-loading")
                        .role(Role::Status)
                        .aria_label(t("changelog.loadingNote"))
                        .pb(colors.space(4))
                        .child(widgets::skeleton(&[1.0, 0.9, 0.95, 0.4], 12., &colors)),
                )
            })
            .when_some(failed, |lead, reason| {
                let core = self.core.clone();
                lead.child(div().pb(colors.space(4)).child(widgets::notice(
                    "game-note-failed",
                    Tone::Error,
                    super::text::plain_error(&reason),
                    Some(reason),
                    Some(
                        widgets::action_button("game-note-retry", t("changelog.retry")).on_click(
                            move |_, _, cx| {
                                core.read(cx)
                                    .dispatch(ChangelogCommand::Select { id: id.clone() })
                            },
                        ),
                    ),
                    &colors,
                )))
            })
            .when(pick, |lead| {
                lead.child(widgets::muted_line(t("changelog.pick"), cx).pb(colors.space(4)))
            })
            .into_any_element()
    }
}

impl Render for GamePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        if let ChangelogStatus::Failed { reason } = &self.status {
            let core = self.core.clone();
            return widgets::panel(&colors)
                .flex_1()
                .child(widgets::empty_state(
                    "game",
                    t("changelog.failed.title"),
                    Some(
                        widgets::failure_line("game-failed-reason", reason, &colors)
                            .into_any_element(),
                    ),
                    Some(
                        widgets::action_button("game-failed-retry", t("changelog.retry")).on_click(
                            move |_, _, cx| core.read(cx).dispatch(ChangelogCommand::Load),
                        ),
                    ),
                    &colors,
                ))
                .into_any_element();
        }
        let workspace = widgets::workspace_width(window, cx);
        let stacked = widgets::is_stacked(window);
        let note_width = if stacked {
            workspace - 24.
        } else {
            workspace - 24. - widgets::SIDEBAR_WIDTH - 12.
        };
        let wide = note_width >= CONTENTS_FROM;
        if wide != self.wide {
            self.wide = wide;
            self.reader.remeasure_lead();
        }
        let sidebar = self.sidebar(cx);
        let head = self.head(cx);
        let body = note::note_body(self, wide, cx);
        div()
            .flex()
            .when(stacked, |layout| layout.flex_col())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(colors.space(4))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .when(stacked, |side| side.h(px(210.)).w_full())
                    .when(!stacked, |side| {
                        side.w(px(widgets::SIDEBAR_WIDTH)).flex_none()
                    })
                    .child(sidebar),
            )
            .child(
                widgets::panel(&colors)
                    .id("game-note")
                    .role(Role::Article)
                    .aria_label(self.title.clone())
                    .flex_1()
                    .child(head)
                    .child(body),
            )
            .into_any_element()
    }
}
