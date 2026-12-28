//! The mods column of both host dialogs, as the web's `HostModsColumn.tsx`.

use gpui_kit::component::scroll::ScrollableElement;
use std::ops::Range;

use faf_domain::state::mods::{ModPreset, ModType};
use gpui_kit::component::popover::Popover;

use super::*;

const KINDS: [(ModType, &str); 2] = [
    (ModType::Ui, "lobby.host.uiMods"),
    (ModType::Sim, "lobby.host.simMods"),
];

pub(in crate::views::play) struct ModsColumn {
    core: Entity<Core>,
    kind: ModType,
    presets_open: bool,
    search: Entity<InputState>,
    /// The mods switched from their own row since the list was last shown
    /// afresh, with the state each keeps sorting by.
    held: HashMap<String, bool>,
    tab_focus: [FocusHandle; 2],
    mods: Vec<InstalledMod>,
    presets: Vec<ModPreset>,
    _subscriptions: [Subscription; 2],
}

impl ModsColumn {
    pub fn new(
        core: Entity<Core>,
        search: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = new_input(window, cx, "lobby.host.searchModsPlaceholder", search);
        let typed = cx.subscribe(&search, |this: &mut Self, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.held.clear();
                cx.notify();
            }
        });
        let changed = cx.subscribe(&core, |this: &mut Self, _, event: &StateChanged, cx| {
            if event.touches(Slice::Mods) || event.touches(Slice::Settings) {
                this.refresh(cx);
            }
        });
        let mut this = Self {
            core,
            kind: ModType::Ui,
            presets_open: false,
            search,
            held: HashMap::new(),
            tab_focus: [cx.focus_handle(), cx.focus_handle()],
            mods: Vec::new(),
            presets: Vec::new(),
            _subscriptions: [typed, changed],
        };
        this.refresh(cx);
        this
    }

    pub fn search_text(&self, cx: &App) -> String {
        self.search.read(cx).value().to_string()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.core.read(cx).read(|state| {
            self.mods.clone_from(&state.mods.installed);
            self.presets
                .clone_from(&state.settings.browsing.mod_presets);
        });
        cx.notify();
    }

    fn show(&mut self, kind: ModType, cx: &mut Context<Self>) {
        self.kind = kind;
        self.held.clear();
        cx.notify();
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

/// One mod as a row that is a checkbox over its whole width
/// (`.host-mod-row`): the box, the name and the version.
fn mod_row(id: String, entry: &InstalledMod, on: bool, colors: &Tokens) -> Checkbox {
    let version = t_args("lobby.host.modVersion", &[("version", &entry.version)]);
    Checkbox::new(SharedString::from(id))
        .accessibility_label(entry.display_name.clone())
        .checked(on)
        .w_full()
        .h(px(34.))
        .items_center()
        .gap(px(10.))
        // Past the 3 px edge, whether it shows or not.
        .pl(px(12.))
        .pr(px(12.))
        .rounded_none()
        .cursor_pointer()
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                // The kit sets the box 2 px down, on the first line of a label.
                .pt(px(2.))
                .flex()
                .items_center()
                .gap(px(10.))
                .text_size(px(12.))
                .line_height(relative(1.35))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if on { colors.text } else { colors.muted })
                        .child(entry.display_name.clone()),
                )
                .when(!entry.version.is_empty(), |row| {
                    row.child(
                        div()
                            .id("version")
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(colors.subtle)
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(version.clone())
                                    .build(window, cx)
                            })
                            .child(format!("v{}", entry.version)),
                    )
                }),
        )
}

/// The row in a list, with the tint and the edge of a mod that is on.
fn edged(id: impl Into<ElementId>, row: Checkbox, on: bool, colors: &Tokens) -> Stateful<Div> {
    let tint = |part: f32| colors.surface.blend(colors.ok.opacity(part));
    let hover = if on { tint(0.13) } else { colors.surface_hover };
    div()
        .id(id)
        .relative()
        .w_full()
        .when(on, |item| item.bg(tint(0.07)))
        .hover(move |style| style.bg(hover))
        .child(row)
        .when(on, |item| {
            item.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.))
                    .bg(colors.ok),
            )
        })
}

fn empty_list(key: &str, colors: &Tokens) -> Div {
    div()
        .p(px(18.))
        .text_center()
        .text_size(px(12.))
        .text_color(colors.subtle)
        .child(t(key))
}

