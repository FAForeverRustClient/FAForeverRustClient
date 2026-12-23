//! This client's own releases, read the same way as a game patch: the
//! releases in a list, one release's note beside it with its categories as
//! the contents. Which release is open is the core's
//! (`nav.changelog_client_version`). Ported from `ClientReleasesView.tsx`.

use std::collections::HashMap;

use faf_domain::state::{
    ClientReleaseNotes, ClientReleaseNotesStatus, ClientUpdateCommand, NavCommand,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::note::{self, as_sections, note_text, NoteReader, ReaderHost, CONTENTS_FROM};
use super::text::openable_link;
use super::widgets::{self, BadgeTone, Step, StepAction, Tone};
use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens, Tokens};

const SEARCH_KEY: &str = "changelog.clientSearch";

/// How a release is named, the way the status bar names the build.
fn version_label(version: &str) -> String {
    format!("v{version}")
}

pub struct ClientPanel {
    core: Entity<Core>,
    reader: NoteReader,
    search: Entity<InputState>,
    query: String,
    notes: Vec<ClientReleaseNotes>,
    /// Each release's words, lower case, for the search.
    searchable: Vec<String>,
    status: ClientReleaseNotesStatus,
    installed: String,
    offered: Option<String>,
    chosen: Option<String>,
    filtered: Vec<usize>,
    list: ListState,
    focus: HashMap<String, FocusHandle>,
    listed_selection: String,
    wide: bool,
    _subscriptions: [Subscription; 2],
}

