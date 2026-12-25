//! The dialogs for a player's own statistics: a list to edit them in, with
//! the unit values a formula can use, and a small one for the values of a
//! statistic's variables.

use faf_domain::protocol::unit_database::formula::{
    parse_label, Formula, FormulaError, LabelError, VARIABLES,
};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::WindowExt;

use super::preferences::Stat;
use super::*;
use crate::checkbox::CheckboxText;

pub(super) fn open_manager(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let manager = cx.new(|cx| Manager::new(store.clone(), window, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        let width = f32::from(window.viewport_size().width);
        dialog
            .title(t("units.stats.title"))
            .width(px((width - 40.).min(940.)))
            .child(manager.clone())
    });
}

/// A statistic being edited.
struct Editing {
    id: u64,
    label: Entity<InputState>,
    formula: Entity<TextareaState>,
    variables: Vec<(String, Entity<InputState>)>,
    subscriptions: Vec<Subscription>,
}

struct Manager {
    store: Entity<Store>,
    editing: Option<Editing>,
    _observer: Subscription,
}

type Flag = (&'static str, fn(&mut Stat) -> &mut bool);

const FLAGS: [Flag; 4] = [
    ("units.stats.fullLine", |stat| &mut stat.full_line),
    ("units.stats.alwaysShown", |stat| &mut stat.always_shown),
    ("units.stats.shorten", |stat| &mut stat.shorten),
    ("units.stats.hidden", |stat| &mut stat.hidden),
];

impl Manager {
    fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let first = store.read(cx).preferences.stats.first().map(|stat| stat.id);
        let observer = cx.observe(&store, |_, _, cx| cx.notify());
        let mut manager = Self {
            store,
            editing: None,
            _observer: observer,
        };
        if let Some(first) = first {
            manager.edit(first, window, cx);
        }
        manager
    }

    fn stat(&self, id: u64, cx: &App) -> Option<Stat> {
        self.store
            .read(cx)
            .preferences
            .stats
            .iter()
            .find(|stat| stat.id == id)
            .cloned()
    }

    fn change(&self, id: u64, change: impl FnOnce(&mut Stat), cx: &mut Context<Self>) {
        self.store
            .update(cx, |store, cx| store.change_stat(id, change, cx));
    }

    fn edit(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stat) = self.stat(id, cx) else {
            self.editing = None;
            return;
        };
        let label = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("units.stats.labelHint"))
                .default_value(stat.label.clone())
        });
        let formula = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(4)
                .placeholder("unit.Defense.Health / unit.Economy.BuildCostMass")
                .default_value(stat.formula.clone())
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &label,
                window,
                move |this, input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let text = input.read(cx).value().to_string();
                        this.change(id, |stat| stat.label = text, cx);
                        this.name_variables(window, cx);
                    }
                },
            ),
            cx.subscribe(&formula, move |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    this.change(id, |stat| stat.formula = text, cx);
                }
            }),
        ];
        self.editing = Some(Editing {
            id,
            label,
            formula,
            variables: Vec::new(),
            subscriptions,
        });
        self.name_variables(window, cx);
        cx.notify();
    }

    /// Keep a field for the default of each variable the label names.
    fn name_variables(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.editing.as_ref().map(|editing| editing.id) else {
            return;
        };
        let Some(stat) = self.stat(id, cx) else {
            return;
        };
        // A label being typed keeps the fields it had.
        let Ok(label) = parse_label(&stat.label) else {
            return;
        };
        let Some(editing) = &mut self.editing else {
            return;
        };
        editing
            .variables
            .retain(|(name, _)| label.variables.contains(name));
        for name in label.variables {
            if editing.variables.iter().any(|(own, _)| *own == name) {
                continue;
            }
            let value = stat.variables.get(&name).cloned().unwrap_or_default();
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("0")
                    .default_value(value)
            });
            let own = name.clone();
            editing.subscriptions.push(cx.subscribe(
                &input,
                move |this, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let text = input.read(cx).value().to_string();
                        let own = own.clone();
                        this.change(
                            id,
                            |stat| {
                                stat.variables.insert(own, text);
                            },
                            cx,
                        );
                    }
                },
            ));
            editing.variables.push((name, input));
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.store.read(cx).preferences.next_stat_id();
        self.store.update(cx, |store, cx| {
            store.change(
                |preferences| {
                    preferences.stats.push(Stat {
                        id,
                        ..Stat::default()
                    })
                },
                cx,
            )
        });
        self.edit(id, window, cx);
        if let Some(editing) = &self.editing {
            editing.label.focus_handle(cx).focus(window, cx);
        }
    }

    fn remove(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| {
            store.change(
                |preferences| preferences.stats.retain(|stat| stat.id != id),
                cx,
            )
        });
        if self.editing.as_ref().is_some_and(|own| own.id == id) {
            let next = self
                .store
                .read(cx)
                .preferences
                .stats
                .first()
                .map(|stat| stat.id);
            match next {
                Some(next) => self.edit(next, window, cx),
                None => self.editing = None,
            }
        }
        cx.notify();
    }

    /// Put a unit value where the cursor is in the formula.
    fn insert(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = &self.editing {
            let text = format!("unit.{path}");
            editing.formula.update(cx, |input, cx| {
                input.replace(text, window, cx);
                input.focus_handle(cx).focus(window, cx);
            });
            // Text put in from here does not always report itself as typed.
            let (id, text) = (editing.id, editing.formula.read(cx).value().to_string());
            self.change(id, |stat| stat.formula = text, cx);
        }
    }

    fn list(&self, colors: &Tokens, cx: &mut Context<Self>) -> Div {
        let stats = self.store.read(cx).preferences.stats.clone();
        let chosen = self.editing.as_ref().map(|editing| editing.id);
        div()
            .w(px(220.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(stats.into_iter().map(|stat| {
                let id = stat.id;
                let name = if stat.label.is_empty() {
                    t("units.stats.unnamed")
                } else {
                    stat.label.clone()
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .id(("units-stat", id as usize))
                            .role(Role::Button)
                            .aria_label(name.clone())
                            .aria_selected(chosen == Some(id))
                            .tab_index(0)
                            .flex_1()
                            .min_w_0()
                            .h(px(30.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .rounded(colors.radius("sm"))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(if stat.hidden {
                                colors.subtle
                            } else {
                                colors.text
                            })
                            .when(chosen == Some(id), |row| row.bg(colors.surface_raised))
                            .hover(|row| row.bg(colors.surface_hover))
                            .focus_visible(|row| row.bg(colors.surface_hover))
                            .child(div().truncate().child(name))
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.edit(id, window, cx)),
                            )
                            .on_key_down(cx.listener(
                                move |this, event: &KeyDownEvent, window, cx| {
                                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                        this.edit(id, window, cx);
                                        cx.stop_propagation();
                                    }
                                },
                            )),
                    )
                    .child(
                        crate::controls::button(("units-stat-hide", id as usize))
                            .ghost()
                            .xsmall()
                            .size(px(26.))
                            .icon(icon("eye").size(px(14.)).text_color(if stat.hidden {
                                colors.subtle
                            } else {
                                colors.text
                            }))
                            .accessibility_label(t(if stat.hidden {
                                "units.stats.show"
                            } else {
                                "units.stats.hide"
                            }))
                            .tooltip(t(if stat.hidden {
                                "units.stats.show"
                            } else {
                                "units.stats.hide"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change(id, |stat| stat.hidden = !stat.hidden, cx)
                            })),
                    )
                    .child(
                        crate::controls::button(("units-stat-delete", id as usize))
                            .ghost()
                            .xsmall()
                            .size(px(26.))
                            .icon(icon("trash").size(px(14.)))
                            .accessibility_label(t("units.stats.delete"))
                            .tooltip(t("units.stats.delete"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_removal(id, window, cx)
                            })),
                    )
            }))
            .child(
                crate::controls::button("units-stat-add")
                    .small()
                    .icon(icon("plus").size(px(13.)))
                    .label(t("units.stats.add"))
                    .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
            )
    }

    /// An empty statistic goes at once; one with a formula asks first.
    fn confirm_removal(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stat) = self.stat(id, cx) else {
            return;
        };
        if stat.formula.is_empty() {
            self.remove(id, window, cx);
            return;
        }
        let manager = cx.entity().downgrade();
        let name = if stat.label.is_empty() {
            t("units.stats.unnamed")
        } else {
            stat.label
        };
        window.open_dialog(cx, move |dialog, _, cx| {
            let colors = tokens(cx).clone();
            let manager = manager.clone();
            dialog.title(t("units.stats.delete")).width(px(400.)).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(4))
                    .child(
                        div()
                            .text_size(px(13.))
                            .child(t_args("units.stats.confirm", &[("name", &name)])),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(colors.space(2))
                            .child(
                                crate::controls::button("units-stat-keep")
                                    .label(t("common.cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                crate::controls::button("units-stat-remove")
                                    .danger()
                                    .label(t("units.stats.delete"))
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        let _ = manager.update(cx, |manager, cx| {
                                            manager.remove(id, window, cx)
                                        });
                                    }),
                            ),
                    ),
            )
        });
    }

    fn form(&self, colors: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some((editing, stat)) = self
            .editing
            .as_ref()
            .and_then(|editing| Some((editing, self.stat(editing.id, cx)?)))
        else {
            return div()
                .flex_1()
                .child(widgets::muted_line(t("units.stats.empty"), cx))
                .into_any_element();
        };
        let id = editing.id;
        let problem = |text: String| {
            div()
                .text_size(px(12.))
                .text_color(colors.color("error-text"))
                .child(text)
        };
        let field = |key: &str| {
            div()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(t(key))
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(field("units.stats.label"))
            .child(
                Input::new(&editing.label)
                    .bg(colors.bg)
                    .aria_label(t("units.stats.label")),
            )
            .children(
                parse_label(&stat.label)
                    .err()
                    .map(|error| problem(label_problem(&error))),
            )
            .children(editing.variables.iter().map(|(name, input)| {
                let label = t_args("units.stats.default", &[("name", name)]);
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(label.clone()),
                    )
                    .child(
                        div()
                            .w(px(180.))
                            .child(Input::new(input).small().bg(colors.bg).aria_label(label)),
                    )
            }))
            .child(field("units.stats.formula"))
            .child(
                Textarea::new(&editing.formula)
                    .bg(colors.bg)
                    .aria_label(t("units.stats.formula"))
                    .font_family(colors.mono_font_family.clone()),
            )
            .when(!stat.formula.trim().is_empty(), |form| {
                form.children(
                    Formula::parse(&stat.formula)
                        .err()
                        .map(|FormulaError(reason)| {
                            problem(t_args("units.stats.badFormula", &[("reason", &reason)]))
                        }),
                )
            })
            .child(widgets::muted_line(t("units.stats.formulaHelp"), cx))
            .children(FLAGS.into_iter().enumerate().map(|(place, (key, slot))| {
                Checkbox::new(("units-stat-flag", place))
                    .checked(*slot(&mut stat.clone()))
                    .text_label(cx, t(key))
                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                        let on = *on;
                        this.change(id, |stat| *slot(stat) = on, cx)
                    }))
            }))
            .into_any_element()
    }
}

