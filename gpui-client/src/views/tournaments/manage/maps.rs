mod pools;

use faf_domain::state::tourney::*;
use faf_domain::state::{MapListStatus, MapsCommand};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, Selectable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args, t_count};
use crate::theme::tokens;

use super::form::{load_status, Choices, Dialog, Field, Form};
use super::settings::format;
use super::{actions, admin, button, card, muted, row, stack, subheading, Manage};

pub(super) fn render(panel: &Manage<'_>) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let mut databases = stack(colors).child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(colors.space(2))
            .child(subheading("tournaments.maps.heading", colors))
            .child(
                actions(colors)
                    .child(edit_map(panel, None))
                    .child(import(panel)),
            ),
    );
    if event.map_db.is_empty() {
        databases = databases.child(muted(t("tournaments.maps.none"), colors));
    } else {
        databases = databases.child(
            actions(colors)
                .child(muted(t("tournaments.maps.secretHint"), colors))
                .child(panel.write(
                    "tournaments.maps.secretAll",
                    panel.admin(TourneyAdmin::MapSecret {
                        map_id: None,
                        secret: true,
                    }),
                ))
                .child(panel.write(
                    "tournaments.maps.revealAll",
                    panel.admin(TourneyAdmin::MapSecret {
                        map_id: None,
                        secret: false,
                    }),
                )),
        );
    }
    let ids = event.map_db.iter().map(|map| map.id.clone()).collect();
    databases = databases
        .child(
            panel
                .rows("map-db", ids, |panel, id| {
                    let event = panel.event;
                    let colors = panel.colors;
                    let map = event.map_db.iter().find(|map| map.id == id)?;
                    let key = if map.published {
                        "tournaments.maps.hide"
                    } else {
                        "tournaments.maps.publish"
                    };
                    let (vault_name, preview, vault_ready) =
                        panel.core.read(panel.cx).read(|state| {
                            let vault = match_vault_map(
                                map,
                                &state.maps.vault,
                                |m| &m.display_name,
                                |m| &m.folder_name,
                            );
                            let preview = vault.and_then(|m| {
                                super::super::shared::https_url(&m.thumbnail_url_large)
                                    .or_else(|| super::super::shared::https_url(&m.thumbnail_url))
                            });
                            (
                                vault.map(|m| m.display_name.clone()),
                                preview,
                                matches!(state.maps.vault_status, MapListStatus::Ready),
                            )
                        });
                    let not_in_vault = vault_ready && vault_name.is_none();
                    let url = preview
                        .or_else(|| {
                            super::super::shared::asset_url(&panel.state.asset_base, &map.image_url)
                        })
                        .or_else(|| super::super::shared::https_url(&map.image_url));
                    let name = vault_name.unwrap_or_else(|| map.name.clone());
                    let details = stack(colors)
                        .flex_1()
                        .gap(colors.space(1))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                        .child(muted(
                            t(if map.secret {
                                "tournaments.maps.secret"
                            } else if map.published {
                                "tournaments.maps.publishedLabel"
                            } else {
                                "tournaments.maps.hidden"
                            }),
                            colors,
                        ))
                        .when(not_in_vault, |details| {
                            details.child(muted(t("tournaments.pools.notInVault"), colors))
                        })
                        .when(!map.published, |details| {
                            details.child(muted(t("tournaments.maps.hiddenHint"), colors))
                        })
                        .when(not_in_vault && map.image_url.is_empty(), |details| {
                            details.child(muted(t("tournaments.pools.notInVaultHint"), colors))
                        })
                        .when(!map.description.is_empty(), |details| {
                            details.child(muted(map.description.clone(), colors))
                        });
                    let thumbnail = div()
                        .size(px(112.))
                        .flex_none()
                        .border_1()
                        .border_color(colors.border)
                        .rounded(colors.radius("md"))
                        .bg(colors.bg)
                        .overflow_hidden()
                        .children(url.map(|url| {
                            crate::http::pictures::img(url)
                                .size_full()
                                .object_fit(ObjectFit::Contain)
                        }));
                    Some(
                        stack(colors)
                            .id(SharedString::from(format!("map-db-{}", map.id)))
                            .role(Role::Group)
                            .aria_label(map.name.clone())
                            .flex_basis(px(306.))
                            .flex_grow(1.)
                            .max_w_full()
                            .p(colors.space(3))
                            .rounded(colors.radius("lg"))
                            .border_1()
                            .border_color(colors.border)
                            .bg(colors.surface)
                            .child(actions(colors).child(thumbnail).child(details))
                            .child(
                                actions(colors)
                                    .child(panel.write(
                                        if map.secret {
                                            "tournaments.maps.reveal"
                                        } else {
                                            "tournaments.maps.makeSecret"
                                        },
                                        panel.admin(TourneyAdmin::MapSecret {
                                            map_id: Some(map.id.clone()),
                                            secret: !map.secret,
                                        }),
                                    ))
                                    .child(panel.write(
                                        key,
                                        TourneyWrite::PublishMap {
                                            tournament_id: event.id.clone(),
                                            map_id: map.id.clone(),
                                            published: !map.published,
                                        },
                                    ))
                                    .child(edit_map(panel, Some(map)))
                                    .child(panel.confirm(
                                        "tournaments.maps.delete",
                                        t("tournaments.maps.delete"),
                                        TourneyWrite::DeleteMap {
                                            tournament_id: event.id.clone(),
                                            map_id: map.id.clone(),
                                        },
                                        true,
                                    )),
                            )
                            .into_any_element(),
                    )
                })
                .when(event.map_db.len() <= 8, |list| {
                    list.flex().flex_wrap().gap(colors.space(3))
                }),
        )
        .child(
            actions(colors).child(
                vault(panel)
                    .primary()
                    .icon(crate::theme::icon("search").size(px(16.))),
            ),
        );
    card("tournaments.manage.maps", colors)
        .child(
            div()
                .flex()
                .flex_col()
                .child(flow_step(
                    1,
                    "tournaments.manage.mapsStepDb",
                    databases,
                    false,
                    colors,
                ))
                .child(flow_step(
                    2,
                    "tournaments.manage.mapsStepPool",
                    pools::render(panel),
                    event.map_db.is_empty(),
                    colors,
                ))
                .child(flow_step(
                    3,
                    "tournaments.manage.mapsStepAssign",
                    pools::assignments(panel),
                    event.map_pools.is_empty(),
                    colors,
                )),
        )
        .when(event.may_edit_veto(), |node| node.child(map_veto(panel)))
        .when(event.may_configure_faction_veto(), |node| {
            node.child(faction_veto(panel))
        })
}

