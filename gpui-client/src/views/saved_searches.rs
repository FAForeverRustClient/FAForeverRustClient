//! Saved searches, one dialog for the map, mod and replay vaults: the web's
//! `SavedSearches.tsx`. Save or overwrite under a name, Undo after a delete,
//! a filter over a long list, a summary under each name and the search on
//! screen marked. Each vault only says how its saved queries read
//! ([`Described`]) and how one is run again.

use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::Disableable;
use std::rc::Rc;

use faf_domain::state::{SearchPreset, SettingsCommand};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens};
use crate::views::maps::vault;

/// The same limits the settings store keeps (`browsing.rs`).
const MAX_NAME_CHARS: usize = 64;
const MAX_PER_LIST: usize = 64;
/// Past this many the list gets a filter field, as in the web.
const FILTER_FROM: usize = 8;

/// How one saved search reads in the list.
pub(in crate::views) struct Described {
    /// One line under the name.
    pub summary: String,
    /// Equal to the dialog's `signature` when it is the search on screen.
    pub signature: String,
    /// It cannot run now (a "Mine" search while signed out).
    pub disabled: bool,
}

type Describe = Rc<dyn Fn(&SearchPreset, &App) -> Option<Described>>;
type Apply = Rc<dyn Fn(&SearchPreset, &mut Window, &mut App) -> bool>;

type Shortcut = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a vault hands the dialog.
pub(in crate::views) struct Spec {
    /// The settings list the searches are kept under.
    pub list: &'static str,
    /// The search on screen, as Save stores it.
    pub current: String,
    /// The search on screen as [`Described::signature`] reads.
    pub signature: String,
    /// `None` for a saved query this vault cannot read; it is left out.
    pub describe: Describe,
    /// Run a saved search; `false` leaves the dialog open.
    pub apply: Apply,
    pub shortcut: Option<(&'static str, Shortcut)>,
}

impl Spec {
    pub(in crate::views) fn new(
        list: &'static str,
        current: String,
        signature: String,
        describe: impl Fn(&SearchPreset, &App) -> Option<Described> + 'static,
        apply: impl Fn(&SearchPreset, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        Self {
            list,
            current,
            signature,
            describe: Rc::new(describe),
            apply: Rc::new(apply),
            shortcut: None,
        }
    }
}

/// The trigger's label: "Saved searches", with the count once there are any.
fn label(core: &Entity<Core>, list: &str, cx: &App) -> SharedString {
    let count = core.read(cx).read(|state| {
        state
            .settings
            .browsing
            .search_presets
            .iter()
            .filter(|preset| preset.list == list)
            .count()
    });
    match count {
        0 => crate::i18n::label("replays.search.presets"),
        count => t_args(
            "replays.search.presetsCount",
            &[("count", &count.to_string())],
        )
        .into(),
    }
}

/// Whether `list` holds a saved search the one on screen could match. Putting
/// the search on screen in words costs more than asking.
pub(in crate::views) fn any(core: &Entity<Core>, list: &str, cx: &App) -> bool {
    core.read(cx).read(|state| {
        let presets = &state.settings.browsing.search_presets;
        presets.iter().any(|preset| preset.list == list)
    })
}

/// The trigger every vault draws: the star, the count, and the hint.
pub(in crate::views) fn trigger(
    id: impl Into<ElementId>,
    core: &Entity<Core>,
    list: &str,
    // The search on screen as Save would store it, to mark the saved one.
    current: Option<&str>,
    // Without room for its words it is the star alone.
    worded: bool,
    cx: &App,
) -> crate::controls::Button {
    let active = current.and_then(|current| {
        core.read(cx).read(|state| {
            let presets = &state.settings.browsing.search_presets;
            presets
                .iter()
                .find(|preset| preset.list == list && preset.query == current)
                .map(|preset| preset.name.clone())
        })
    });
    let colors = tokens(cx);
    let label = label(core, list, cx);
    let button = if worded {
        vault::button_text(id, label)
    } else {
        crate::controls::button(id)
            .w(vault::FIELD_HEIGHT)
            .accessibility_label(label)
    };
    button
        .h(vault::FIELD_HEIGHT)
        .icon(icon("star").size(px(15.)))
        .when(active.is_some(), |button| {
            button
                .border_color(colors.border_strong)
                .bg(crate::theme::color_mix(
                    colors.accent,
                    0.08,
                    colors.surface_raised,
                ))
        })
        .tooltip(active.map_or_else(
            || t("replays.search.presetsHint"),
            |name| t_args("replays.search.presetsActiveHint", &[("name", &name)]),
        ))
}

pub(in crate::views) fn open(core: Entity<Core>, spec: Spec, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| SavedSearches::new(core, spec, window, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        dialog
            .title(t("replays.search.presets"))
            .width((window.viewport_size().width - px(32.)).clamp(px(240.), px(520.)))
            .child(view.clone())
    });
}

/// A saved vault search under its name, as the web's `VaultSavedSearches`
/// writes it: the preset, the name searched for, and "Sign in" when a "Mine"
/// search cannot run.
pub(in crate::views) fn vault_summary(preset: &str, search: &str, disabled: bool) -> String {
    let mut line = preset.to_owned();
    if !search.is_empty() {
        line.push_str(": ");
        line.push_str(search);
    }
    if disabled {
        line.push_str(" \u{b7} ");
        line.push_str(&t("auth.signIn"));
    }
    line
}

fn presets(core: &Entity<Core>, list: &str, cx: &App) -> Vec<SearchPreset> {
    core.read(cx).read(|state| {
        state
            .settings
            .browsing
            .search_presets
            .iter()
            .filter(|preset| preset.list == list)
            .cloned()
            .collect()
    })
}

/// The saved search a name would overwrite: names match without regard to
/// case or the spaces around them.
fn overwrite_target<'a>(presets: &'a [SearchPreset], name: &str) -> Option<&'a SearchPreset> {
    if name.is_empty() {
        return None;
    }
    let wanted = name.to_lowercase();
    presets
        .iter()
        .find(|preset| preset.name.trim().to_lowercase() == wanted)
}

