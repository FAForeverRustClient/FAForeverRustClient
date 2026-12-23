use crate::checkbox::CheckboxText;
use gpui_kit::component::scroll::ScrollableElement;
use std::ops::Range;

use faf_domain::state::mods::{ModPreset, ModType};
use gpui_kit::component::popover::Popover;

use super::*;

pub(super) struct ModPicker {
    kind: ModType,
    presets_open: bool,
    pub search: Entity<InputState>,
    pub held: HashMap<String, bool>,
}

impl ModPicker {
    pub fn new(search: String, window: &mut Window, cx: &mut App) -> Self {
        Self {
            kind: ModType::Ui,
            presets_open: false,
            search: new_input(window, cx, "lobby.host.searchModsPlaceholder", search),
            held: HashMap::new(),
        }
    }
}

fn matching_mods(
    mods: &[InstalledMod],
    kind: ModType,
    query: &str,
    held: &HashMap<String, bool>,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let kind_label = match kind {
        ModType::Ui => "ui",
        ModType::Sim => "sim",
    };
    let mut indices = mods
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            entry.mod_type == kind
                && (query == kind_label || entry.display_name.to_lowercase().contains(&query))
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    indices.sort_by_cached_key(|&index| {
        let entry = &mods[index];
        let enabled = held.get(&entry.uid).copied().unwrap_or(entry.enabled);
        (
            !enabled,
            entry.display_name.to_lowercase(),
            entry.uid.clone(),
        )
    });
    indices
}

fn active_uids(mods: &[InstalledMod], affected: &HashSet<String>, enabled: bool) -> Vec<String> {
    mods.iter()
        .filter(|entry| {
            if affected.contains(&entry.uid) {
                enabled
            } else {
                entry.enabled
            }
        })
        .map(|entry| entry.uid.clone())
        .collect()
}

