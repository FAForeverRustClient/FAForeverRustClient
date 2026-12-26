use crate::menu::AccessibleMenu;
use gpui_kit::component::scroll::ScrollableElement;
use std::rc::Rc;

use crate::checkbox::Checkbox;
use gpui_kit::component::menu::PopupMenuItem;

use super::*;
use gpui_kit::component::WindowExt;
use CustomGameFilterConstraint as Constraint;
use CustomGameFilterField as Field;
use CustomGameFilterRule as Rule;

const FIELDS: [(Field, &str); 6] = [
    (Field::Map, "lobby.filters.field.map"),
    (Field::Title, "lobby.filters.field.title"),
    (Field::TitleOrMap, "lobby.filters.field.titleOrMap"),
    (Field::Host, "lobby.filters.field.host"),
    (Field::Mod, "lobby.filters.field.mod"),
    (Field::Rating, "lobby.filters.field.rating"),
];
const TEXT: [(Constraint, &str); 5] = [
    (Constraint::Contains, "lobby.filters.constraint.contains"),
    (Constraint::Starts, "lobby.filters.constraint.starts"),
    (Constraint::Ends, "lobby.filters.constraint.ends"),
    (Constraint::Equals, "lobby.filters.constraint.equals"),
    (Constraint::NotEquals, "lobby.filters.constraint.notEquals"),
];
const NUMERIC: [(Constraint, &str); 4] = [
    (Constraint::Equals, "lobby.filters.constraint.equals"),
    (Constraint::NotEquals, "lobby.filters.constraint.notEquals"),
    (Constraint::Above, "lobby.filters.constraint.above"),
    (Constraint::Below, "lobby.filters.constraint.below"),
];

fn clean_value(value: &str) -> &str {
    value.trim().trim_matches(['\'', '"']).trim()
}

pub(super) fn matches_rule(game: &Game, map: &str, rule: &Rule) -> bool {
    let target = clean_value(&rule.value);
    if target.is_empty() {
        return false;
    }
    if rule.field == Field::Rating {
        let Ok(target) = target.parse::<f64>() else {
            return false;
        };
        let rating = f64::from(game.average_rating);
        return target.is_finite()
            && match rule.constraint {
                Constraint::Above => rating > target,
                Constraint::Below => rating < target,
                Constraint::NotEquals => rating != target,
                _ => rating == target,
            };
    }
    let target = target.to_lowercase();
    let test = |value: &str| {
        let value = value.to_lowercase();
        match rule.constraint {
            Constraint::Starts => value.starts_with(&target),
            Constraint::Ends => value.ends_with(&target),
            Constraint::Equals => value == target,
            Constraint::NotEquals => value != target,
            _ => value.contains(&target),
        }
    };
    match rule.field {
        Field::Title => test(&game.title),
        Field::Host => test(&game.host),
        Field::Map => test(&game.map) || test(map),
        Field::TitleOrMap => test(&game.title) || test(&game.map) || test(map),
        Field::Mod => {
            let mut names = std::iter::once(&game.mod_name).chain(game.sim_mods.values());
            if rule.constraint == Constraint::NotEquals {
                names.all(|name| test(name))
            } else {
                names.any(|name| test(name))
            }
        }
        Field::Rating => false,
    }
}

impl PlayView {
    pub(super) fn open_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let preferences = &self.preferences;
        let editor = cx.new(|cx| {
            let mut subscriptions = Vec::new();
            let drafts = [false, true].map(|allow| {
                [false, true].map(|editing| {
                    let value =
                        new_input(window, cx, "lobby.filters.valuePlaceholder", String::new());
                    subscriptions.push(cx.subscribe_in(
                        &value,
                        window,
                        move |editor: &mut FilterEditor, source, event, window, cx| {
                            if matches!(event, InputEvent::PressEnter { .. })
                                && source.update(cx, |input, cx| {
                                    input.marked_text_range(window, cx).is_none()
                                })
                            {
                                editor.save(allow, editing, window, cx);
                            }
                        },
                    ));
                    RuleDraft {
                        field: Field::Map,
                        constraint: Constraint::Contains,
                        value,
                    }
                })
            });
            FilterEditor {
                core: self.core.clone(),
                rules: [preferences.rules.clone(), preferences.allow_rules.clone()],
                apply: preferences.apply_filters,
                drafts,
                editing: [None, None],
                committed: false,
                _subscriptions: subscriptions,
            }
        });
        window.open_dialog(cx, move |dialog, window, cx| {
            let save = editor.clone();
            dialog::surface(
                dialog,
                (f32::from(window.viewport_size().width) - 48.).clamp(240., 720.),
                24.,
                cx,
            )
            .on_close(move |_, _, cx| save.update(cx, |editor, cx| editor.commit(cx)))
            .child(editor.clone())
        });
    }
}

struct RuleDraft {
    field: Field,
    constraint: Constraint,
    value: Entity<InputState>,
}

struct FilterEditor {
    core: Entity<Core>,
    rules: [Vec<Rule>; 2],
    apply: bool,
    drafts: [[RuleDraft; 2]; 2],
    editing: [Option<usize>; 2],
    committed: bool,
    _subscriptions: Vec<Subscription>,
}