fn label_problem(error: &LabelError) -> String {
    match error {
        LabelError::Brackets => t("units.stats.badBrackets"),
        LabelError::Name(name) => t_args("units.stats.badName", &[("name", name)]),
        LabelError::Reserved(name) => t_args("units.stats.reserved", &[("name", name)]),
        LabelError::Twice(name) => t_args("units.stats.twice", &[("name", name)]),
    }
}

impl Render for Manager {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        div()
            .flex()
            .gap(colors.space(4))
            .min_h(px(380.))
            .child(self.list(&colors, cx))
            .child(self.form(&colors, cx))
            .when(self.editing.is_some(), |page| {
                page.child(
                    div()
                        .w(px(230.))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .child(t("units.stats.values")),
                        )
                        .child(
                            div().h(px(400.)).child(
                                div()
                                    .id("units-stat-values")
                                    .size_full()
                                    .flex()
                                    .flex_col()
                                    .children(VARIABLES.iter().enumerate().map(|(place, path)| {
                                        div()
                                            .id(("units-stat-value", place))
                                            .role(Role::Button)
                                            .aria_label(*path)
                                            .tab_index(0)
                                            .flex_none()
                                            .px(px(6.))
                                            .py(px(3.))
                                            .rounded(colors.radius("sm"))
                                            .cursor_pointer()
                                            .text_size(px(11.))
                                            .font_family(colors.mono_font_family.clone())
                                            .text_color(colors.muted)
                                            .hover(|row| {
                                                row.bg(colors.surface_hover).text_color(colors.text)
                                            })
                                            .focus_visible(|row| {
                                                row.bg(colors.surface_hover).text_color(colors.text)
                                            })
                                            .child(*path)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.insert(path, window, cx)
                                            }))
                                            .on_key_down(cx.listener(
                                                move |this, event: &KeyDownEvent, window, cx| {
                                                    if matches!(
                                                        event.keystroke.key.as_str(),
                                                        "enter" | "space"
                                                    ) {
                                                        this.insert(path, window, cx);
                                                        cx.stop_propagation();
                                                    }
                                                },
                                            ))
                                    }))
                                    .overflow_y_scrollbar(),
                            ),
                        ),
                )
            })
    }
}

