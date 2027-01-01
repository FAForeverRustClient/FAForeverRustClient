use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use faf_domain::protocol::{map_generator::is_generated_map, map_generator_name};
use faf_domain::state::tourney::{match_vault_map, BracketSide, PoolAction, TourneyMap};
use faf_domain::state::{AppState, MapGeneratorCommand, MapsCommand};
use gpui_kit::component::WindowExt;

use super::super::super::site::rich_document;
use super::*;
use crate::i18n::{t_args, t_plural};
use crate::views::map_zoom;

/// What the map grids of one event keep between draws.
#[derive(Default)]
pub(super) struct Kept {
    lists: RefCell<HashMap<String, ListState>>,
    /// Where the vault has the maps named here, with the version found there,
    /// or `None` for one it lacks. Finding a map walks the whole catalogue.
    places: RefCell<HashMap<String, Option<(usize, i32)>>>,
    /// The previews of generated maps, read from their data URLs.
    art: RefCell<HashMap<String, Arc<Image>>>,
}

impl Kept {
    /// The maps changed, so the vault may have a map elsewhere or for the
    /// first time.
    pub(super) fn forget_places(&self) {
        self.places.borrow_mut().clear();
    }

    pub(super) fn forget_art(&self) {
        self.art.borrow_mut().clear();
    }

    /// [`record`], looked up once until the maps change.
    fn record<'a>(
        &self,
        map: &TourneyMap,
        state: &'a AppState,
    ) -> Option<&'a faf_domain::state::VaultMap> {
        let vault = &state.maps.vault;
        let held = self.places.borrow().get(&map.name).copied();
        match held {
            Some(None) => return None,
            // The state can be a step ahead of the event that clears this.
            Some(Some((place, version))) => {
                if let Some(found) = vault.get(place).filter(|m| m.version_id == version) {
                    return Some(found);
                }
            }
            None => {}
        }
        let found = record(map, state);
        let place = found.and_then(|found| {
            let place = vault.iter().position(|m| std::ptr::eq(&**m, found))?;
            Some((place, found.version_id))
        });
        self.places.borrow_mut().insert(map.name.clone(), place);
        found
    }

    /// The preview `data` of the generated map `name` as a picture.
    fn art(&self, name: &str, data: &str) -> Option<Arc<Image>> {
        let held = self.art.borrow().get(name).cloned();
        if held.is_some() {
            return held;
        }
        let bytes = crate::views::play::maps::png_data_bytes(data)?;
        let art = Arc::new(Image::from_bytes(ImageFormat::Png, bytes));
        self.art.borrow_mut().insert(name.to_owned(), art.clone());
        Some(art)
    }

    /// The scroll state of the grid `key`, holding `rows` rows.
    fn list(&self, key: &str, rows: usize) -> ListState {
        let mut lists = self.lists.borrow_mut();
        let list = lists
            .entry(key.to_owned())
            .or_insert_with(|| ListState::new(rows, ListAlignment::Top, px(220.)));
        let old = list.item_count();
        if old != rows {
            list.splice(old.min(rows)..old, rows.saturating_sub(old));
        }
        list.clone()
    }
}