impl Render for ModsColumn {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let indices = matching_mods(
            &self.mods,
            self.kind,
            &self.search.read(cx).value(),
            &self.held,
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
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .child(dialog::column_title("lobby.host.mods", "mods", &colors))
                    .child(
                        div()
                            .ml_auto()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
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
                            .h(px(20.))
                            .w(px(20.))
                            .p_0()
                            .rounded(colors.radius("sm"))
                            .icon(
                                crate::theme::icon("refresh")
                                    .size(px(12.))
                                    .text_color(colors.muted),
                            )
                            .tooltip(crate::i18n::label("lobby.host.reloadMods"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.held.clear();
                                this.core.read(cx).dispatch(ModsCommand::LoadInstalled);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                dialog::host_tabs("host-mod-tabs", "lobby.host.mods", &colors).children(
                    KINDS.into_iter().enumerate().map(|(index, (kind, key))| {
                        let matching = self.mods.iter().filter(|entry| entry.mod_type == kind);
                        let total = matching.clone().count();
                        let active = matching.filter(|entry| entry.enabled).count();
                        let focus = self.tab_focus.clone();
                        dialog::host_tab(
                            key,
                            format!("{} ({active}/{total})", t(key)),
                            self.kind == kind,
                            &focus[index],
                            &colors,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.show(kind, cx)))
                        .on_key_down(cx.listener(
                            move |this, event: &KeyDownEvent, window, cx| {
                                let Some(next) = tab_key_target(event, index, KINDS.len()) else {
                                    return;
                                };
                                focus[next].focus(window, cx);
                                this.show(KINDS[next].0, cx);
                                cx.stop_propagation();
                            },
                        ))
                    }),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_1().min_w_0().child(dialog::host_search(
                        &self.search,
                        "lobby.host.searchModsAria",
                        &colors,
                    )))
                    .child(
                        Popover::new("host-mod-preset-menu")
                            .anchor(Anchor::TopRight)
                            .offset(px(6.))
                            .p(px(10.))
                            .rounded(colors.radius("lg"))
                            .open(self.presets_open)
                            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                                this.presets_open = *open;
                                cx.notify();
                            }))
                            .trigger(dialog::host_menu_button(
                                "host-mod-presets",
                                "lobby.host.presets",
                                "mods",
                                self.presets.len(),
                                &colors,
                            ))
                            .content(move |_, _, cx| {
                                weak.update(cx, |column, cx| column.preset_menu(cx))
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
                        node.child(empty_list(
                            if whole_count == 0 {
                                "lobby.host.noInstalledMods"
                            } else {
                                "lobby.host.noModsMatch"
                            },
                            &colors,
                        ))
                    })
                    .when(visible > 0, |node| {
                        let colors = colors.clone();
                        node.child(
                            crate::scrollbars::uniform(
                                uniform_list(
                                    "host-installed-mods",
                                    visible,
                                    cx.processor(move |this, range: Range<usize>, _, cx| {
                                        range
                                            .filter_map(|index| {
                                                let entry = this.mods.get(*indices.get(index)?)?;
                                                let uid = entry.uid.clone();
                                                let on = entry.enabled;
                                                let row = mod_row(
                                                    format!("host-mod-{uid}"),
                                                    entry,
                                                    on,
                                                    &colors,
                                                )
                                                .on_click(cx.listener(
                                                    move |this, enabled: &bool, _, cx| {
                                                        this.held.entry(uid.clone()).or_insert(on);
                                                        this.core.read(cx).dispatch(
                                                            ModsCommand::ToggleMod {
                                                                uid: uid.clone(),
                                                                enabled: *enabled,
                                                            },
                                                        );
                                                    },
                                                ));
                                                Some(edged(
                                                    ("host-mod-row", index),
                                                    row,
                                                    on,
                                                    &colors,
                                                ))
                                            })
                                            .collect()
                                    }),
                                )
                                .w_full()
                                .flex_1()
                                .min_h_0(),
                                None,
                            )
                            .with_gutter(),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.))
                    .child(
                        dialog::host_action("host-mods-enable-all", "lobby.host.enableAll", None)
                            .flex_1()
                            .min_w_0()
                            .disabled(!can_enable)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let uids = active_uids(&this.mods, &enable, true);
                                this.set_mods(uids, cx);
                            })),
                    )
                    .child(
                        dialog::host_action("host-mods-disable-all", "lobby.host.disableAll", None)
                            .flex_1()
                            .min_w_0()
                            .disabled(!can_disable)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let uids = active_uids(&this.mods, &affected, false);
                                this.set_mods(uids, cx);
                            })),
                    ),
            )
    }
}

impl ModsColumn {
    fn set_mods(&mut self, uids: Vec<String>, cx: &mut Context<Self>) {
        self.held.clear();
        self.core
            .read(cx)
            .dispatch(ModsCommand::SetActiveMods { uids });
        cx.notify();
    }