/// Whether a search matches the filter, by name or summary.
fn matches_filter(name: &str, summary: &str, needle: &str) -> bool {
    needle.is_empty()
        || name.to_lowercase().contains(needle)
        || summary.to_lowercase().contains(needle)
}

/// The name typed, trimmed and cut to what the store keeps.
fn draft_name(raw: &str) -> String {
    raw.trim().chars().take(MAX_NAME_CHARS).collect()
}

struct SavedSearches {
    core: Entity<Core>,
    spec: Spec,
    name: Entity<InputState>,
    filter: Entity<InputState>,
    /// The search the last delete removed, until the dialog closes: the
    /// delete button sits beside the row's run button, and one slip lost a
    /// search.
    removed: Option<SearchPreset>,
    _subscriptions: [Subscription; 3],
}

impl SavedSearches {
    fn new(core: Entity<Core>, spec: Spec, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = vault::input(window, cx, "replays.search.presetsNamePlaceholder", "");
        let filter = vault::input(window, cx, "replays.search.presetsFilter", "");
        let typed = cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, source, event, window, cx| match event {
                InputEvent::PressEnter { .. }
                    if source.update(cx, |input, cx| {
                        input.marked_text_range(window, cx).is_none()
                    }) =>
                {
                    this.save(window, cx);
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );
        let filtered = cx.subscribe(&filter, |_: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let stored = cx.subscribe(&core, |_: &mut Self, _, event: &StateChanged, cx| {
            if event.touches(Slice::Settings) || event.touches(Slice::Auth) {
                cx.notify();
            }
        });
        Self {
            core,
            spec,
            name,
            filter,
            removed: None,
            _subscriptions: [typed, filtered, stored],
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = draft_name(&self.name.read(cx).value());
        let presets = presets(&self.core, self.spec.list, cx);
        if name.is_empty()
            || (presets.len() >= MAX_PER_LIST && overwrite_target(&presets, &name).is_none())
        {
            return;
        }
        self.store(name, self.spec.current.clone(), cx);
        self.name
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.removed = None;
        cx.notify();
    }

    fn store(&self, name: String, query: String, cx: &App) {
        self.core
            .read(cx)
            .dispatch(SettingsCommand::SaveSearchPreset {
                preset: SearchPreset {
                    list: self.spec.list.to_owned(),
                    name,
                    query,
                },
            });
    }

    fn delete(&mut self, preset: &SearchPreset, cx: &mut Context<Self>) {
        self.core
            .read(cx)
            .dispatch(SettingsCommand::DeleteSearchPreset {
                list: preset.list.clone(),
                name: preset.name.clone(),
            });
        self.removed = Some(preset.clone());
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(preset) = self.removed.take() {
            self.store(preset.name, preset.query, cx);
            cx.notify();
        }
    }
}

impl Render for SavedSearches {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let presets = presets(&self.core, self.spec.list, cx);
        let name = draft_name(&self.name.read(cx).value());
        let overwrite = overwrite_target(&presets, &name).map(|preset| preset.name.clone());
        let can_save = !name.is_empty() && (overwrite.is_some() || presets.len() < MAX_PER_LIST);
        let entries: Vec<_> = presets
            .iter()
            .filter_map(|preset| Some((preset, (self.spec.describe)(preset, cx)?)))
            .collect();
        let needle = self.filter.read(cx).value().trim().to_lowercase();
        let shown: Vec<_> = entries
            .iter()
            .filter(|(preset, described)| matches_filter(&preset.name, &described.summary, &needle))
            .collect();

        let save_row = div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.name)
                        .small()
                        .min_h(px(32.))
                        .bg(colors.bg)
                        .text_size(crate::text_scale::body())
                        .aria_label(t("replays.search.presetsNameAria")),
                ),
            )
            .child(
                vault::button(
                    "saved-search-save",
                    if overwrite.is_some() {
                        "replays.search.presetsOverwrite"
                    } else {
                        "replays.search.presetsSave"
                    },
                )
                .primary()
                .disabled(!can_save)
                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            );
        let note = |text: String| {
            div()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(colors.muted)
                .child(text)
        };