impl ClientPanel {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = core.read(cx).read(|state| {
            widgets::stored_filter(state, SEARCH_KEY)
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default()
        });
        let query = saved.trim().to_lowercase();
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("changelog.client.searchPlaceholder"))
                .default_value(saved)
        });
        let search_subscription = cx.subscribe_in(&search, window, |this, state, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                let value = state.read(cx).value().to_string();
                this.query = value.trim().to_lowercase();
                widgets::remember_search(&this.core, SEARCH_KEY, value, cx);
                this.filter();
                cx.notify();
            }
        });
        let core_subscription =
            cx.subscribe_in(&core, window, |this, _, event: &StateChanged, _, cx| {
                if [Slice::ClientUpdate, Slice::Nav, Slice::Session]
                    .into_iter()
                    .any(|slice| event.touches(slice))
                {
                    this.refresh(cx);
                }
            });
        let mut panel = Self {
            core,
            reader: NoteReader::new("client"),
            search,
            query,
            notes: Vec::new(),
            searchable: Vec::new(),
            status: ClientReleaseNotesStatus::Idle,
            installed: String::new(),
            offered: None,
            chosen: None,
            filtered: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(100.)).measure_all(),
            focus: HashMap::new(),
            listed_selection: String::new(),
            wide: false,
            _subscriptions: [search_subscription, core_subscription],
        };
        panel.refresh(cx);
        panel
    }

    pub fn forget_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.query.clear();
        self.filter();
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let changed = self.core.read(cx).read(|state| {
            let update = &state.client_update;
            // The update check reports the running version; before it has
            // run, the version the backend announced itself with is the same
            // build.
            self.installed = if update.current_version.is_empty() {
                state.session.backend_version.clone()
            } else {
                update.current_version.clone()
            };
            self.offered = update
                .release
                .as_ref()
                .map(|release| release.version.clone());
            self.chosen = state.nav.changelog_client_version.clone();
            self.status = update.notes_status.clone();
            if self.notes != update.notes {
                self.notes = update.notes.clone();
                true
            } else {
                false
            }
        });
        if changed {
            self.searchable = self
                .notes
                .iter()
                .map(|note| {
                    format!(
                        "{}\n{}",
                        version_label(&note.version),
                        note_text(&note.blocks)
                    )
                    .to_lowercase()
                })
                .collect();
        }
        self.filter();
        let selection = self
            .selected()
            .map(|index| self.notes[index].version.clone());
        match selection {
            Some(version) => {
                let index = self.selected().unwrap_or(0);
                let blocks = as_sections(&self.notes[index].blocks);
                self.reader.set_note(
                    &version,
                    blocks,
                    false,
                    &t("changelog.historicalBalance"),
                    cx,
                );
            }
            None => self.reader.clear(""),
        }
        let selection = self.selection();
        if self.listed_selection != selection {
            if let Some(row) = self
                .filtered
                .iter()
                .position(|index| self.notes[*index].version == selection)
            {
                self.list.scroll_to_reveal_item(row);
            }
            self.listed_selection = selection;
        }
        self.reader.remeasure_lead();
        cx.notify();
    }

    fn filter(&mut self) {
        let filtered: Vec<usize> = (0..self.notes.len())
            .filter(|index| {
                self.query.is_empty()
                    || self
                        .searchable
                        .get(*index)
                        .is_some_and(|text| text.contains(&self.query))
            })
            .collect();
        if self.filtered != filtered || self.list.item_count() != filtered.len() {
            let top = self.list.logical_scroll_top();
            self.list.reset(filtered.len());
            if top.item_ix < filtered.len() {
                self.list.scroll_to(top);
            }
            self.filtered = filtered;
        }
    }

    /// The release asked for, or the newest when none was or when the one
    /// asked for is not in the list.
    fn selected(&self) -> Option<usize> {
        self.chosen
            .as_ref()
            .and_then(|chosen| self.notes.iter().position(|note| &note.version == chosen))
            .or((!self.notes.is_empty()).then_some(0))
    }

    fn selection(&self) -> String {
        self.selected()
            .map(|index| self.notes[index].version.clone())
            .unwrap_or_default()
    }

    fn select(&self, version: &str, cx: &App) {
        self.core
            .read(cx)
            .dispatch(NavCommand::SelectChangelogClientRelease {
                version: version.to_string(),
            });
    }

    fn tags(&self, note: &ClientReleaseNotes, colors: &Tokens) -> Vec<AnyElement> {
        let mut tags = Vec::new();
        if note.version == self.installed {
            tags.push(
                widgets::badge(t("changelog.client.installed"), BadgeTone::Ok, colors)
                    .into_any_element(),
            );
        }
        if self.offered.as_deref() == Some(note.version.as_str()) {
            tags.push(
                widgets::badge(
                    t("changelog.client.updateAvailable"),
                    BadgeTone::Accent,
                    colors,
                )
                .into_any_element(),
            );
        }
        if note.pre_release {
            tags.push(
                widgets::badge(t("changelog.client.preRelease"), BadgeTone::Neutral, colors)
                    .into_any_element(),
            );
        }
        tags
    }

    fn focus_for(&mut self, version: &str, cx: &mut Context<Self>) -> FocusHandle {
        self.focus
            .entry(version.to_string())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    fn render_row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let selection = self.selection();
        let selected_row = self
            .filtered
            .iter()
            .position(|index| self.notes[*index].version == selection);
        let Some(&note_index) = self.filtered.get(ix) else {
            return div().into_any_element();
        };
        let Some(note) = self.notes.get(note_index).cloned() else {
            return div().into_any_element();
        };
        let current = note.version == selection;
        let tab_stop = selected_row.map_or(ix == 0, |row| row == ix);
        let focus = self.focus_for(&note.version, cx).tab_stop(tab_stop);
        let date = note
            .published_at
            .as_deref()
            .map(|value| crate::datetime::short_date_of(value, ""))
            .unwrap_or_default();
        let label = [version_label(&note.version), date.clone()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let version = note.version.clone();
        let tags = self.tags(&note, &colors);
        let has_tags = !tags.is_empty();
        // `.changelog-release.is-client`: two-line layout with version and
        // date on line one, and install/update/pre-release tags underneath.
        div()
            .w_full()
            .when(ix > 0, |wrap| wrap.pt(px(1.)))
            .child(
                widgets::list_row(
                    SharedString::from(format!("client-row-{}", note.version)),
                    label,
                    current,
                    &focus,
                    &colors,
                )
                .flex_col()
                .items_stretch()
                .gap(px(4.))
                .py(px(6.))
                .px(colors.space(2))
                .text_color(colors.text)
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap(colors.space(2))
                        .child(div().flex_none().child(version_label(&note.version)))
                        .when(!date.is_empty(), |line| {
                            line.child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .text_color(colors.subtle)
                                    .child(date),
                            )
                        }),
                )
                .when(has_tags, |row| {
                    row.child(div().flex().flex_wrap().gap(px(4.)).children(tags))
                })
                .on_click({
                    let version = version.clone();
                    cx.listener(move |this, _, _, cx| this.select(&version, cx))
                })
                .on_key_down(cx.listener(
                    move |this, event: &KeyDownEvent, window, cx| {
                        this.row_key_down(ix, event, window, cx)
                    },
                )),
            )
            .into_any_element()
    }

    /// Up and down walk the list and open what they land on.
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
        let last = self.filtered.len().saturating_sub(1);
        let next = match event.keystroke.key.as_str() {
            "down" => (ix + 1).min(last),
            "up" => ix.saturating_sub(1),
            "home" => 0,
            "end" => last,
            "enter" | "space" => ix,
            _ => return,
        };
        cx.stop_propagation();
        let Some(index) = self.filtered.get(next).copied() else {
            return;
        };
        let version = self.notes[index].version.clone();
        self.select(&version, cx);
        self.list.scroll_to_reveal_item(next);
        self.focus_for(&version, cx).focus(window, cx);
    }

    fn sidebar(&mut self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let loading = self.status != ClientReleaseNotesStatus::Ready;
        let pad = if compact {
            colors.space(2)
        } else {
            colors.space(3)
        };
        // Fills its column, so the release list below has room to draw.
        widgets::panel(&colors)
            .flex_1()
            .p(pad)
            .gap(if compact {
                colors.space(1)
            } else {
                colors.space(2)
            })
            .child(widgets::search_field(
                &self.search,
                "changelog.client.searchAria",
                &colors,
            ))
            .when(loading, |side| {
                side.child(widgets::list_note(t("changelog.client.loading"), &colors))
            })
            .when(!loading && self.filtered.is_empty(), |side| {
                side.child(widgets::list_note(t("changelog.client.noMatch"), &colors))
            })
            .child(
                div()
                    .id("client-releases")
                    .role(Role::List)
                    .aria_label(t("changelog.client.releases"))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .mr(-pad)
                    .min_h_0()
                    .child(
                        crate::scrollbars::measured(
                            self.list.clone(),
                            list(
                                self.list.clone(),
                                cx.processor(|this, ix, _, cx| this.render_row(ix, cx)),
                            )
                            .flex_1()
                            .min_h_0(),
                        )
                        .with_gutter(),
                    ),
            )
            .into_any_element()
    }

    fn head(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let Some(index) = self.selected() else {
            return widgets::head_skeleton(&colors);
        };
        let note = &self.notes[index];
        let newer = index.checked_sub(1).map(|i| self.notes[i].version.clone());
        let older = self.notes.get(index + 1).map(|note| note.version.clone());
        let mut meta = self.tags(note, &colors);
        if let Some(day) = note
            .published_at
            .as_deref()
            .map(|value| crate::datetime::long_date_of(value, ""))
            .filter(|day| !day.is_empty())
        {
            meta.push(div().child(day).into_any_element());
        }
        let step = |id: &'static str,
                    glyph: gpui_kit::component::Icon,
                    other: &Option<String>,
                    key: &str| Step {
            id,
            icon: glyph,
            label: t(key),
            tooltip: match other {
                Some(version) => format!("{}: {}", t(key), version_label(version)),
                None => t(key),
            },
            enabled: other.is_some(),
        };
        let open = |version: Option<String>| -> StepAction {
            let core = self.core.clone();
            Box::new(move |_, cx| {
                if let Some(version) = &version {
                    core.read(cx)
                        .dispatch(NavCommand::SelectChangelogClientRelease {
                            version: version.clone(),
                        });
                }
            })
        };
        widgets::note_head(
            t_args("changelog.client.title", &[("version", &note.version)]),
            meta,
            [
                (
                    step(
                        "client-newer",
                        icon("chevronUp"),
                        &newer,
                        "changelog.client.newer",
                    ),
                    open(newer.clone()),
                ),
                (
                    step(
                        "client-older",
                        icon("chevronDown"),
                        &older,
                        "changelog.client.older",
                    ),
                    open(older.clone()),
                ),
            ],
            (
                t("changelog.client.openOnGithub"),
                openable_link(&note.notes_url),
            ),
            compact,
            &colors,
        )
    }
}

