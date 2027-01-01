use super::*;
use crate::menu::AccessibleMenu;
use crate::views::search_bar;
use gpui_kit::component::menu::PopupMenuItem;

pub(super) const COOP: &str = "coop";

pub(super) const FACTIONS: &[(&str, &str)] = &[
    ("1", "factions.uef"),
    ("2", "factions.aeon"),
    ("3", "factions.cybran"),
    ("4", "factions.seraphim"),
    ("5", "factions.random"),
];

pub(super) const GAME_TYPES: &[(&str, &str)] = &[
    ("faf", "lobby.host.mod.faf"),
    ("fafbeta", "lobby.host.mod.fafbeta"),
    ("fafdevelop", "lobby.host.mod.fafdevelop"),
    ("nomads", "lobby.host.mod.nomads"),
];

pub(super) const VICTORIES: &[(&str, &str)] = &[
    ("DEMORALIZATION", "replays.filters.victory.assassination"),
    ("DOMINATION", "replays.filters.victory.supremacy"),
    ("ERADICATION", "replays.filters.victory.annihilation"),
    ("SANDBOX", "replays.filters.victory.sandbox"),
];

pub(super) fn options(values: &[(&str, &str)]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|(value, key)| ((*value).into(), t(key)))
        .collect()
}

pub(super) fn choices(
    id: &'static str,
    label: &'static str,
    any: &'static str,
    options: Vec<(String, String)>,
    selected: &[String],
    on_change: impl Fn(&mut ReplaysView, Option<&str>, &mut Window, &mut Context<ReplaysView>) + 'static,
    cx: &mut Context<ReplaysView>,
) -> AnyElement {
    choices_with_action(id, label, any, options, selected, on_change, None, true, cx)
}

/// An entry above the choices that acts on the list itself, such as "Manage
/// tags" (`MultiSelect`'s `action`).
pub(super) type ChoicesAction = (&'static str, std::rc::Rc<dyn Fn(&mut Window, &mut App)>);

/// With `show_label` a captioned field of the filter panel, without it a
/// filter of the search bar's second line, which carries its own name.
#[allow(clippy::too_many_arguments)]
pub(super) fn choices_with_action(
    id: &'static str,
    label: &'static str,
    any: &'static str,
    mut options: Vec<(String, String)>,
    selected: &[String],
    on_change: impl Fn(&mut ReplaysView, Option<&str>, &mut Window, &mut Context<ReplaysView>) + 'static,
    action: Option<ChoicesAction>,
    show_label: bool,
    cx: &mut Context<ReplaysView>,
) -> AnyElement {
    for value in selected {
        if !options.iter().any(|(id, _)| id == value) {
            options.push((value.clone(), value.clone()));
        }
    }
    let summary = match selected {
        [] => t(any),
        [value] => options
            .iter()
            .find(|(id, _)| id == value)
            .map_or_else(|| value.clone(), |(_, label)| label.clone()),
        _ => crate::i18n::t_count("designSystem.multiSelect.count", selected.len() as i64),
    };
    let on_change = std::rc::Rc::new(on_change);
    let weak = cx.weak_entity();
    let selected = selected.to_vec();
    let trigger = if show_label {
        vault::field_multi_select(id, summary.clone(), !selected.is_empty(), cx)
    } else {
        let values = options
            .iter()
            .map(|(_, label)| label.clone())
            .chain([t(any)])
            .collect::<Vec<_>>();
        search_bar::quick_button(id, label, summary.clone(), !selected.is_empty(), values, cx)
    };
    let control = trigger
        .accessibility_label(format!("{}: {summary}", t(label)))
        .disabled(options.is_empty() && action.is_none())
        .accessible_menu(move |mut menu, _, _| {
            if let Some((key, act)) = action.clone() {
                menu = menu
                    .item(PopupMenuItem::new(t(key)).on_click(move |_, window, cx| act(window, cx)))
                    .separator();
            }
            if !selected.is_empty() {
                let weak = weak.clone();
                let on_change = on_change.clone();
                menu = menu
                    .item(
                        PopupMenuItem::new(t("designSystem.multiSelect.clear")).on_click(
                            move |_, window, cx| {
                                let _ =
                                    weak.update(cx, |view, cx| on_change(view, None, window, cx));
                            },
                        ),
                    )
                    .separator();
            }
            for (id, title) in &options {
                let weak = weak.clone();
                let on_change = on_change.clone();
                let value = id.clone();
                menu = menu.item(
                    PopupMenuItem::new(title.clone())
                        .checked(selected.contains(id))
                        .on_click(move |_, window, cx| {
                            let _ = weak
                                .update(cx, |view, cx| on_change(view, Some(&value), window, cx));
                        }),
                );
            }
            menu
        });
    if show_label {
        vault::field(label, control, cx).into_any_element()
    } else {
        control.into_any_element()
    }
}

pub(super) fn toggle(current: &mut Vec<String>, value: Option<&str>) {
    match value {
        None => current.clear(),
        Some(value) => {
            if let Some(index) = current.iter().position(|entry| entry == value) {
                current.remove(index);
            } else {
                current.push(value.to_owned());
            }
        }
    }
}

pub(super) fn near_date(days: u64) -> String {
    search::local_iso_date(now_seconds().saturating_sub(days * 86_400) as i64)
}