pub(super) fn render(
    event: &Tourney,
    state: &AppState,
    d: &DetailContext<'_>,
    organiser: bool,
    cx: &Context<TournamentsView>,
) -> Div {
    let colors = d.colors;
    let kept = &d.ui.read(cx).map_grids;
    let visible = event
        .map_db
        .iter()
        .filter(|map| organiser || map.published)
        .collect::<Vec<_>>();
    let pools = event
        .map_pools
        .iter()
        .filter(|pool| organiser || pool.published)
        .collect::<Vec<_>>();
    let only_pool = pools.len() == 1 && !visible.is_empty() && {
        let ids = pools[0]
            .map_ids
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        ids == visible.iter().map(|map| map.id.as_str()).collect()
    };
    let mut page = stack(colors).gap(px(28.));
    if organiser {
        let hidden = visible.iter().filter(|map| !map.published).count();
        page = page.child(
            panel(colors).child(
                actions(colors)
                    .child(
                        stack(colors)
                            .flex_1()
                            .gap(colors.space(1))
                            .child(panel_label(
                                "tourney-map-database",
                                t("tournaments.maps.database"),
                                colors,
                            ))
                            .child(
                                muted(
                                    t_args(
                                        "tournaments.maps.databaseCounts",
                                        &[
                                            ("total", &visible.len().to_string()),
                                            ("published", &(visible.len() - hidden).to_string()),
                                            ("hidden", &hidden.to_string()),
                                        ],
                                    ),
                                    colors,
                                )
                                .text_size(px(12.)),
                            ),
                    )
                    .child(jump(
                        "tourney-manage-maps",
                        "tournaments.maps.manage",
                        Section::Manage,
                        cx,
                    )),
            ),
        );
    }
    if !pools.is_empty() || organiser {
        let mut group = stack(colors).child(
            actions(colors)
                .child(panel_label(
                    "tourney-map-pools",
                    t("tournaments.maps.pools"),
                    colors,
                ))
                .child(
                    muted(
                        t(if organiser {
                            "tournaments.maps.poolsHintOrganiser"
                        } else {
                            "tournaments.maps.poolsHint"
                        }),
                        colors,
                    )
                    .text_size(px(12.)),
                ),
        );
        if pools.is_empty() {
            group = group.child(muted(t("tournaments.maps.noPools"), colors).text_size(px(13.)));
        }
        for pool in pools {
            let picks = pool
                .sequence
                .iter()
                .filter(|step| step.action == PoolAction::Pick)
                .count() as i32;
            let best_of = pool.best_of.unwrap_or(picks + 1);
            let steps = pool.map_ids.len().saturating_sub(1);
            let assignments = event
                .pool_assign
                .iter()
                .filter(|a| a.pool_id == pool.id)
                .map(|a| round_key(&a.round))
                .collect::<Vec<_>>();
            let maps = event
                .pool_maps(pool)
                .into_iter()
                .filter(|map| organiser || map.published || map.masked)
                .collect::<Vec<_>>();
            let mut block = page_panel(colors)
                .p(colors.space(4))
                .id((
                    ElementId::from("tourney-map-pool"),
                    SharedString::from(pool.id.clone()),
                ))
                .child(
                    actions(colors)
                        .child(
                            heading("pool-title", pool.name.clone())
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            muted(
                                t_plural(
                                    "tournaments.maps.poolCount",
                                    pool.map_ids.len() as i64,
                                    &[("bestOf", &best_of.to_string())],
                                ),
                                colors,
                            )
                            .text_size(px(12.))
                            .flex_1(),
                        )
                        .when(organiser && assignments.is_empty(), |row| {
                            row.child(present::badge(
                                t("tournaments.maps.notAssigned"),
                                colors.muted,
                                colors,
                            ))
                        })
                        .when(organiser && !pool.published, |p| {
                            p.child(present::badge(
                                t("tournaments.maps.hidden"),
                                colors.warn,
                                colors,
                            ))
                            .when(pool.publish_at.is_some(), |p| {
                                p.child(with_hint(
                                    present::badge(
                                        t("tournaments.pools.scheduledBadge"),
                                        colors.muted,
                                        colors,
                                    )
                                    .id("tourney-pool-scheduled"),
                                    "tournaments.pools.scheduledHint",
                                ))
                            })
                        }),
                )
                .when(!assignments.is_empty(), |p| {
                    p.child(muted(
                        t_args(
                            "tournaments.maps.usedFor",
                            &[("rounds", &assignments.join(", "))],
                        ),
                        colors,
                    ))
                });
            if organiser && !pool.published {
                block = block.children(pool.publish_at.map(|at| {
                    muted(
                        t_args(
                            "tournaments.pools.scheduled",
                            &[("when", &present::date(Some(at), true))],
                        ),
                        colors,
                    )
                }));
            }
            let warning = if organiser && pool.sequence.is_empty() {
                Some(t("tournaments.maps.noOrder"))
            } else if organiser && (pool.sequence.len() != steps || picks != best_of - 1) {
                Some(t_args(
                    "tournaments.maps.orderMismatch",
                    &[
                        ("steps", &steps.to_string()),
                        ("picks", &(best_of - 1).to_string()),
                    ],
                ))
            } else {
                None
            };
            group = group.child(
                block
                    .child(if maps.is_empty() {
                        muted(t("tournaments.pools.empty"), colors).into_any_element()
                    } else {
                        let key = format!("pool:{}", pool.id);
                        grid(kept, &key, maps, event, state, d, organiser, only_pool)
                    })
                    .children(warning.map(|message| {
                        div()
                            .text_size(px(12.))
                            .text_color(colors.color("warn-text"))
                            .child(message)
                    })),
            );
        }
        page = page.child(group);
    }
    if !only_pool {
        page = page.child(
            stack(colors)
                .id("tourney-all-maps")
                .child(panel_label("all-maps", t("tournaments.maps.all"), colors))
                .child(if visible.is_empty() {
                    muted(
                        t(if organiser {
                            "tournaments.maps.emptyOrganiser"
                        } else {
                            "tournaments.maps.empty"
                        }),
                        colors,
                    )
                    .text_size(px(13.))
                    .into_any_element()
                } else {
                    grid(kept, "all", visible, event, state, d, organiser, true)
                }),
        );
    }
    page
}