/// One of the three steps: its number on a line down to the next, its title
/// and what it holds. A locked one is dimmed (`.tournament-flow-step`).
fn flow_step(
    number: usize,
    title: &'static str,
    content: Div,
    locked: bool,
    colors: &crate::theme::Tokens,
) -> Div {
    let last = number == 3;
    div()
        .relative()
        .flex()
        .items_start()
        .gap(colors.space(3))
        .when(!last, |step| {
            step.pb(colors.space(4)).child(
                div()
                    .absolute()
                    .left(px(11.))
                    .top(px(24.))
                    .bottom_0()
                    .w(px(1.))
                    .bg(colors.border),
            )
        })
        .when(locked, |step| step.opacity(0.45))
        .child(
            div()
                .size(px(22.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(colors.radius("pill"))
                .border_1()
                .border_color(if locked { colors.border } else { colors.accent })
                .bg(colors.surface)
                .font_weight(FontWeight::BOLD)
                .text_size(px(11.))
                .when(locked, |number| number.text_color(colors.muted))
                .child(number.to_string()),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .pt(px(2.))
                .child(subheading(title, colors).mb(colors.space(2)))
                .child(content),
        )
}

const SPAWN_FIELDS: [(&str, &str); 4] = [
    ("team-one", "tournaments.maps.editSpawnsTeam1"),
    ("team-two", "tournaments.maps.editSpawnsTeam2"),
    ("closed", "tournaments.maps.editClosedSpawns"),
    ("closed-mex", "tournaments.maps.editClosedMex"),
];

fn edit_map(panel: &Manage<'_>, map: Option<&TourneyMap>) -> crate::controls::Button {
    let core = panel.core.clone();
    let tournament_id = panel.event.id.clone();
    let held = map.cloned();
    let asset_base = panel.state.asset_base.clone();
    let edit = map.is_some();
    let title = if edit {
        "tournaments.maps.editTitle"
    } else {
        "tournaments.maps.addTitle"
    };
    panel.dialog_button(
        if edit { "tournaments.maps.edit" } else { title },
        move || {
            let id = tournament_id.clone();
            let map_id = held.as_ref().map_or_else(String::new, |map| map.id.clone());
            let spec = held
                .as_ref()
                .and_then(|map| map.spec.clone())
                .unwrap_or_default();
            let mut sizes: Choices = vec![(String::new(), t("tournaments.maps.sizeUnset"))];
            for km in ["5x5", "10x10", "20x20", "40x40", "81x81"] {
                sizes.push((
                    km.to_string(),
                    t_args("tournaments.maps.sizeOption", &[("size", km)]),
                ));
            }
            if !spec.size.is_empty() && !sizes.iter().any(|(size, _)| *size == spec.size) {
                sizes.push((spec.size.clone(), spec.size.clone()));
            }
            let mut fields = vec![
                Field::text(
                    "name",
                    "tournaments.maps.name",
                    held.as_ref().map_or("", |map| &map.name),
                )
                .placeholder("tournaments.maps.namePlaceholder"),
                Field::area(
                    "description",
                    "tournaments.maps.description",
                    held.as_ref().map_or("", |map| &map.description),
                ),
                Field::note(t("tournaments.maps.descriptionHint")),
                Field::check(
                    "published",
                    "tournaments.maps.publishedLabel",
                    held.as_ref().is_some_and(|map| map.published),
                ),
                Field::select("size", t("tournaments.maps.sizeLabel"), &spec.size, sizes),
            ];
            for ((id, key), slots) in SPAWN_FIELDS.into_iter().zip([
                spec.team1_spawns,
                spec.team2_spawns,
                spec.closed_spawns,
                spec.closed_mex_spawns,
            ]) {
                fields.push(Field::chips(
                    id,
                    key,
                    (1..=16).map(|n| (n.to_string(), n.to_string())).collect(),
                    slots.iter().map(ToString::to_string).collect(),
                ));
            }
            let existing = held.as_ref().filter(|map| !map.image_url.is_empty());
            let image = existing.and_then(|map| {
                super::super::shared::asset_url(&asset_base, &map.image_url)
                    .or_else(|| super::super::shared::https_url(&map.image_url))
            });
            fields.push(Field::map_image(existing.is_some()));
            fields.push(Field::note(t("tournaments.maps.imageHint")));
            if existing.is_some() {
                fields.push(
                    Field::check("remove", "tournaments.maps.removeImage", false)
                        .when(|v| v.text("image").is_empty()),
                );
            }
            Dialog::new(&core, title, "tournaments.maps.save", fields, move |v| {
                let spec = normalize_spec(MapSpec {
                    size: v.text("size").into(),
                    team1_spawns: slots(v.list("team-one")),
                    team2_spawns: slots(v.list("team-two")),
                    closed_spawns: slots(v.list("closed")),
                    closed_mex_spawns: slots(v.list("closed-mex")),
                });
                let map = MapDraft {
                    id: map_id.clone(),
                    name: v.text("name").trim().to_string(),
                    description: v.text("description").to_string(),
                    spec,
                    published: v.flag("published"),
                    image: (!v.text("image").is_empty()).then(|| v.text("image").to_string()),
                    remove_image: v.flag("remove") && v.text("image").is_empty(),
                };
                map.is_submittable().then(|| TourneyWrite::SaveMap {
                    tournament_id: id.clone(),
                    map,
                })
            })
            .cancel_label("tournaments.maps.cancel")
            .extra(move |form, _, cx| {
                let colors = tokens(cx);
                div().children(
                    image
                        .as_ref()
                        .filter(|_| {
                            !form.values.flag("remove") && form.values.text("image").is_empty()
                        })
                        .map(|url| {
                            crate::http::pictures::img(url.clone())
                                .max_h(colors.space(4) * 8.)
                                .object_fit(ObjectFit::Contain)
                        }),
                )
            })
        },
    )
}

fn normalize_spec(spec: MapSpec) -> Option<MapSpec> {
    (spec != MapSpec::default()).then_some(spec)
}

fn slots(values: &[String]) -> Vec<i32> {
    let mut slots: Vec<_> = values.iter().filter_map(|v| v.parse().ok()).collect();
    slots.sort_unstable();
    slots.dedup();
    slots
}

fn vault(panel: &Manage<'_>) -> crate::controls::Button {
    let core = panel.core.clone();
    let id = panel.event.id.clone();
    let existing: Vec<_> = panel
        .event
        .map_db
        .iter()
        .map(|map| map_key(&map.name))
        .collect();
    panel.open("tournaments.maps.addFromVault", move |window, cx| {
        let load = core.read(cx).read(|state| {
            matches!(
                state.maps.vault_status,
                MapListStatus::Idle | MapListStatus::Failed { .. }
            )
        });
        if load {
            core.read(cx).dispatch(MapsCommand::LoadVault);
        }
        let id = id.clone();
        let existing = existing.clone();
        Dialog::new(
            &core,
            "tournaments.maps.addFromVault",
            "tournaments.maps.addPicked",
            vec![Field::text("vault-query", "tournaments.maps.search", "")
                .placeholder("tournaments.maps.searchPlaceholder")],
            move |v| {
                let name = v.text("map-name");
                if name.is_empty() || v.text("vault-query").trim() != v.text("picked-query") {
                    return None;
                }
                Some(TourneyWrite::SaveMap {
                    tournament_id: id.clone(),
                    map: MapDraft {
                        name: name.into(),
                        image: (!v.text("map-preview").is_empty())
                            .then(|| v.text("map-preview").to_string()),
                        ..Default::default()
                    },
                })
            },
        )
        .cancel_label("tournaments.maps.cancel")
        .extra(move |form, _, cx| vault_choices(form, &existing, cx))
        .open(window, cx);
    })
}

fn vault_choices(form: &Form, existing: &[String], cx: &mut Context<Form>) -> Div {
    let query = form.values.text("vault-query").trim().to_string();
    let needle = query.to_lowercase();
    let (maps, status) = form.core.read(cx).read(|state| {
        let found = if needle.chars().count() < 2 {
            Vec::new()
        } else {
            state
                .maps
                .vault
                .iter()
                .filter(|map| {
                    !map.hidden
                        && (map.display_name.to_lowercase().contains(&needle)
                            || map.folder_name.to_lowercase().contains(&needle))
                })
                .take(30)
                .cloned()
                .collect()
        };
        (found, state.maps.vault_status.clone())
    });
    let colors = tokens(cx).clone();
    let busy = form.busy(cx);
    let selected = form.values.text("map-name");
    let selected_version = form.values.number("map-version");
    let mut body = stack(&colors);
    match status {
        MapListStatus::Loading => {
            body = body.child(muted(t("tournaments.maps.vaultLoading"), &colors));
        }
        MapListStatus::Failed { ref reason, .. } => {
            let core = form.core.clone();
            body = body.child(muted(reason.clone(), &colors)).child(
                actions(&colors).child(
                    button("organiser-retry-vault", t("common.retry"))
                        .on_click(move |_, _, cx| core.read(cx).dispatch(MapsCommand::LoadVault)),
                ),
            );
        }
        _ => {}
    }
    if maps.is_empty() && !matches!(status, MapListStatus::Loading) {
        body = body.child(muted(
            t(if needle.chars().count() < 2 {
                "tournaments.maps.searchHint"
            } else {
                "tournaments.maps.searchEmpty"
            }),
            &colors,
        ));
    }
    body.children(maps.into_iter().map(|map| {
        let name = map.display_name.clone();
        let id = map.version_id;
        let is_selected = selected == name && selected_version == Some(id);
        let already = existing.contains(&map_key(&name));
        let picture = [&map.thumbnail_url_large, &map.thumbnail_url]
            .into_iter()
            .find(|url| url.starts_with("https://content.faforever.com/"))
            .cloned()
            .unwrap_or_default();
        let query = query.clone();
        row(&colors, name.clone())
            .id(("manage-vault-map", id as usize))
            .child(muted(
                t_args("tournaments.maps.version", &[("version", &map.version)]),
                &colors,
            ))
            .when(map.max_players > 0, |row| {
                row.child(muted(
                    t_count("tournaments.maps.players", i64::from(map.max_players)),
                    &colors,
                ))
            })
            .child(
                button(
                    "manage-vault-map-select",
                    t(if already {
                        "tournaments.maps.alreadyAdded"
                    } else {
                        "tournaments.maps.addTitle"
                    }),
                )
                .toggled(is_selected)
                .selected(is_selected)
                .disabled(busy || already)
                .on_click(cx.listener(move |form, _, _, cx| {
                    form.set("map-name", name.clone(), cx);
                    form.set("map-version", id.to_string(), cx);
                    form.set("map-preview", picture.clone(), cx);
                    form.set("picked-query", query.clone(), cx);
                })),
            )
    }))
}

fn import(panel: &Manage<'_>) -> crate::controls::Button {
    let core = panel.core.clone();
    let current_id = panel.event.id.clone();
    let existing: Vec<_> = panel
        .event
        .map_db
        .iter()
        .map(|map| map_key(&map.name))
        .collect();
    panel.open("tournaments.maps.importOpen", move |window, cx| {
        let id = current_id.clone();
        let existing = existing.clone();
        core.read(cx).dispatch(TourneyRead::LoadCopySources);
        Dialog::new(
            &core,
            "tournaments.maps.importTitle",
            "tournaments.maps.importSelected",
            vec![
                Field::note(t("tournaments.maps.importHint")),
                Field::text("import-query", "tournaments.maps.importSearch", "")
                    .placeholder("tournaments.maps.importSearch")
                    .when(|v| !v.text("source").is_empty()),
            ],
            move |v| {
                let source = v.text("source");
                let picked = MapPick {
                    map_ids: v.list("import-maps").to_vec(),
                    pool_ids: v.list("import-pools").to_vec(),
                };
                if source.is_empty() || (picked.map_ids.is_empty() && picked.pool_ids.is_empty()) {
                    return None;
                }
                Some(admin(
                    id.clone(),
                    TourneyAdmin::CopyMaps {
                        source_id: source.to_string(),
                        picked: Some(picked),
                    },
                ))
            },
        )
        .extra({
            let current_id = current_id.clone();
            move |form, _, cx| import_choices(form, &current_id, &existing, cx)
        })
        .open(window, cx);
    })
}

fn import_choices(
    form: &Form,
    current_id: &str,
    existing: &[String],
    cx: &mut Context<Form>,
) -> Div {
    let core = form.core.clone();
    let (sources, sources_status, selected, status) = core.read(cx).read(|state| {
        let s = &state.tourney;
        (
            s.copy_sources.clone(),
            s.copy_sources_status.clone(),
            s.copy_source
                .as_ref()
                .filter(|selected| selected.tournament_id == form.values.text("source"))
                .cloned(),
            s.copy_source_status.clone(),
        )
    });
    let colors = tokens(cx).clone();
    let query = form.values.text("import-query").trim().to_lowercase();
    let source = form.values.text("source");
    let busy = form.busy(cx);
    let choices = sources
        .iter()
        .filter(|candidate| {
            candidate.id != current_id
                && candidate.may_copy
                && (candidate.map_count > 0 || candidate.pool_count > 0)
        })
        .collect::<Vec<_>>();
    let status_text = |status: &TourneyLoadStatus| {
        if matches!(status, TourneyLoadStatus::Loading) {
            Some(muted(t("tournaments.maps.importLoading"), &colors))
        } else {
            load_status(status, &colors)
        }
    };
    let mut body = stack(&colors)
        .children(status_text(&sources_status))
        .when(
            matches!(sources_status, TourneyLoadStatus::Ready) && choices.is_empty(),
            |body| body.child(muted(t("tournaments.maps.importNothing"), &colors)),
        )
        .when(!choices.is_empty(), |body| {
            body.child(card("tournaments.maps.importSource", &colors).child(
                actions(&colors).children(choices.into_iter().map(|candidate| {
                    let id = candidate.id.clone();
                    let core = core.clone();
                    button(
                        SharedString::from(format!("map-import-{id}")),
                        t_args(
                            "tournaments.maps.importSourceOption",
                            &[
                                ("name", &candidate.name),
                                ("maps", &candidate.map_count.to_string()),
                                ("pools", &candidate.pool_count.to_string()),
                            ],
                        ),
                    )
                    .selected(source == id)
                    .toggled(source == id)
                    .disabled(busy || matches!(status, TourneyLoadStatus::Loading))
                    .on_click(cx.listener(move |form, _, _, cx| {
                        form.set("source", id.clone(), cx);
                        form.clear_selection("import-maps");
                        form.clear_selection("import-pools");
                        core.read(cx).dispatch(TourneyRead::LoadCopySource {
                            tournament_id: id.clone(),
                        });
                    }))
                })),
            ))
        });
    if source.is_empty() {
        return body;
    }
    body = body.children(status_text(&status));
    if let Some(selected) = selected.filter(|_| matches!(status, TourneyLoadStatus::Ready)) {
        let shown = selected
            .maps
            .into_iter()
            .filter(|map| map.name.to_lowercase().contains(&query))
            .collect::<Vec<_>>();
        let mut maps = card("tournaments.maps.importMaps", &colors)
            .when(shown.is_empty(), |body| {
                body.child(muted(t("tournaments.maps.importNoMaps"), &colors))
            });
        for map in shown {
            let already = existing.contains(&map_key(&map.name));
            maps = maps.child(import_item(
                form,
                cx,
                "import-maps",
                map.id,
                if map.name.trim().is_empty() {
                    t("tournaments.maps.importUnnamed")
                } else {
                    map.name
                },
                busy || already,
                already,
            ));
        }
        let pools = card("tournaments.maps.importPools", &colors).children(
            selected.pools.into_iter().map(|pool| {
                let details = t_args(
                    "tournaments.maps.importPoolFacts",
                    &[
                        ("count", &pool.map_ids.len().to_string()),
                        ("bo", &pool.best_of.unwrap_or(1).to_string()),
                    ],
                );
                import_item(
                    form,
                    cx,
                    "import-pools",
                    pool.id,
                    format!("{} ({details})", pool.name),
                    busy,
                    false,
                )
            }),
        );
        let command = admin(
            current_id.to_owned(),
            TourneyAdmin::CopyMaps {
                source_id: source.into(),
                picked: None,
            },
        );
        body.child(pools).child(maps).child(
            actions(&colors).child(
                button("manage-import-all", t("tournaments.maps.importAll"))
                    .disabled(busy)
                    .on_click(cx.listener(move |form, _, window, cx| {
                        form.run(command.clone(), window, cx)
                    })),
            ),
        )
    } else {
        body
    }
}

fn import_item(
    form: &Form,
    cx: &Context<Form>,
    field: &'static str,
    id: String,
    name: String,
    disabled: bool,
    already: bool,
) -> impl IntoElement {
    let checked = form.values.list(field).contains(&id);
    let label = if already {
        format!("{name} · {}", t("tournaments.maps.importHave"))
    } else {
        name
    };
    let item = crate::checkbox::Checkbox::new(SharedString::from(format!("{field}-{id}")))
        .text_label(cx, label)
        .checked(checked)
        .disabled(disabled)
        .on_click(
            cx.listener(move |form, checked: &bool, _, cx| form.select(field, &id, *checked, cx)),
        );
    let colors = tokens(cx);
    actions(colors).child(item).when(already, |row| {
        row.child(muted(t("tournaments.maps.importHaveTitle"), colors))
    })
}

fn map_veto(panel: &Manage<'_>) -> Div {
    let core = panel.core.clone();
    let tournament_id = panel.event.id.clone();
    let veto = panel.event.veto.clone();
    card("tournaments.form.vetoLegend", panel.colors)
        .child(muted(t("tournaments.veto.saveHint"), panel.colors))
        .child(actions(panel.colors).child(panel.dialog_button(
            "tournaments.form.vetoLegend",
            move || {
                let id = tournament_id.clone();
                let mut fields = Vec::new();
                format::veto_fields(&mut fields, veto.clone(), false);
                let veto = veto.clone();
                Dialog::new(
                    &core,
                    "tournaments.form.vetoLegend",
                    "tournaments.veto.save",
                    fields,
                    move |v| {
                        let config = format::read_veto(v);
                        (config != veto)
                            .then(|| admin(id.clone(), TourneyAdmin::SetVeto { config }))
                    },
                )
            },
        )))
}

fn faction_veto(panel: &Manage<'_>) -> Div {
    let core = panel.core.clone();
    let tournament_id = panel.event.id.clone();
    let held = panel.event.faction_veto;
    card("tournaments.faction.adminTitle", panel.colors)
        .child(muted(t("tournaments.faction.adminHint"), panel.colors))
        .child(actions(panel.colors).child(panel.dialog_button(
            "tournaments.faction.adminTitle",
            move || {
                let tournament_id = tournament_id.clone();
                Dialog::new(
                    &core,
                    "tournaments.faction.adminTitle",
                    "tournaments.form.save",
                    vec![
                        Field::check("enabled", "tournaments.faction.adminEnabled", held.enabled),
                        Field::text("bans", "tournaments.faction.adminBans", held.bans)
                            .when(|v| v.flag("enabled")),
                        Field::text("picks", "tournaments.faction.adminPicks", held.picks)
                            .when(|v| v.flag("enabled")),
                    ],
                    move |v| {
                        let enabled = v.flag("enabled");
                        let config = FactionVetoConfig {
                            enabled,
                            bans: if enabled {
                                v.number("bans")?
                            } else {
                                held.bans
                            },
                            picks: if enabled {
                                v.number("picks")?
                            } else {
                                held.picks
                            },
                        };
                        config
                            .is_submittable()
                            .then(|| TourneyWrite::SetFactionVeto {
                                tournament_id: tournament_id.clone(),
                                config,
                            })
                    },
                )
            },
        )))
}

#[cfg(test)]
mod tests {
    use super::{normalize_spec, slots, MapSpec};

    #[test]
    fn manage_map_spawn_slots_are_sorted_and_unique() {
        let selected = vec!["5".into(), "1".into(), "3".into(), "3".into()];
        assert_eq!(super::slots(&selected), vec![1, 3, 5]);
    }

    #[test]
    fn manage_map_spec_keeps_only_nonempty_specs() {
        assert!(normalize_spec(MapSpec::default()).is_none());
        let sized = MapSpec {
            size: "10".into(),
            ..Default::default()
        };
        assert_eq!(normalize_spec(sized.clone()), Some(sized));
        assert_eq!(slots(&["3".into(), "1".into(), "3".into()]), [1, 3]);
    }
}
