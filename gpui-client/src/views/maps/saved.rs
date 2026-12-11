use faf_domain::state::SearchPreset;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable, WindowExt};
use gpui_kit::prelude::*;
use serde_json::json;

use super::*;

impl MapsView {
    pub(super) fn open_saved_searches(&self, window: &mut Window, cx: &mut Context<Self>) {
        let mut draft = self.filters[0].clone();
        self.forms[0].apply(&mut draft, cx);
        let query = json!({
            "version": 1,
            "category": draft.preset.value(),
            "filters": draft.encode(true),
        })
        .to_string();
        let parent = cx.entity();
        let core = self.core.clone();
        let editor = cx.new(|cx| {
            let name = vault::input(window, cx, "replays.search.presetsNamePlaceholder", "");
            let input = cx.subscribe_in(
                &name,
                window,
                |editor: &mut SavedMapSearches, source, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. })
                        && source.update(cx, |input, cx| {
                            input.marked_text_range(window, cx).is_none()
                        })
                    {
                        editor.save(window, cx);
                    }
                    cx.notify();
                },
            );
            let updates = cx.subscribe(&core, |_, _, event: &StateChanged, cx| {
                if event.touches(Slice::Settings) {
                    cx.notify();
                }
            });
            SavedMapSearches {
                parent,
                core,
                name,
                query,
                _subscriptions: [input, updates],
            }
        });
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title(t("replays.search.presets"))
                .width(window.viewport_size().width.min(px(500.)) - px(32.))
                .child(editor.clone())
        });
    }
}

struct SavedMapSearches {
    parent: Entity<MapsView>,
    core: Entity<Core>,
    name: Entity<InputState>,
    query: String,
    _subscriptions: [Subscription; 2],
}

impl SavedMapSearches {
    fn list(&self, cx: &App) -> Vec<SearchPreset> {
        self.core.read(cx).read(|state| {
            state
                .settings
                .browsing
                .search_presets
                .iter()
                .filter(|preset| preset.list == FILTER_KEYS[0])
                .cloned()
                .collect()
        })
    }

    fn save(&self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        self.core
            .read(cx)
            .dispatch(SettingsCommand::SaveSearchPreset {
                preset: SearchPreset {
                    list: FILTER_KEYS[0].into(),
                    name,
                    query: self.query.clone(),
                },
            });
        self.name
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn run(&self, filters: &Filters, window: &mut Window, cx: &mut Context<Self>) {
        self.parent.update(cx, |view, cx| {
            if filters.preset == Preset::Mine && view.player_id.is_none() {
                return;
            }
            view.forms[0].restore(filters, window, cx);
            view.filters[0] = filters.clone();
            view.persist_preset_sort(Some(filters.preset), filters.sort.value(), cx);
            view.navigate_page(1, window, cx);
            view.store_filters(cx);
        });
        window.close_dialog(cx);
    }
}

impl Render for SavedMapSearches {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let presets = self.list(cx);
        let name = self.name.read(cx).value().trim().to_string();
        let overwrite = presets
            .iter()
            .any(|preset| preset.name.eq_ignore_ascii_case(&name));
        let can_use_own = self.parent.read(cx).player_id.is_some();
        let row = div()
            .flex()
            .gap(colors.space(2))
            .items_center()
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.name)
                        .small()
                        .min_h(px(32.))
                        .text_size(crate::text_scale::body())
                        .aria_label(t("replays.search.presetsNameAria")),
                ),
            )
            .child(
                vault::button(
                    "maps-save-search",
                    if overwrite {
                        "replays.search.presetsOverwrite"
                    } else {
                        "replays.search.presetsSave"
                    },
                )
                .primary()
                .disabled(name.is_empty())
                .on_click(cx.listener(|editor, _, window, cx| editor.save(window, cx))),
            );
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(row)
            .when(overwrite, |node| {
                node.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t_args(
                            "replays.search.presetsWillOverwrite",
                            &[("name", &name)],
                        )),
                )
            })
            .when(presets.is_empty(), |node| {
                node.child(
                    div()
                        .text_size(px(13.))
                        .text_color(colors.muted)
                        .child(t("replays.search.presetsEmpty")),
                )
            })
            .child(
                div()
                    .id("maps-saved-searches-list")
                    .max_h(px(250.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(colors.space(1))
                    .children(presets.into_iter().enumerate().map(|(index, preset)| {
                        let filters = Filters::from_saved(&preset.query);
                        let disabled = filters
                            .as_ref()
                            .is_none_or(|filters| filters.preset == Preset::Mine && !can_use_own);
                        let name = preset.name.clone();
                        let delete = t_args("replays.search.presetsDeleteAria", &[("name", &name)]);
                        div()
                            .id(("maps-saved-search-row", index))
                            .flex()
                            .gap(colors.space(2))
                            .child(
                                div().flex_1().min_w_0().child(
                                    vault::button(
                                        "maps-use-saved-search",
                                        "designSystem.searchPanel.search",
                                    )
                                    .label(preset.name)
                                    .disabled(disabled)
                                    .on_click(cx.listener(
                                        move |editor, _, window, cx| {
                                            if let Some(filters) = &filters {
                                                editor.run(filters, window, cx);
                                            }
                                        },
                                    )),
                                ),
                            )
                            .child(
                                vault::button("maps-delete-saved-search", "replays.tags.delete")
                                    .ghost()
                                    .accessibility_label(delete)
                                    .on_click(cx.listener(move |editor, _, _, cx| {
                                        editor.core.read(cx).dispatch(
                                            SettingsCommand::DeleteSearchPreset {
                                                list: FILTER_KEYS[0].into(),
                                                name: name.clone(),
                                            },
                                        );
                                    })),
                            )
                    })),
            )
    }
}