pub(in crate::views::tournaments) fn lookup(
    event: &Tourney,
    state: &AppState,
    organiser: bool,
) -> Vec<faf_domain::AppCommand> {
    if state.session.offline_auth {
        return Vec::new();
    }
    let visible = || {
        event.map_db.iter().filter(|map| {
            !map.masked
                && (organiser || (map.published && !map.secret))
                && !map.name.trim().is_empty()
        })
    };
    let mut names = HashSet::new();
    let display_names = visible()
        .filter(|map| !is_generated_map(&map.name) && record(map, state).is_none())
        .map(|map| map.name.clone())
        .filter(|name| names.insert(name.to_lowercase()))
        .collect::<Vec<_>>();
    let mut commands = Vec::new();
    if !display_names.is_empty() {
        commands.push(MapsCommand::ResolveVaultNames { display_names }.into());
    }
    let map_names = visible()
        .filter(|map| {
            is_generated_map(&map.name) && !state.map_generator.previews.contains_key(&map.name)
        })
        .map(|map| map.name.clone())
        .filter(|name| names.insert(name.to_lowercase()))
        .collect::<Vec<_>>();
    if !map_names.is_empty() {
        commands.push(MapGeneratorCommand::LoadPreviews { map_names }.into());
    }
    commands
}

pub(super) fn map_name(event: &Tourney, id: &str) -> String {
    event
        .map_db
        .iter()
        .find(|map| map.id == id)
        .map_or_else(|| id.to_owned(), |map| map.name.clone())
}

fn record<'a>(map: &TourneyMap, state: &'a AppState) -> Option<&'a faf_domain::state::VaultMap> {
    match_vault_map(
        map,
        &state.maps.vault,
        |m| &m.display_name,
        |m| &m.folder_name,
    )
    .map(|m| &**m)
}