/// Set a statistic's variables, for one unit or for all.
pub(super) fn open_variables(
    store: &Entity<Store>,
    stat: u64,
    unit: String,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(stat) = store
        .read(cx)
        .preferences
        .stats
        .iter()
        .find(|own| own.id == stat)
        .cloned()
    else {
        return;
    };
    let names = parse_label(&stat.label)
        .map(|label| label.variables)
        .unwrap_or_default();
    let inputs: Vec<(String, Entity<InputState>)> = names
        .into_iter()
        .map(|name| {
            let value = store.read(cx).variable(&stat, &unit, &name);
            let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
            (name, input)
        })
        .collect();
    let first = inputs.first().map(|(_, input)| input.focus_handle(cx));
    let title = stat.label.clone();
    let form = cx.new(|cx| Variables {
        store: store.clone(),
        stat: stat.id,
        unit,
        for_all: true,
        _subscriptions: inputs
            .iter()
            .map(|(_, input)| {
                cx.subscribe_in(
                    input,
                    window,
                    |this: &mut Variables, _, event: &InputEvent, window, cx| {
                        if matches!(event, InputEvent::PressEnter { .. }) {
                            this.save(window, cx);
                        }
                    },
                )
            })
            .collect(),
        inputs,
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(title.clone())
            .width(px(360.))
            .child(form.clone())
    });
    if let Some(first) = first {
        first.focus(window, cx);
    }
}

struct Variables {
    store: Entity<Store>,
    stat: u64,
    unit: String,
    for_all: bool,
    inputs: Vec<(String, Entity<InputState>)>,
    _subscriptions: Vec<Subscription>,
}

impl Variables {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let values = self
            .inputs
            .iter()
            .map(|(name, input)| (name.clone(), input.read(cx).value().to_string()))
            .collect();
        let unit = (!self.for_all).then_some(self.unit.as_str());
        self.store.update(cx, |store, cx| {
            store.set_variables(self.stat, unit, values, cx)
        });
        window.close_dialog(cx);
    }
}

impl Render for Variables {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .children(self.inputs.iter().map(|(name, input)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(90.))
                            .flex_none()
                            .truncate()
                            .text_size(px(13.))
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(input).bg(colors.bg).aria_label(name.clone())),
                    )
            }))
            .child(
                div()
                    .mt(colors.space(1))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        Checkbox::new("units-variables-all")
                            .checked(self.for_all)
                            .text_label(cx, t("units.stats.forAll"))
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.for_all = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        crate::controls::button("units-variables-save")
                            .primary()
                            .label(t("units.stats.apply"))
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}