impl ReaderHost for ClientPanel {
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
        let selected = self.selected();
        let loading = self.status != ClientReleaseNotesStatus::Ready && selected.is_none();
        // Every release before the changelog snippets was published with
        // nothing but the installer line, which the parser drops.
        let empty_note = selected
            .map(|index| &self.notes[index])
            .filter(|note| note.blocks.is_empty())
            .map(|note| note.notes_url.clone());
        div()
            .flex()
            .flex_col()
            .children(jump)
            .when(loading, |lead| {
                lead.child(
                    div()
                        .id("client-note-loading")
                        .role(Role::Status)
                        .aria_label(t("changelog.client.loadingNote"))
                        .pb(colors.space(4))
                        .child(widgets::note_skeleton(&colors)),
                )
            })
            .when_some(empty_note, |lead, url| {
                let target = openable_link(&url);
                lead.child(div().pb(colors.space(4)).child(widgets::notice(
                    "client-no-notes",
                    Tone::Info,
                    t("changelog.client.noNotes"),
                    None,
                    target.map(|target| {
                        widgets::action_button(
                            "client-no-notes-open",
                            t("changelog.client.openOnGithub"),
                        )
                        .on_click(move |_, _, cx| cx.open_url(&target))
                    }),
                    &colors,
                )))
            })
            .into_any_element()
    }
}