#[derive(Clone)]
struct Tile {
    id: String,
    name: String,
    seed: Option<String>,
    size: Option<String>,
    picture: Option<ImageSource>,
    generated: bool,
    masked: bool,
    status: Vec<String>,
    /// "Secret · Hidden Map 2", for the organiser.
    secret: Option<String>,
    /// In no pool and no round yet, for the organiser.
    unused: bool,
    used: Vec<String>,
    info: Vec<(String, String)>,
    note: String,
    base: String,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn grid(
    kept: &Kept,
    key: &str,
    maps: Vec<&TourneyMap>,
    event: &Tourney,
    state: &AppState,
    d: &DetailContext<'_>,
    organiser: bool,
    details: bool,
) -> AnyElement {
    let tiles = maps
        .into_iter()
        .map(|map| {
            // View as player can hide a secret map even when the organiser's payload has its real name.
            let masked =
                map.masked || (d.display.player_view && event.viewer.organiser && map.secret);
            let generated = !masked && is_generated_map(&map.name);
            let decoded = generated
                .then(|| map_generator_name::decode(&map.name))
                .flatten();
            let vault = (!masked).then(|| kept.record(map, state)).flatten();
            let picture = if masked {
                None
            } else {
                shared::map_picture(map, vault, &state.tourney.asset_base, &state.maps)
            };
            let picture = picture
                .map(|url| ImageSource::from(SharedString::from(url)))
                .or_else(|| {
                    if !generated {
                        return None;
                    }
                    let data = state.map_generator.previews.get(&map.name)?;
                    kept.art(&map.name, data).map(ImageSource::from)
                });
            let spec = map.spec.as_ref().filter(|_| !masked);
            let size = spec
                .map(|spec| spec.size.trim())
                .filter(|size| !size.is_empty())
                .map(str::to_owned)
                .or_else(|| {
                    decoded
                        .as_ref()
                        .map(|map| map_size(map.map_size, map.map_size))
                })
                .or_else(|| {
                    vault
                        .filter(|map| map.width > 0 && map.height > 0)
                        .map(|map| map_size(map.width as u32, map.height as u32))
                });
            let info = spec
                .map(|s| {
                    [
                        ("tournaments.maps.spawnsTeam1", &s.team1_spawns),
                        ("tournaments.maps.spawnsTeam2", &s.team2_spawns),
                        ("tournaments.maps.closedSpawns", &s.closed_spawns),
                        ("tournaments.maps.closedMex", &s.closed_mex_spawns),
                    ]
                    .into_iter()
                    .filter(|(_, slots)| !slots.is_empty())
                    .map(|(key, slots)| {
                        (
                            t(key),
                            slots
                                .iter()
                                .map(i32::to_string)
                                .collect::<Vec<_>>()
                                .join(", "),
                        )
                    })
                    .collect()
                })
                .unwrap_or_default();
            let used = event
                .round_maps
                .iter()
                .filter(|r| r.map_ids.contains(&map.id))
                .map(|r| round_key(&r.round))
                .collect::<Vec<_>>();
            let status = if organiser && !map.published {
                vec![t("tournaments.maps.hidden")]
            } else {
                Vec::new()
            };
            let secret = (organiser && map.secret).then(|| {
                let number = event
                    .map_db
                    .iter()
                    .filter(|held| held.secret)
                    .position(|held| held.id == map.id)
                    .map_or(0, |i| i + 1);
                t_args(
                    "tournaments.maps.secretBadge",
                    &[("number", &number.to_string())],
                )
            });
            let unused = organiser
                && used.is_empty()
                && !event
                    .map_pools
                    .iter()
                    .any(|pool| pool.map_ids.contains(&map.id));
            Tile {
                id: map.id.clone(),
                name: if map.masked {
                    map.name.clone()
                } else if masked {
                    t("tournaments.maps.hidden")
                } else {
                    map.name.clone()
                },
                seed: decoded
                    .map(|map| format!("{} · {}", map.version, map.seed))
                    .or_else(|| {
                        generated.then(|| {
                            map.name
                                .splitn(5, '_')
                                .nth(4)
                                .unwrap_or(&map.name)
                                .to_owned()
                        })
                    }),
                size,
                picture,
                generated,
                masked,
                status,
                secret,
                unused,
                used,
                info,
                note: if masked {
                    String::new()
                } else {
                    map.description.clone()
                },
                base: state.tourney.asset_base.clone(),
            }
        })
        .collect::<Vec<_>>();
    let columns = if d.narrow { 3 } else { 5 };
    if tiles.len() <= 40 {
        return tile_grid(&tiles, columns, d.colors, details).into_any_element();
    }
    let len = tiles.len().div_ceil(columns);
    let palette = d.colors.clone();
    list_element(kept.list(key, len), tiles, columns, palette, details, len)
}

fn list_element(
    list_state: ListState,
    tiles: Vec<Tile>,
    columns: usize,
    colors: Tokens,
    details: bool,
    len: usize,
) -> AnyElement {
    crate::scrollbars::variable(
        list_state.clone(),
        list(list_state, move |i, _, _| {
            tile_grid(
                &tiles[i * columns..(i * columns + columns).min(tiles.len())],
                columns,
                &colors,
                details,
            )
            .py(colors.space(1))
            .into_any_element()
        })
        .w_full()
        .h(px(
            (len as f32 * if details { 316. } else { 282. }).clamp(180., 540.)
        )),
    )
    .into_any_element()
}

/// The side of a map's picture, about that of a card in the map vault.
const TILE: f32 = 224.;

fn tile_grid(tiles: &[Tile], columns: usize, colors: &Tokens, details: bool) -> Div {
    // A map is as large with one in the pool as with twenty.
    let gaps = 14. * (columns - 1) as f32;
    div()
        .w_full()
        .max_w(px(TILE * columns as f32 + gaps))
        .grid()
        .grid_cols(columns as u16)
        .gap(px(14.))
        .items_start()
        .children(tiles.iter().map(|map| tile(map, colors, details)))
}

fn tile(map: &Tile, colors: &Tokens, details: bool) -> Stateful<Div> {
    let label = if map.generated {
        t("tournaments.maps.generated")
    } else {
        map.name.clone()
    };
    let picture_bg = colors.color("picture-backdrop");
    let face = div()
        .relative()
        .w_full()
        .aspect_ratio(1.)
        .overflow_hidden()
        .flex()
        .justify_center()
        .items_center()
        .rounded(colors.radius("lg"))
        .border_1()
        .border_color(colors.border)
        .bg(picture_bg)
        .child(if let Some(picture) = &map.picture {
            crate::http::pictures::img(picture.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        } else if map.generated {
            img(ImageSource::from(
                crate::map_placeholder::generated_placeholder(),
            ))
            .size_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element()
        } else {
            muted(
                t(if map.masked {
                    "tournaments.maps.hidden"
                } else {
                    "tournaments.maps.noImage"
                }),
                colors,
            )
            .text_size(px(12.))
            .pb(px(30.))
            .into_any_element()
        })
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .items_end()
                .justify_between()
                .gap(colors.space(2))
                .pt(px(24.))
                .pb(colors.space(2))
                .px(px(10.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(picture_bg.opacity(0.), 0.),
                    linear_color_stop(picture_bg, 1.),
                ))
                .text_color(colors.color("on-picture"))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .children(map.size.as_ref().map(|size| {
                    div()
                        .flex_none()
                        .rounded(colors.radius("pill"))
                        .px(px(6.))
                        .bg(picture_bg)
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t_args("tournaments.maps.sizeShort", &[("size", size)]))
                })),
        );
    let mut face = face.id("picture");
    if let Some(picture) = &map.picture {
        let group = SharedString::from(format!("tourney-map-{}", map.id));
        let label = t_args("maps.preview.enlarge", &[("name", &map.name)]);
        let open = {
            let (name, picture) = (map.name.clone(), picture.clone());
            move |window: &mut Window, cx: &mut App| preview(&name, &picture, window, cx)
        };
        let ring = colors.accent;
        face = face
            .group(group.clone())
            .role(Role::Button)
            .aria_label(label)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .hover(move |style| style.border_color(ring))
            .focus_visible(move |style| style.border_color(ring))
            .child(
                div()
                    .absolute()
                    .right(colors.space(2))
                    .top(colors.space(2))
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("md"))
                    .bg(picture_bg.opacity(0.75))
                    .text_color(colors.color("on-picture"))
                    .opacity(0.7)
                    .group_hover(group, |hint| hint.opacity(1.))
                    .child(crate::theme::icon("search").size(px(15.))),
            )
            .on_click({
                let open = open.clone();
                move |_, window, cx| open(window, cx)
            })
            .on_key_down({
                let open = open.clone();
                move |event: &KeyDownEvent, window, cx| {
                    if !event.is_held
                        && !event.keystroke.modifiers.modified()
                        && matches!(event.keystroke.key.as_str(), "enter" | "space")
                    {
                        open(window, cx);
                        cx.stop_propagation();
                    }
                }
            })
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                open(window, cx)
            });
    }
    let mut card = div()
        .id((ElementId::from("map"), SharedString::from(map.id.clone())))
        .role(Role::ListItem)
        .aria_label(map.name.clone())
        .min_w_0()
        .flex()
        .flex_col()
        .child(face);
    let mut footer = stack(colors)
        .gap(colors.space(1))
        .px(colors.space(2))
        .children(map.seed.clone().map(|seed| muted(seed, colors)))
        .children(
            map.size
                .as_ref()
                .filter(|_| details && !map.info.is_empty())
                .map(|size| muted(t_args("tournaments.maps.size", &[("size", size)]), colors)),
        );
    if details {
        footer = footer
            .children(
                map.status
                    .iter()
                    .map(|status| present::badge(status.clone(), colors.warn, colors)),
            )
            .children(map.secret.clone().map(|secret| {
                with_hint(
                    present::badge(secret, colors.warn, colors).id("tourney-map-secret"),
                    "tournaments.maps.secretHint",
                )
            }))
            .children(
                map.info
                    .iter()
                    .map(|(label, value)| muted(format!("{label} · {value}"), colors)),
            )
            .when(!map.used.is_empty(), |p| {
                p.child(muted(
                    t_args(
                        "tournaments.maps.playedIn",
                        &[("rounds", &map.used.join(", "))],
                    ),
                    colors,
                ))
            })
            .when(map.unused, |p| {
                p.child(muted(t("tournaments.maps.unused"), colors))
            })
            .when(!map.note.trim().is_empty(), |p| {
                p.child(rich_document("map-note", &map.note, &map.base))
            });
    }
    card = card.child(footer);
    card
}

