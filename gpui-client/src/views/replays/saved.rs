use serde_json::{json, Value};

use super::*;

const ONLINE: &str = "replays.online";
const LOCAL: &str = "replays.local";

impl ReplaysView {
    pub(super) fn open_saved_searches(
        &self,
        online: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut query = if online {
            let mut query = json!(self.online_draft(cx));
            let fields = query
                .as_object_mut()
                .expect("the replay query is an object");
            fields.remove("page");
            fields.remove("pageSize");
            fields.remove("replayIds");
            fields.insert("tags".into(), json!(self.online_form.tags(cx)));
            query
        } else {
            self.local_form.encode_local(cx)
        };
        if let Some(days) = [365, 1095]
            .into_iter()
            .find(|days| query["after"].as_str() == Some(&days_ago(*days)))
        {
            let fields = query
                .as_object_mut()
                .expect("the replay query is an object");
            fields.remove("after");
            fields.insert("afterDays".into(), json!(days));
        }
        let parent = cx.weak_entity();
        let core = self.core.clone();
        let view = cx.new(|cx| {
            let name = vault::input(window, cx, "replays.search.presetsNamePlaceholder", "");
            let input = cx.subscribe_in(
                &name,
                window,
                |view: &mut SavedSearches, source, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. })
                        && source.update(cx, |input, cx| {
                            input.marked_text_range(window, cx).is_none()
                        })
                    {
                        view.save(window, cx);
                    }
                    cx.notify();
                },
            );
            let updates = cx.subscribe(&core, |_, _, event: &StateChanged, cx| {
                if event.touches(Slice::Settings) {
                    cx.notify();
                }
            });
            SavedSearches {
                parent,
                core,
                name,
                list: if online { ONLINE } else { LOCAL },
                query: query.to_string(),
                _subscriptions: [input, updates],
            }
        });
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .title(t("replays.search.presets"))
                .width((window.viewport_size().width - px(32.)).clamp(px(240.), px(520.)))
                .child(view.clone())
        });
    }

    fn apply_saved(
        &mut self,
        preset: &SearchPreset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Ok(mut record) = serde_json::from_str::<Value>(&preset.query) else {
            return false;
        };
        if !record.is_object() {
            return false;
        }
        if let Some(days) = record["afterDays"]
            .as_u64()
            .filter(|days| (1..=36_500).contains(days))
        {
            record["after"] = json!(days_ago(days));
        }
        if preset.list == LOCAL {
            self.local_form.restore_local(&record, window, cx);
            self.apply_local_search(cx);
            return true;
        }
        let mut defaults = json!(ReplayQuery::default());
        let fields = defaults
            .as_object_mut()
            .expect("the replay query is an object");
        fields.extend(
            record
                .as_object()
                .expect("the preset was validated")
                .clone(),
        );
        fields.insert("page".into(), json!(1));
        fields.insert("pageSize".into(), json!(self.online_query.page_size));
        let tags: Vec<_> = record["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_lowercase)
            .collect();
        fields.insert("replayIds".into(), json!(self.ids_with_tags(&tags, cx)));
        let Ok(query) = serde_json::from_value::<ReplayQuery>(defaults) else {
            return false;
        };
        self.online_form.sync_online(&query, window, cx);
        self.online_form.set_tags(&tags, window, cx);
        self.search_online(query, cx);
        true
    }
}

fn days_ago(days: u64) -> String {
    filters::near_date(days)
}

struct SavedSearches {
    parent: WeakEntity<ReplaysView>,
    core: Entity<Core>,
    name: Entity<InputState>,
    list: &'static str,
    query: String,
    _subscriptions: [Subscription; 2],
}

impl SavedSearches {
    fn save(&self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.core
            .read(cx)
            .dispatch(SettingsCommand::SaveSearchPreset {
                preset: SearchPreset {
                    list: self.list.to_owned(),
                    name,
                    query: self.query.clone(),
                },
            });
        self.name
            .update(cx, |input, cx| input.set_value("", window, cx));
    }
}