impl HostEditor {
    pub(super) fn mods(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let indices = matching_mods(
            &self.mods,
            self.mod_picker.kind,
            &self.mod_picker.search.read(cx).value(),
            &self.mod_picker.held,
        );
        let visible = indices.len();
        let active = self.mods.iter().filter(|entry| entry.enabled).count();
        let whole_count = self.mods.len();
        let can_enable = indices.iter().any(|&index| !self.mods[index].enabled);
        let can_disable = indices.iter().any(|&index| self.mods[index].enabled);
        let affected: HashSet<_> = indices
            .iter()
            .map(|&index| self.mods[index].uid.clone())
            .collect();
        let enable = affected.clone();
        let weak = cx.weak_entity();
        dialog::host_column(&colors)
            .h_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(1))
                    .child(dialog::column_title("lobby.host.mods", "mods", &colors))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(t_args(
                                "lobby.host.modCount",
                                &[
                                    ("active", &active.to_string()),
                                    ("installed", &whole_count.to_string()),
                                ],
                            )),
                    )
                    .child(
                        crate::controls::button("host-reload-mods")
                            .ghost()
                            .h(px(22.))
                            .w(px(22.))
                            .icon(crate::theme::icon("refresh").size(px(12.)))
                            .tooltip(t("lobby.host.reloadMods"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mod_picker.held.clear();
                                this.core.read(cx).dispatch(ModsCommand::LoadInstalled);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .border_b_1()
                    .border_color(colors.border)
                    .children(
                        [
                            (ModType::Ui, "lobby.host.uiMods"),
                            (ModType::Sim, "lobby.host.simMods"),
                        ]
                        .into_iter()
                        .map(|(kind, key)| {
                            let matching = self.mods.iter().filter(|entry| entry.mod_type == kind);
                            let total = matching.clone().count();
                            let active = matching.filter(|entry| entry.enabled).count();
                            crate::controls::button(key)
                                .h(px(30.))
                                .flex_1()
                                .ghost()
                                .rounded_none()
                                .border_b_2()
                                .border_color(if self.mod_picker.kind == kind {
                                    colors.accent
                                } else {
                                    colors.border.opacity(0.)
                                })
                                .role(Role::Tab)
                                .label(format!("{} ({active}/{total})", t(key)))
                                .selected(self.mod_picker.kind == kind)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.mod_picker.kind = kind;
                                    this.mod_picker.held.clear();
                                    cx.notify();
                                }))
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(colors.space(1))
                    .child(
                        div().flex_1().min_w_0().child(
                            input(&self.mod_picker.search, "lobby.host.searchModsAria")
                                .gap(px(8.))
                                .bg(colors.bg)
                                .prefix(
                                    crate::theme::icon("search")
                                        .size(px(13.))
                                        .text_color(colors.muted),
                                ),
                        ),
                    )
                    .child(
                        Popover::new("host-mod-preset-menu")
                            .open(self.mod_picker.presets_open)
                            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                                this.mod_picker.presets_open = *open;
                                cx.notify();
                            }))
                            .trigger(
                                button("host-mod-presets", "lobby.host.presets")
                                    .icon(crate::theme::icon("mods").size(px(13.))),
                            )
                            .content(move |_, _, cx| {
                                weak.update(cx, |host, cx| host.preset_menu(cx))
                                    .unwrap_or_else(|_| div())
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.bg)
                    .when(visible == 0, |node| {
                        node.child(
                            div()
                                .p(colors.space(3))
                                .text_center()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .child(t(if whole_count == 0 {
                                    "lobby.host.noInstalledMods"
                                } else {
                                    "lobby.host.noModsMatch"
                                })),
                        )
                    })
                    .when(visible > 0, |node| {
                        let colors = colors.clone();
                        node.child(crate::scrollbars::uniform(
                            uniform_list(
                                "host-installed-mods",
                                visible,
                                cx.processor(move |this, range: Range<usize>, _, cx| {
                                    range
                                        .filter_map(|index| {
                                            let entry = this.mods.get(*indices.get(index)?)?;
                                            let uid = entry.uid.clone();
                                            let checked = entry.enabled;
                                            let label = entry.display_name.clone();
                                            let version = t_args(
                                                "lobby.host.modVersion",
                                                &[("version", &entry.version)],
                                            );
                                            Some(
                                        div()
                                            .id(SharedString::from(format!("host-mod-{uid}")))
                                            .h(px(34.))
                                            .px(colors.space(2))
                                            .border_b_1()
                                            .border_color(colors.border)
                                            .when(checked, |row| row.bg(colors.ok.opacity(0.07)))
                                            .flex()
                                            .items_center()
                                            .tooltip(move |window, cx| {
                                                gpui_kit::component::tooltip::Tooltip::new(
                                                    version.clone(),
                                                )
                                                .build(window, cx)
                                            })
                                            .child(
                                                Checkbox::new("host-toggle-mod")
                                                    .text_label(cx, label)
                                                    .checked(checked)
                                                    .on_click(cx.listener(
                                                        move |this, enabled: &bool, _, cx| {
                                                            this.mod_picker
                                                                .held
                                                                .entry(uid.clone())
                                                                .or_insert(checked);
                                                            this.core.read(cx).dispatch(
                                                                ModsCommand::ToggleMod {
                                                                    uid: uid.clone(),
                                                                    enabled: *enabled,
                                                                },
                                                            );
                                                        },
                                                    )),
                                            ),
                                    )
                                        })
                                        .collect()
                                }),
                            )
                            .w_full()
                            .flex_1()
                            .min_h_0(),
                            None,
                        ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(1))
                    .child(
                        button("host-mods-enable-all", "lobby.host.enableAll")
                            .flex_1()
                            .disabled(!can_enable)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let uids = active_uids(&this.mods, &enable, true);
                                this.set_mods(uids, cx);
                            })),
                    )
                    .child(
                        button("host-mods-disable-all", "lobby.host.disableAll")
                            .flex_1()
                            .disabled(!can_disable)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let uids = active_uids(&this.mods, &affected, false);
                                this.set_mods(uids, cx);
                            })),
                    ),
            )
    }

    fn set_mods(&mut self, uids: Vec<String>, cx: &mut Context<Self>) {
        self.mod_picker.held.clear();
        self.core
            .read(cx)
            .dispatch(ModsCommand::SetActiveMods { uids });
        cx.notify();
    }

    fn preset_menu(&self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .w(px(240.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(2))
                    .pb(colors.space(1))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(t("lobby.host.presets").to_uppercase()),
                    )
                    .child(
                        button("new-host-mod-preset", "lobby.host.savePreset")
                            .h(px(26.))
                            .icon(crate::theme::icon("plus").size(px(12.)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.mod_picker.presets_open = false;
                                this.open_preset(window, cx);
                                cx.notify();
                            })),
                    ),
            )
            .when(self.presets.is_empty(), |node| {
                node.child(
                    div()
                        .text_color(colors.muted)
                        .child(t("lobby.host.noPresets")),
                )
            })
            .child(
                div()
                    .id("host-preset-list")
                    .max_h(px(180.))
                    .flex()
                    .flex_col()
                    .gap(colors.space(1))
                    .overflow_y_scrollbar()
                    .children(self.presets.iter().enumerate().map(|(index, preset)| {
                        let delete = preset.name.clone();
                        let hint = t_args("lobby.host.applyPreset", &[("name", &preset.name)]);
                        let apply = preset.uids.iter().cloned().collect::<HashSet<_>>();
                        let count = crate::i18n::t_count(
                            "lobby.host.presetModCount",
                            preset.uids.len() as i64,
                        );
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(1))
                            .rounded(colors.radius("sm"))
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.surface_raised)
                            .child(
                                crate::controls::button(("apply-host-mod-preset", index))
                                    .ghost()
                                    .h(px(34.))
                                    .flex_1()
                                    .min_w_0()
                                    .justify_start()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .min_w_0()
                                            .text_left()
                                            .child(div().truncate().child(preset.name.clone()))
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(colors.muted)
                                                    .child(count),
                                            ),
                                    )
                                    .tooltip(hint)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let uids = this
                                            .mods
                                            .iter()
                                            .filter(|entry| apply.contains(&entry.uid))
                                            .map(|entry| entry.uid.clone())
                                            .collect();
                                        this.mod_picker.presets_open = false;
                                        this.set_mods(uids, cx);
                                    })),
                            )
                            .child(
                                crate::controls::button(("delete-host-mod-preset", index))
                                    .ghost()
                                    .h(px(32.))
                                    .icon(crate::theme::icon("trash").size(px(14.)))
                                    .tooltip(t_args(
                                        "lobby.host.deletePreset",
                                        &[("name", &delete)],
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.core.read(cx).dispatch(
                                            SettingsCommand::DeleteModPreset {
                                                name: delete.clone(),
                                            },
                                        );
                                    })),
                            )
                    })),
            )
    }

    fn open_preset(&self, window: &mut Window, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let mods = self.mods.clone();
        let modal = cx.new(|cx| PresetEditor::new(core, mods, window, cx));
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                modal.read(cx).name.focus_handle(cx).focus(window, cx);
            }
            dialog::surface(
                dialog,
                (f32::from(window.viewport_size().width) - 48.).clamp(240., 760.),
                24.,
                cx,
            )
            .title(dialog::title(t("lobby.preset.title"), 20.))
            .child(modal.clone())
        });
    }
}