impl FilterEditor {
    fn apply_draft(&mut self, allow: bool, editing: bool, cx: &App) -> bool {
        let side = usize::from(allow);
        let draft = &self.drafts[side][usize::from(editing)];
        let input = draft.value.read(cx).value();
        let value = clean_value(&input);
        if value.is_empty() {
            return false;
        }
        let rule = Rule {
            field: draft.field,
            constraint: draft.constraint,
            value: value.to_owned(),
        };
        if editing {
            let Some(index) = self.editing[side].take() else {
                return false;
            };
            self.rules[side][index] = rule;
        } else {
            self.rules[side].push(rule);
        }
        if !allow {
            self.apply = true;
        }
        true
    }

    fn save(&mut self, allow: bool, editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.apply_draft(allow, editing, cx) {
            return;
        }
        let side = usize::from(allow);
        self.drafts[side][usize::from(editing)]
            .value
            .update(cx, |state, cx| {
                state.set_value("", window, cx);
            });
        cx.notify();
    }

    fn commit(&mut self, cx: &App) {
        if self.committed {
            return;
        }
        self.committed = true;
        for allow in [false, true] {
            self.apply_draft(allow, true, cx);
            self.apply_draft(allow, false, cx);
        }
        self.core.read(cx).dispatch(SettingsCommand::PatchBrowsing {
            patch: Box::new(BrowsingPreferencesPatch {
                custom_games_browser: Some(CustomGameBrowserPreferencesPatch {
                    apply_filters: Some(self.apply),
                    rules: Some(self.rules[0].clone()),
                    allow_rules: Some(self.rules[1].clone()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        });
    }

    fn editor_row(&self, allow: bool, editing: bool, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let side = usize::from(allow);
        let slot = usize::from(editing);
        let draft = &self.drafts[side][slot];
        let owner = cx.weak_entity();
        let fields = choice_menu(
            "rule-field",
            Some("lobby.filters.fieldAria"),
            draft.field,
            &FIELDS,
            {
                let owner = owner.clone();
                move |field, _, cx| {
                    let _ = owner.update(cx, |editor, cx| {
                        let draft = &mut editor.drafts[side][slot];
                        draft.field = field;
                        let available = constraints(field);
                        if !available
                            .iter()
                            .any(|(choice, _)| *choice == draft.constraint)
                        {
                            draft.constraint = available[0].0;
                        }
                        cx.notify();
                    });
                }
            },
        );
        let constraint_picker = choice_menu(
            "rule-constraint",
            Some("lobby.filters.constraintAria"),
            draft.constraint,
            constraints(draft.field),
            move |constraint, _, cx| {
                let _ = owner.update(cx, |editor, cx| {
                    editor.drafts[side][slot].constraint = constraint;
                    cx.notify();
                });
            },
        );
        let save = cx.listener(move |this, _, window, cx| this.save(allow, editing, window, cx));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .child(
                div()
                    .flex_basis(px(130.))
                    .flex_grow(1.)
                    .min_w(px(112.))
                    .child(fields),
            )
            .child(
                div()
                    .flex_basis(px(130.))
                    .flex_grow(1.)
                    .min_w(px(112.))
                    .child(constraint_picker),
            )
            .child(
                div()
                    .flex_grow(1.7)
                    .flex_basis(px(200.))
                    .min_w(px(100.))
                    .child(input(&draft.value, "lobby.filters.valueAria").bg(colors.surface)),
            )
            .child(if editing {
                div()
                    .flex()
                    .w(px(88.))
                    .justify_end()
                    .child(
                        rule_action("save-rule-edit", "lobby.filters.saveRule", "check")
                            .on_click(save),
                    )
                    .child(
                        rule_action("cancel-rule-edit", "lobby.filters.cancelEdit", "close")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.editing[side] = None;
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            } else {
                button("add-game-rule", "lobby.filters.addRule")
                    .primary()
                    .w(px(88.))
                    .px(px(10.))
                    .text_size(px(12.))
                    .icon(crate::theme::icon("plus").size(px(12.)))
                    .on_click(save)
                    .into_any_element()
            })
    }

    fn group(&self, allow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let side = usize::from(allow);
        let rules = &self.rules[side];
        div()
            .id(("game-filter-group", side))
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .when(allow, |group| {
                group
                    .mt(colors.space(2))
                    .pt(px(18.))
                    .gap(px(20.))
                    .border_t_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t("lobby.filters.allow.title")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.muted)
                                    .child(t("lobby.filters.allow.hint")),
                            ),
                    )
            })
            .child(
                div()
                    .id("new-rule")
                    .child(self.editor_row(allow, false, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(colors.border)
                    .when(rules.is_empty(), |list| {
                        list.child(
                            div()
                                .py(px(18.))
                                .text_center()
                                .text_size(px(12.))
                                .text_color(colors.subtle)
                                .child(t(if allow {
                                    "lobby.filters.allow.empty"
                                } else {
                                    "lobby.filters.empty"
                                })),
                        )
                    })
                    .children(rules.iter().cloned().enumerate().map(|(index, rule)| {
                        let row = div()
                            .id(("filter-rule", index))
                            .min_h(px(42.))
                            .px(colors.space(2))
                            .py(colors.space(1))
                            .when(index + 1 < rules.len(), |row| {
                                row.border_b_1().border_color(colors.border)
                            });
                        if self.editing[side] == Some(index) {
                            return row.child(self.editor_row(allow, true, cx));
                        }
                        let remove_label =
                            t_args("lobby.filters.removeRuleAria", &[("value", &rule.value)]);
                        row.flex()
                            .items_center()
                            .gap(colors.space(2))
                            .text_size(px(12.))
                            .hover(|style| style.bg(colors.surface_hover))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .gap(colors.space(1))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_size(px(11.))
                                            .child(
                                                t(if allow {
                                                    "lobby.filters.show"
                                                } else {
                                                    "lobby.filters.hide"
                                                })
                                                .to_uppercase(),
                                            ),
                                    )
                                    .child(
                                        div().truncate().child(choice_label(&FIELDS, rule.field)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(colors.muted)
                                    .child(constraint_label(rule.constraint)),
                            )
                            .child(
                                div()
                                    .flex_grow(1.)
                                    .flex_basis(px(160.))
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(rule.value.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .w(px(88.))
                                    .justify_end()
                                    .child(
                                        rule_action(
                                            "edit-filter-rule",
                                            "lobby.filters.editRule",
                                            "edit",
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                this.editing[side] = Some(index);
                                                let draft = &mut this.drafts[side][1];
                                                draft.field = rule.field;
                                                draft.constraint = rule.constraint;
                                                draft.value.update(cx, |state, cx| {
                                                    state.set_value(rule.value.clone(), window, cx);
                                                    state.focus(window, cx);
                                                });
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        rule_action(
                                            "remove-filter-rule",
                                            "lobby.filters.removeRule",
                                            "close",
                                        )
                                        .accessibility_label(remove_label)
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.rules[side].remove(index);
                                                this.editing[side] =
                                                    this.editing[side].and_then(|editing| {
                                                        match editing.cmp(&index) {
                                                            std::cmp::Ordering::Less => {
                                                                Some(editing)
                                                            }
                                                            std::cmp::Ordering::Equal => None,
                                                            std::cmp::Ordering::Greater => {
                                                                Some(editing - 1)
                                                            }
                                                        }
                                                    });
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                    })),
            )
    }
}

impl Render for FilterEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        div()
            .id("game-rule-groups")
            .max_h(px(
                (f32::from(window.viewport_size().height) * 0.85 - 88.).max(120.)
            ))
            .overflow_y_scrollbar()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .pr(px(20.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(dialog::title(t("lobby.filters.title"), 20.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.muted)
                                    .child(t("lobby.filters.subtitle")),
                            ),
                    )
                    .child(
                        div().pt(colors.space(1)).child(
                            Checkbox::new("rule-apply-filters")
                                .text_label(cx, t("lobby.toolbar.applyFilters"))
                                .checked(self.apply)
                                .on_click(cx.listener(|this, value: &bool, _, cx| {
                                    this.apply = *value;
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .child(div().mt(colors.space(2)).child(self.group(false, cx)))
            .child(self.group(true, cx))
    }
}

fn rule_action(id: &'static str, key: &str, icon: &str) -> Button {
    crate::controls::button(id)
        .ghost()
        .size(px(28.))
        .icon(crate::theme::icon(icon).size(px(14.)))
        .tooltip(t(key))
        .accessibility_label(t(key))
}

fn constraints(field: Field) -> &'static [(Constraint, &'static str)] {
    if field == Field::Rating {
        &NUMERIC
    } else {
        &TEXT
    }
}

fn constraint_label(constraint: Constraint) -> String {
    let key = TEXT
        .iter()
        .chain(&NUMERIC)
        .find(|(value, _)| *value == constraint)
        .unwrap()
        .1;
    t(key)
}

fn choice_label<T: Eq + Copy>(choices: &[(T, &str)], selected: T) -> String {
    t(choices
        .iter()
        .find(|(value, _)| *value == selected)
        .unwrap_or(&choices[0])
        .1)
}

pub(super) fn choice_menu<T: Eq + Copy + 'static>(
    id: &'static str,
    label_key: Option<&str>,
    selected: T,
    choices: &'static [(T, &'static str)],
    on_select: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = Rc::new(on_select);
    let value = choice_label(choices, selected);
    let accessible_name = label_key.map(|key| format!("{}: {value}", t(key)));
    crate::controls::button(id)
        .h(px(34.))
        .px(px(10.))
        .w_full()
        .justify_between()
        .label(value)
        .when_some(accessible_name, |button, name| {
            button.accessibility_label(name)
        })
        .dropdown_caret(true)
        .font_weight(FontWeight::NORMAL)
        .accessible_menu(move |menu, _, _| {
            choices.iter().fold(menu, |menu, &(choice, key)| {
                let select = on_select.clone();
                menu.item(
                    PopupMenuItem::new(t(key))
                        .checked(choice == selected)
                        .on_click(move |_, window, cx| select(choice, window, cx)),
                )
            })
        })
}