/// The large preview of a map, as the map vault has it: wheel and buttons zoom,
/// dragging moves it.
struct LargeMap {
    name: String,
    picture: ImageSource,
    zoom: Entity<map_zoom::ZoomState>,
}

impl Render for LargeMap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let side = px(map_zoom::preview_side(window, false));
        let picture = crate::http::pictures::img(self.picture.clone())
            .size_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w(side)
            .max_w_full()
            .child(map_zoom::preview_header(self.name.clone(), None, None, cx))
            .child(map_zoom::zoomable(
                &self.zoom,
                picture,
                map_zoom::CopySource::Nothing,
                side,
                cx,
            ))
    }
}

fn preview(name: &str, picture: &ImageSource, window: &mut Window, cx: &mut App) {
    let zoom = cx.new(|cx| map_zoom::ZoomState::new(name.to_owned(), cx));
    let view = cx.new(|cx| {
        cx.observe(&zoom, |_, _, cx| cx.notify()).detach();
        LargeMap {
            name: name.to_owned(),
            picture: picture.clone(),
            zoom,
        }
    });
    window.open_dialog(cx, move |dialog, window, cx| {
        map_zoom::preview_frame(dialog, map_zoom::preview_side(window, false), cx)
            .child(view.clone())
    });
}

/// A hover note on a badge.
fn with_hint(badge: Stateful<Div>, key: &'static str) -> Stateful<Div> {
    badge.tooltip(move |window, cx| {
        gpui_kit::component::tooltip::Tooltip::new(t(key)).build(window, cx)
    })
}

fn round_key(key: &str) -> String {
    let Some((side, round)) = key.split_once(':') else {
        return key.to_owned();
    };
    if side == "match" {
        return t("tournaments.maps.oneMatch");
    }
    match BracketSide::from_wire(side) {
        BracketSide::GrandFinal => t("tournaments.bracket.grandFinal"),
        BracketSide::ThirdPlace => t("tournaments.bracket.thirdPlace"),
        BracketSide::Decider => t("tournaments.bracket.decider"),
        side @ (BracketSide::QualifierWinners | BracketSide::QualifierLosers) => {
            crate::views::tournaments::shared::qualifier_round(
                side,
                round.parse().unwrap_or_default(),
            )
        }
        _ => t_args("tournaments.bracket.round", &[("round", round)]),
    }
}

fn map_size(w: u32, h: u32) -> String {
    let km = |n| match n {
        256 => "5".to_owned(),
        512 => "10".to_owned(),
        1024 => "20".to_owned(),
        2048 => "40".to_owned(),
        4096 => "81".to_owned(),
        _ => crate::views::maps::kilometres(n as i32),
    };
    format!("{}x{}", km(w), km(h))
}