struct PresetEditor {
    core: Entity<Core>,
    mods: Vec<InstalledMod>,
    selected: HashSet<String>,
    name: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

impl PresetEditor {
    fn new(
        core: Entity<Core>,
        mods: Vec<InstalledMod>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = new_input(window, cx, "lobby.preset.namePlaceholder", String::new());
        let selected = mods
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| entry.uid.clone())
            .collect();
        let change = cx.subscribe(&name, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let settings = cx.subscribe(&core, |_, _, event: &StateChanged, cx| {
            if event.touches(Slice::Settings) {
                cx.notify();
            }
        });
        Self {
            core,
            mods,
            selected,
            name,
            _subscriptions: [change, settings],
        }
    }
}

impl PresetEditor {
    fn mod_column(
        &self,
        kind: ModType,
        key: &'static str,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = tokens(cx).clone();
        let indices: Vec<_> = self
            .mods
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| (entry.mod_type == kind).then_some(index))
            .collect();
        let count = indices.len();
        let list = div()
            .flex()
            .flex_col()
            .h(px(height))
            .overflow_hidden()
            .bg(colors.bg)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .when(count == 0, |list| {
                list.child(
                    div()
                        .py(colors.space(3))
                        .text_center()
                        .text_color(colors.muted)
                        .text_size(px(12.))
                        .child(t("lobby.preset.noneInstalled")),
                )
            })
            .when(count > 0, |list| {
                let colors = colors.clone();
                list.child(crate::scrollbars::uniform(
                    uniform_list(
                        key,
                        count,
                        cx.processor(move |this, range: Range<usize>, _, cx| {
                            range
                                .filter_map(|index| {
                                    let entry = this.mods.get(*indices.get(index)?)?;
                                    let uid = entry.uid.clone();
                                    Some(
                                        div()
                                            .h(px(34.))
                                            .px(colors.space(2))
                                            .flex()
                                            .items_center()
                                            .border_b_1()
                                            .border_color(colors.border)
                                            .child(
                                                Checkbox::new(SharedString::from(format!(
                                                    "preset-mod-{uid}"
                                                )))
                                                .text_label(cx, entry.display_name.clone())
                                                .checked(this.selected.contains(&uid))
                                                .on_click(cx.listener(
                                                    move |this, checked: &bool, _, cx| {
                                                        if *checked {
                                                            this.selected.insert(uid.clone());
                                                        } else {
                                                            this.selected.remove(&uid);
                                                        }
                                                        cx.notify();
                                                    },
                                                )),
                                            ),
                                    )
                                })
                                .collect()
                        }),
                    )
                    .size_full(),
                    None,
                ))
            });
        div()
            .flex()
            .flex_col()
            .gap(colors.space(1))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted)
                    .text_size(px(12.))
                    .child(t(key).to_uppercase()),
            )
            .child(list)
    }
}