        let list = if entries.is_empty() {
            note(t("replays.search.presetsEmpty")).into_any_element()
        } else {
            let rows = shown
                .iter()
                .enumerate()
                .map(|(index, (preset, described))| {
                    let active = described.signature == self.spec.signature;
                    let run = (*preset).clone();
                    let remove = (*preset).clone();
                    let delete_label = t_args(
                        "replays.search.presetsDeleteAria",
                        &[("name", &preset.name)],
                    );
                    div()
                        .id(("saved-search-row", index))
                        .flex()
                        .items_center()
                        .gap(colors.space(1))
                        .rounded(colors.radius("sm"))
                        .when(active, |row| row.bg(colors.surface_raised))
                        .child(
                            div()
                                .id(("saved-search-run", index))
                                .role(Role::Button)
                                .aria_label(format!("{}: {}", preset.name, described.summary))
                                .when(active, |button| button.aria_selected(true))
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .px(colors.space(2))
                                .py(px(6.))
                                .rounded(colors.radius("sm"))
                                .when(described.disabled, |button| button.opacity(0.5))
                                .when(!described.disabled, |button| {
                                    button
                                        .cursor_pointer()
                                        .hover(|style| style.bg(colors.surface_hover))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if (this.spec.apply)(&run, window, cx) {
                                                window.close_dialog(cx);
                                            }
                                        }))
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(colors.space(2))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(colors.text)
                                                .child(preset.name.clone()),
                                        )
                                        .when(active, |head| {
                                            head.child(icon("check").size(px(14.)).flex_none())
                                        }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_size(px(12.))
                                        .line_height(px(18.))
                                        .text_color(colors.muted)
                                        .child(described.summary.clone()),
                                ),
                        )
                        .child(
                            crate::controls::button(("saved-search-delete", index))
                                .ghost()
                                .size(px(32.))
                                .icon(icon("trash").size(px(14.)))
                                .accessibility_label(delete_label.clone())
                                .tooltip(delete_label)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.delete(&remove, cx)),
                                ),
                        )
                });
            div()
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .when(entries.len() > FILTER_FROM, |list| {
                    list.child(
                        Input::new(&self.filter)
                            .small()
                            .min_h(px(32.))
                            .bg(colors.bg)
                            .text_size(crate::text_scale::body())
                            .aria_label(t("replays.search.presetsFilter")),
                    )
                })
                .child(if shown.is_empty() {
                    note(t("replays.search.presetsNoMatch")).into_any_element()
                } else {
                    div()
                        .id("saved-search-list")
                        .max_h(px(336.))
                        .overflow_y_scrollbar()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(rows)
                        .into_any_element()
                })
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .children(self.spec.shortcut.clone().map(|(key, run)| {
                crate::controls::button("saved-search-shortcut")
                    .label(t(key))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        run(window, cx);
                    })
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(2))
                    .child(save_row)
                    .children(overwrite.map(|name| {
                        note(t_args(
                            "replays.search.presetsWillOverwrite",
                            &[("name", &name)],
                        ))
                    }))
                    .children(self.removed.as_ref().map(|preset| {
                        div()
                            .id("saved-search-removed")
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .role(Role::Status)
                            .child(note(t_args(
                                "replays.search.presetsDeleted",
                                &[("name", &preset.name)],
                            )))
                            .child(
                                crate::controls::button("saved-search-undo")
                                    .ghost()
                                    .small()
                                    .label(t("replays.search.presetsUndo"))
                                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                            )
                    })),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    fn preset(name: &str) -> SearchPreset {
        SearchPreset {
            list: "maps.vault".into(),
            name: name.into(),
            query: "{}".into(),
        }
    }

    #[test]
    fn a_name_overwrites_the_search_it_matches_without_regard_to_case() {
        let presets = [preset(" Ranked 1v1 "), preset("Mine")];
        assert_eq!(
            overwrite_target(&presets, "ranked 1V1").map(|p| p.name.as_str()),
            Some(" Ranked 1v1 ")
        );
        assert!(overwrite_target(&presets, "").is_none());
        assert!(overwrite_target(&presets, "Ranked").is_none());
    }

    #[test]
    fn names_are_trimmed_and_cut_to_what_the_store_keeps() {
        assert_eq!(draft_name("  Setons  "), "Setons");
        assert_eq!(draft_name(&"é".repeat(80)).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn the_filter_reads_names_and_summaries() {
        assert!(matches_filter("Weekend", "Highest rated: setons", "setons"));
        assert!(matches_filter("Weekend", "", "week"));
        assert!(!matches_filter("Weekend", "Newest", "setons"));
        assert!(matches_filter("Weekend", "Newest", ""));
    }
}