impl Render for SavedSearches {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let entries: Vec<_> = self.core.read(cx).read(|state| {
            state
                .settings
                .browsing
                .search_presets
                .iter()
                .filter(|entry| entry.list == self.list)
                .cloned()
                .collect()
        });
        let name = self.name.read(cx).value().trim().to_owned();
        let overwrite = entries
            .iter()
            .any(|entry| entry.name.eq_ignore_ascii_case(&name));
        let save = if overwrite {
            "replays.search.presetsOverwrite"
        } else {
            "replays.search.presetsSave"
        };
        let entry_count = entries.len();
        let parent = self.parent.clone();
        let core = self.core.clone();
        let rows = uniform_list("saved-replay-searches", entry_count, move |range, _, _| {
            entries[range]
                .iter()
                .enumerate()
                .map(|(index, entry)| {
                    let parent = parent.clone();
                    let core = core.clone();
                    let id = SharedString::from(entry.name.clone());
                    let load = entry.clone();
                    let (list, name) = (entry.list.clone(), entry.name.clone());
                    let summary = preset_summary(entry);
                    div()
                        .h(px(56.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .items_start()
                                .child(
                                    crate::controls::button(id.clone())
                                        .h(px(32.))
                                        .label(entry.name.clone())
                                        .on_click(move |_, window, cx| {
                                            if parent
                                                .update(cx, |view, cx| {
                                                    view.apply_saved(&load, window, cx)
                                                })
                                                .unwrap_or(false)
                                            {
                                                window.close_dialog(cx);
                                            }
                                        }),
                                )
                                .children(summary.map(|summary| {
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(colors.muted)
                                        .child(summary)
                                })),
                        )
                        .child(
                            crate::controls::button((id, index))
                                .h(px(32.))
                                .label(t("replays.tags.delete"))
                                .accessibility_label(t_args(
                                    "replays.search.presetsDeleteAria",
                                    &[("name", &name)],
                                ))
                                .on_click(move |_, _, cx| {
                                    core.read(cx).dispatch(SettingsCommand::DeleteSearchPreset {
                                        list: list.clone(),
                                        name: name.clone(),
                                    })
                                }),
                        )
                })
                .collect::<Vec<_>>()
        })
        .h(px((entry_count.min(7) as f32) * 56.));
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .child(
                        Input::new(&self.name)
                            .small()
                            .min_h(px(32.))
                            .text_size(crate::text_scale::body())
                            .aria_label(t("replays.search.presetsNameAria")),
                    )
                    .child(
                        vault::button("save-replay-search", save)
                            .primary()
                            .disabled(name.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
            .when(overwrite, |node| {
                node.child(div().text_color(colors.muted).child(t_args(
                    "replays.search.presetsWillOverwrite",
                    &[("name", &name)],
                )))
            })
            .child(if entry_count == 0 {
                div()
                    .text_color(colors.muted)
                    .child(t("replays.search.presetsEmpty"))
                    .into_any_element()
            } else {
                rows.into_any_element()
            })
    }
}

fn preset_summary(preset: &SearchPreset) -> Option<String> {
    let record: Value = serde_json::from_str(&preset.query).ok()?;
    record.as_object()?;
    let online = preset.list == ONLINE;
    let field = |key: &str| record[key].as_str().unwrap_or_default().trim();
    let mut parts = Vec::new();
    for (key, prefix, suffix) in [
        ("player", "", ""),
        ("map", "", ""),
        ("title", "\"", "\""),
        ("replayId", "#", ""),
        ("mod", "", ""),
        ("simMod", "", ""),
        ("note", "\"", "\""),
    ] {
        let value = field(key);
        if !value.is_empty() {
            let value = if key == "replayId" {
                value.trim_start_matches('#')
            } else {
                value
            };
            parts.push(format!("{prefix}{value}{suffix}"));
        }
    }
    let choice_label = |key: &str, values: &[(&str, &str)]| {
        values
            .iter()
            .find(|(value, _)| *value == key)
            .map_or_else(|| key.to_owned(), |(_, label)| t(label))
    };
    if !online && !field("gameMode").is_empty() {
        parts.push(choice_label(field("gameMode"), &search::LOCAL_MODES));
    }
    if online
        && record["featuredMods"]
            .as_array()
            .is_some_and(|mods| mods.iter().any(|entry| entry == filters::COOP))
    {
        parts.push(t("replays.search.mode.coop"));
    }
    for (key, label) in [
        ("host", "replays.filters.host"),
        ("mapAuthor", "replays.filters.mapAuthor"),
        ("recorder", "replays.search.recorder"),
        ("playerSlot", "replays.search.slot"),
    ] {
        let value = if key == "playerSlot" {
            record[key]
                .as_i64()
                .map(|number| number.to_string())
                .unwrap_or_default()
        } else {
            field(key).to_owned()
        };
        if !value.is_empty() {
            parts.push(format!("{}: {value}", t(label)));
        }
    }
    for (key, convert) in [
        ("featuredMods", 0),
        ("leaderboards", 1),
        ("factions", 2),
        ("victoryConditions", 3),
        ("tags", 4),
    ] {
        let values = record[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| {
                let text = if let Some(value) = value
                    .as_str()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    value.to_owned()
                } else if convert == 2 {
                    value.as_i64()?.to_string()
                } else {
                    return None;
                };
                Some(match convert {
                    0 if text == filters::COOP => return None,
                    0 => choice_label(&text, filters::GAME_TYPES),
                    1 if text == "global" => t("replays.search.mode.custom"),
                    1 => crate::views::leaderboard::format::leaderboard_label(&text),
                    2 => choice_label(&text, filters::FACTIONS),
                    3 => choice_label(&text, filters::VICTORIES),
                    _ => format!("#{text}"),
                })
            })
            .collect::<Vec<_>>();
        if !values.is_empty() {
            parts.push(values.join(", "));
        }
    }
    for (min, max, label, unit) in [
        ("minRating", "maxRating", "replays.search.rating", ""),
        ("minDurationMinutes", "maxDurationMinutes", "", " min"),
        ("minPlayers", "maxPlayers", "replays.column.players", ""),
        (
            "mapMinPlayers",
            "mapMaxPlayers",
            "replays.filters.mapSlots",
            "",
        ),
        ("mapMinSizeKm", "mapMaxSizeKm", "", " km"),
        ("minReviewScore", "maxReviewScore", "", "\u{2605}"),
    ] {
        let (low, high) = (record[min].as_f64(), record[max].as_f64());
        if min == "minDurationMinutes" && low == Some(5.) && high.is_none() {
            parts.push(t_args("replays.search.hideShort", &[("minutes", "5")]));
        } else if let Some(bounds) = summarize_bounds(low, high, unit) {
            parts.push(if label.is_empty() {
                bounds
            } else {
                format!("{}: {bounds}", t(label))
            });
        }
    }
    let after = field("after");
    let relative = record["afterDays"]
        .as_u64()
        .filter(|days| (1..=36_500).contains(days))
        .or_else(|| {
            [365, 1095]
                .into_iter()
                .find(|days| after == days_ago(*days))
        });
    match relative {
        Some(365) => parts.push(t("replays.search.preset.lastYear")),
        Some(1095) => parts.push(t("replays.search.presetsSummaryLastThreeYears")),
        Some(days) => parts.push(t_args(
            "replays.search.presetsSummaryAfter",
            &[("date", &days_ago(days))],
        )),
        None if !after.is_empty() && (!online || after != "2010-01-01") => {
            parts.push(t_args(
                "replays.search.presetsSummaryAfter",
                &[("date", after)],
            ));
        }
        None => {}
    }
    if !field("before").is_empty() {
        parts.push(t_args(
            "replays.search.presetsSummaryBefore",
            &[("date", field("before"))],
        ));
    }
    if let Ok(status) = serde_json::from_value::<LocalReplayStatus>(record["status"].clone()) {
        parts.push(t(search::status_filter_label(status)));
    }
    for (key, label) in [
        ("onlyRanked", "replays.filters.rankedGamesOnly"),
        ("rankedMapOnly", "replays.filters.rankedMapsOnly"),
        ("onlyWatchable", "replays.search.watchableOnly"),
    ] {
        if record[key] == true {
            parts.push(t(label));
        }
    }

    let descending = record["sortDescending"].as_bool().unwrap_or(true);
    let sort_index = if online {
        let sort =
            serde_json::from_value::<ReplaySortField>(record["sortBy"].clone()).unwrap_or_default();
        search::ONLINE_SORTS
            .iter()
            .position(|(field, _)| *field == sort)
            .unwrap_or_default()
    } else {
        search::LOCAL_SORT_VALUES
            .iter()
            .position(|value| *value == field("sortBy"))
            .unwrap_or_default()
    };
    if sort_index != 0 || !descending || parts.is_empty() {
        if parts.is_empty() {
            parts.push(t("replays.search.preset.newest"));
        }
        let label = if online {
            search::ONLINE_SORTS[sort_index].1
        } else {
            search::LOCAL_SORTS[sort_index]
        };
        parts.push(format!(
            "{} {}",
            t(label),
            if descending { "\u{2193}" } else { "\u{2191}" }
        ));
    }
    Some(parts.join(" \u{b7} "))
}

fn summarize_bounds(low: Option<f64>, high: Option<f64>, unit: &str) -> Option<String> {
    match (low, high) {
        (Some(low), Some(high)) if low == high => Some(format!("{low}{unit}")),
        (Some(low), Some(high)) => Some(t_args(
            "lobby.browser.ratingBetween",
            &[
                ("min", &format!("{low}{unit}")),
                ("max", &format!("{high}{unit}")),
            ],
        )),
        (Some(low), None) => Some(format!("{low}{unit}+")),
        (None, Some(high)) => Some(format!("\u{2264}{high}{unit}")),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn replay_preset_descriptions_cover_relative_dates_status_and_invalid_json() {
        let preset = |list: &str, query: &str| SearchPreset {
            list: list.into(),
            name: "test".into(),
            query: query.into(),
        };
        let local = preset(
            LOCAL,
            r##"{"status":"broken","replayId":"#42","afterDays":1095,"tags":["practice"]}"##,
        );
        let summary = preset_summary(&local).unwrap();
        assert!(summary.contains("#42"));
        assert!(summary.contains("#practice"));
        assert!(summary.contains(&t("replays.search.status.broken")));
        assert!(summary.contains(&t("replays.search.presetsSummaryLastThreeYears")));
        assert_eq!(preset_summary(&preset(ONLINE, "[]")), None);
        assert_eq!(
            summarize_bounds(None, Some(12.), " km"),
            Some("\u{2264}12 km".into())
        );
    }
}