impl Render for PresetEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let name = self.name.read(cx).value().trim().to_owned();
        let overwrites = self.core.read(cx).read(|state| {
            state
                .settings
                .browsing
                .mod_presets
                .iter()
                .any(|preset| preset.name.eq_ignore_ascii_case(&name))
        });
        let note = if name.is_empty() {
            t("lobby.preset.needsName")
        } else if overwrites {
            t_args("lobby.preset.willOverwrite", &[("name", &name)])
        } else {
            crate::i18n::t_count("lobby.preset.selectedCount", self.selected.len() as i64)
        };
        let narrow = f32::from(window.viewport_size().width) <= 680.;
        let height = ((f32::from(window.viewport_size().height) - 320.)
            * if narrow { 0.45 } else { 1. })
        .clamp(100., 302.);
        let ui = self.mod_column(ModType::Ui, "lobby.host.uiMods", height, cx);
        let sim = self.mod_column(ModType::Sim, "lobby.host.simMods", height, cx);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t("lobby.preset.subtitle")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .p(px(10.))
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("lg"))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(t("lobby.preset.nameLabel").to_uppercase()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(input(&self.name, "lobby.preset.nameLabel").bg(colors.bg)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(colors.space(3))
                    .p(px(10.))
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("lg"))
                    .when(narrow, |grid| grid.flex_col())
                    .child(ui.flex_1().min_w_0())
                    .child(sim.flex_1().min_w_0()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(note),
                    )
                    .child(actions(
                        colors.space(2),
                        button("cancel-host-mod-preset", "common.cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        button(
                            "save-host-mod-preset",
                            if overwrites {
                                "lobby.preset.overwrite"
                            } else {
                                "lobby.host.createPreset"
                            },
                        )
                        .primary()
                        .disabled(name.is_empty())
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                let uids = this
                                    .mods
                                    .iter()
                                    .filter(|entry| this.selected.contains(&entry.uid))
                                    .map(|entry| entry.uid.clone())
                                    .collect();
                                this.core.read(cx).dispatch(SettingsCommand::SaveModPreset {
                                    preset: ModPreset {
                                        name: name.clone(),
                                        uids,
                                    },
                                });
                                window.close_dialog(cx);
                            },
                        )),
                    )),
            )
    }
}

#[cfg(test)]
use std::prelude::rust_2021::test;

#[cfg(test)]
#[test]
fn host_mods_keep_checkbox_positions_and_only_bulk_edit_visible_mods() {
    let make = |uid: &str, name: &str, mod_type, enabled| InstalledMod {
        uid: uid.into(),
        display_name: name.into(),
        mod_type,
        enabled,
        folder_name: String::new(),
        version: String::new(),
        author: String::new(),
        description: String::new(),
    };
    let mods = [
        make("ui-a", "Active", ModType::Ui, true),
        make("sim", "Simulation", ModType::Sim, true),
        make("ui-z", "Toggled", ModType::Ui, true),
        make("ui-c", "Another", ModType::Ui, false),
    ];
    let held = HashMap::from([("ui-z".into(), false)]);
    assert_eq!(matching_mods(&mods, ModType::Ui, " UI ", &held), [0, 3, 2]);
    assert_eq!(matching_mods(&mods, ModType::Ui, "toggled", &held), [2]);
    assert_eq!(
        active_uids(&mods, &HashSet::from(["ui-z".into()]), false),
        ["ui-a", "sim"]
    );
}