    fn apply_preset(&mut self, uids: &[String], cx: &mut Context<Self>) {
        let uids = self
            .mods
            .iter()
            .filter(|entry| uids.contains(&entry.uid))
            .map(|entry| entry.uid.clone())
            .collect();
        self.presets_open = false;
        self.set_mods(uids, cx);
    }

    fn preset_menu(&self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w(px(218.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight(650.))
                            .text_color(colors.muted)
                            .child(t("lobby.host.presets").to_uppercase()),
                    )
                    .child(
                        crate::controls::button("new-host-mod-preset")
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(colors.radius("sm"))
                            .bg(colors.surface_raised)
                            .border_color(colors.border_strong)
                            .disabled(self.mods.is_empty())
                            .accessibility_label(crate::i18n::label("lobby.host.savePreset"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::theme::icon("plus").size(px(12.)))
                                    .child(t("lobby.host.savePreset")),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.presets_open = false;
                                this.open_preset(window, cx);
                                cx.notify();
                            })),
                    ),
            )
            .when(self.presets.is_empty(), |node| {
                node.child(
                    div()
                        .py(px(8.))
                        .text_center()
                        .text_size(px(11.))
                        .text_color(colors.muted)
                        .child(t("lobby.host.noPresets")),
                )
            })
            .when(!self.presets.is_empty(), |node| {
                node.child(
                    div()
                        .id("host-preset-list")
                        .max_h(px(180.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .overflow_y_scrollbar()
                        .children(
                            self.presets
                                .iter()
                                .enumerate()
                                .map(|(index, preset)| self.preset_row(index, preset, &colors, cx)),
                        ),
                )
            })
    }

    fn preset_row(
        &self,
        index: usize,
        preset: &ModPreset,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let hint = t_args("lobby.host.applyPreset", &[("name", &preset.name)]);
        let delete = t_args("lobby.host.deletePreset", &[("name", &preset.name)]);
        let name = preset.name.clone();
        let (accent, hover) = (colors.accent, colors.surface_hover);
        let (by_click, by_key) = (preset.uids.clone(), preset.uids.clone());
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .pr(px(8.))
            .rounded(colors.radius("sm"))
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface_raised)
            .child(
                div()
                    .id(("apply-host-mod-preset", index))
                    .role(Role::Button)
                    .aria_label(hint.clone())
                    .tab_index(0)
                    .flex_1()
                    .min_w_0()
                    .px(px(8.))
                    .py(px(4.))
                    .line_height(relative(1.3))
                    .rounded(colors.radius("sm"))
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .focus_visible(move |style| style.border_1().border_color(accent))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.apply_preset(&by_click, cx)))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.apply_preset(&by_key, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight(550.))
                            .child(preset.name.clone()),
                    )
                    .child(div().text_size(px(11.)).text_color(colors.muted).child(
                        crate::i18n::t_count("lobby.host.presetModCount", preset.uids.len() as i64),
                    )),
            )
            .child(
                crate::controls::button(("delete-host-mod-preset", index))
                    .ghost()
                    .h(px(22.))
                    .w(px(22.))
                    .p_0()
                    .rounded(colors.radius("sm"))
                    .icon(
                        crate::theme::icon("close")
                            .size(px(11.))
                            .text_color(colors.subtle),
                    )
                    .tooltip(delete)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.core
                            .read(cx)
                            .dispatch(SettingsCommand::DeleteModPreset { name: name.clone() });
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
            let dialog = dialog::surface(
                dialog,
                (f32::from(window.viewport_size().width) - 48.).clamp(240., 760.),
                24.,
                cx,
            );
            dialog::titled(dialog, t("lobby.preset.title"), 20., cx).child(modal.clone())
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
                list.child(
                    crate::scrollbars::uniform(
                        uniform_list(
                            key,
                            count,
                            cx.processor(move |this, range: Range<usize>, _, cx| {
                                range
                                    .filter_map(|index| {
                                        let entry = this.mods.get(*indices.get(index)?)?;
                                        let uid = entry.uid.clone();
                                        let on = this.selected.contains(&uid);
                                        Some(edged(
                                            (key, index),
                                            mod_row(
                                                format!("preset-mod-{uid}"),
                                                entry,
                                                on,
                                                &colors,
                                            )
                                            .on_click(
                                                cx.listener(move |this, checked: &bool, _, cx| {
                                                    if *checked {
                                                        this.selected.insert(uid.clone());
                                                    } else {
                                                        this.selected.remove(&uid);
                                                    }
                                                    cx.notify();
                                                }),
                                            ),
                                            on,
                                            &colors,
                                        ))
                                    })
                                    .collect()
                            }),
                        )
                        .size_full(),
                        None,
                    )
                    .with_gutter(),
                )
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