impl Render for ClientPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let core = self.core.clone();
        // A list already on screen is never replaced by a failure (the core
        // keeps it), so a failure here means there is nothing to show.
        if let ClientReleaseNotesStatus::Failed { reason } = &self.status {
            return widgets::panel(&colors)
                .flex_1()
                .child(widgets::empty_state(
                    "client",
                    t("changelog.client.failed.title"),
                    Some(
                        widgets::failure_line("client-failed-reason", reason, &colors)
                            .into_any_element(),
                    ),
                    Some(
                        widgets::empty_action_button("client-failed-retry", t("changelog.retry"))
                            .on_click(move |_, _, cx| {
                                core.read(cx).dispatch(ClientUpdateCommand::LoadNotes)
                            }),
                    ),
                    &colors,
                ))
                .into_any_element();
        }
        if self.status == ClientReleaseNotesStatus::Ready && self.notes.is_empty() {
            return widgets::panel(&colors)
                .flex_1()
                .child(widgets::empty_state(
                    "client",
                    t("changelog.client.empty"),
                    None,
                    None,
                    &colors,
                ))
                .into_any_element();
        }
        let stacked = widgets::is_stacked(window);
        let compact = widgets::is_compact_height(window);
        let wide = widgets::note_width(window, cx) >= CONTENTS_FROM;
        if wide != self.wide {
            self.wide = wide;
            self.reader.remeasure_lead();
        }
        let sidebar = self.sidebar(compact, cx);
        let head = self.head(compact, cx);
        let body = note::note_body(self, wide, cx);
        let title = self
            .selected()
            .map(|index| {
                t_args(
                    "changelog.client.title",
                    &[("version", &self.notes[index].version)],
                )
            })
            .unwrap_or_else(|| t("changelog.client.releases"));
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
                    .when(stacked, |side| {
                        side.h(px(if compact { 128. } else { 210. })).w_full()
                    })
                    .when(!stacked, |side| {
                        side.w(px(widgets::SIDEBAR_WIDTH)).flex_none()
                    })
                    .child(sidebar),
            )
            .child(
                widgets::panel(&colors)
                    .id("client-note")
                    .role(Role::Article)
                    .aria_label(title)
                    .flex_1()
                    .child(head)
                    .child(body),
            )
            .into_any_element()
    }
}
