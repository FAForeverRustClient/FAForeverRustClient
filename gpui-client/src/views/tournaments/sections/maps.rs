use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use faf_domain::protocol::{map_generator::is_generated_map, map_generator_name};
use faf_domain::state::tourney::{match_vault_map, BracketSide, PoolAction, TourneyMap};
use faf_domain::state::{AppState, MapGeneratorCommand, MapsCommand};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::WindowExt;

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
                        let look = if only_pool {
                            GridLook::Page
                        } else {
                            GridLook::Card
                        };
                        grid(kept, &key, maps, event, state, d, organiser, look)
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
            page_panel(colors)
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
                    let look = GridLook::Page;
                    grid(kept, "all", visible, event, state, d, organiser, look)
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

/// The picture of the map `id` of the event, for the caller to give a size: a
/// small square beside its name, or the face of a card. A map that is hidden,
/// or that has no picture, shows the map sign in its place.
pub(super) fn thumbnail(
    event: &Tourney,
    id: &str,
    state: &AppState,
    d: &DetailContext<'_>,
    cx: &App,
) -> Div {
    let colors = d.colors;
    let map = event.map_db.iter().find(|map| map.id == id);
    let masked = map.is_none_or(|map| is_masked(map, event, d));
    let generated = !masked && map.is_some_and(|map| is_generated_map(&map.name));
    let kept = &d.ui.read(cx).map_grids;
    let picture = map
        .filter(|_| !masked)
        .and_then(|map| map_art(kept, map, kept.record(map, state), state));
    let face = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(colors.radius("sm"))
        .bg(colors.color("picture-backdrop"))
        .text_color(colors.muted);
    if let Some(picture) = picture {
        face.child(
            crate::http::pictures::img(picture)
                .size_full()
                .object_fit(ObjectFit::Cover),
        )
    } else if generated {
        face.child(
            img(ImageSource::from(
                crate::map_placeholder::generated_placeholder(),
            ))
            .size_full()
            .object_fit(ObjectFit::Cover),
        )
    } else {
        face.child(crate::theme::icon("maps").size(px(16.)))
    }
}

/// Whether the map stays hidden from the reader. View as player can hide a
/// secret map even when the organiser's payload has its real name.
fn is_masked(map: &TourneyMap, event: &Tourney, d: &DetailContext<'_>) -> bool {
    map.masked || (d.display.player_view && event.viewer.organiser && map.secret)
}

/// The map's picture: the event's own or the vault's, else the preview of a
/// generated map.
fn map_art(
    kept: &Kept,
    map: &TourneyMap,
    vault: Option<&faf_domain::state::VaultMap>,
    state: &AppState,
) -> Option<ImageSource> {
    shared::map_picture(map, vault, &state.tourney.asset_base, &state.maps)
        .map(|url| ImageSource::from(SharedString::from(url)))
        .or_else(|| {
            if !is_generated_map(&map.name) {
                return None;
            }
            let data = state.map_generator.previews.get(&map.name)?;
            kept.art(&map.name, data).map(ImageSource::from)
        })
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

/// Where a map's files are to be had.
#[derive(Clone)]
struct MapSource {
    folder: String,
    download: Option<MapsCommand>,
    generated: bool,
}

#[derive(Clone)]
struct Tile {
    id: String,
    name: String,
    seed: Option<String>,
    size: Option<String>,
    picture: Option<ImageSource>,
    generated: bool,
    /// What the map is called on disk, and where the vault has it. `None` for a
    /// map that is hidden or that nobody can look up.
    source: Option<MapSource>,
    masked: bool,
    status: Vec<String>,
    /// "Secret · Hidden Map 2", for the organiser.
    secret: Option<String>,
    /// In no pool and no round yet, for the organiser.
    unused: bool,
    used: Vec<String>,
    info: Vec<(String, String)>,
    note: String,
    core: Entity<Core>,
}

/// What the cards of a grid show beside the map itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GridLook {
    /// Everything known about the map.
    Page,
    /// Its picture, name and size.
    Card,
    /// Its picture and name alone, in this many columns as wide as there is room.
    Large(usize),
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
    look: GridLook,
) -> AnyElement {
    let tiles = maps
        .into_iter()
        .map(|map| {
            let masked = is_masked(map, event, d);
            let generated = !masked && is_generated_map(&map.name);
            let decoded = generated
                .then(|| map_generator_name::decode(&map.name))
                .flatten();
            let vault = (!masked).then(|| kept.record(map, state)).flatten();
            let picture = (!masked)
                .then(|| map_art(kept, map, vault, state))
                .flatten();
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
                source: vault
                    .map(|found| MapSource {
                        folder: found.folder_name.clone(),
                        download: (!found.download_url.is_empty()).then(|| {
                            MapsCommand::InstallMap {
                                folder_name: found.folder_name.clone(),
                                download_url: found.download_url.clone(),
                            }
                        }),
                        generated: false,
                    })
                    .or_else(|| {
                        generated.then(|| MapSource {
                            folder: map.name.clone(),
                            download: None,
                            generated: true,
                        })
                    }),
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
                core: d.core.clone(),
            }
        })
        .collect::<Vec<_>>();
    let columns = match look {
        GridLook::Large(columns) => columns,
        _ if d.narrow => 3,
        _ => 5,
    };
    if tiles.len() <= 40 {
        return tile_grid(&tiles, columns, d.colors, look).into_any_element();
    }
    let len = tiles.len().div_ceil(columns);
    let palette = d.colors.clone();
    list_element(kept.list(key, len), tiles, columns, palette, look, len)
}

fn list_element(
    list_state: ListState,
    tiles: Vec<Tile>,
    columns: usize,
    colors: Tokens,
    look: GridLook,
    len: usize,
) -> AnyElement {
    crate::scrollbars::variable(
        list_state.clone(),
        list(list_state, move |i, _, _| {
            tile_grid(
                &tiles[i * columns..(i * columns + columns).min(tiles.len())],
                columns,
                &colors,
                look,
            )
            .py(colors.space(1))
            .into_any_element()
        })
        .w_full()
        .h(px((len as f32
            * if look == GridLook::Page { 316. } else { 282. })
        .clamp(180., 540.))),
    )
    .with_gutter()
    .into_any_element()
}

/// The side of a map's picture, about that of a card in the map vault.
const TILE: f32 = 224.;

fn tile_grid(tiles: &[Tile], columns: usize, colors: &Tokens, look: GridLook) -> Div {
    // A map is as large with one in the pool as with twenty.
    let gaps = 14. * (columns - 1) as f32;
    div()
        .w_full()
        .when(!matches!(look, GridLook::Large(_)), |grid| {
            grid.max_w(px(TILE * columns as f32 + gaps))
        })
        .grid()
        .grid_cols(columns as u16)
        .gap(px(14.))
        .children(tiles.iter().map(|map| tile(map, colors, look)))
}

fn tile(map: &Tile, colors: &Tokens, look: GridLook) -> Stateful<Div> {
    let details = look == GridLook::Page;
    let size = (map.size.as_ref()).filter(|_| !matches!(look, GridLook::Large(_)));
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
        .flex_none()
        .overflow_hidden()
        .flex()
        .justify_center()
        .items_center()
        .rounded(colors.radius("lg") - px(1.))
        .border_1()
        .border_color(colors.border.opacity(0.))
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
                .pt(px(64.))
                .pb(px(10.))
                .px(px(10.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(picture_bg.opacity(0.), 0.),
                    // Solid well before the name: a light map must not show
                    // through the letters.
                    linear_color_stop(picture_bg.opacity(0.94), 0.62),
                ))
                .text_color(colors.color("on-picture"))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .child(label),
                )
                .children(size.map(|size| {
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .opacity(0.8)
                        .child(t_args("tournaments.maps.sizeShort", &[("size", size)]))
                })),
        );
    let mut face = face.id("picture");
    if let Some(picture) = &map.picture {
        let group = SharedString::from(format!("tourney-map-{}", map.id));
        let label = t_args("maps.preview.enlarge", &[("name", &map.name)]);
        let open = {
            let map = map.clone();
            let picture = picture.clone();
            move |window: &mut Window, cx: &mut App| preview(&map, &picture, window, cx)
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
        .rounded(colors.radius("lg"))
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface_raised)
        .child(face);
    let badges = details && (!map.status.is_empty() || map.secret.is_some() || map.unused);
    let mut rows = if details {
        note_rows(&map.note)
    } else {
        Vec::new()
    };
    if details {
        // What the organiser entered as facts leads; a note often repeats it.
        rows.retain(|(name, _)| !map.info.iter().any(|(held, _)| same_fact(held, name)));
        rows.splice(0..0, map.info.iter().cloned());
        if !map.used.is_empty() {
            let used = t_args(
                "tournaments.maps.playedIn",
                &[("rounds", &map.used.join(", "))],
            );
            match used.split_once(": ") {
                Some((name, rounds)) => rows.push((name.to_owned(), rounds.to_owned())),
                None => rows.push((used, String::new())),
            }
        }
    }
    if !badges && rows.is_empty() && map.seed.is_none() {
        return card;
    }
    card =
        card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .text_size(px(12.))
                .line_height(px(17.))
                .when(badges, |footer| {
                    footer.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .children(
                                map.status.iter().map(|status| {
                                    present::badge(status.clone(), colors.warn, colors)
                                }),
                            )
                            .children(map.secret.clone().map(|secret| {
                                with_hint(
                                    present::badge(secret, colors.warn, colors)
                                        .id("tourney-map-secret"),
                                    "tournaments.maps.secretHint",
                                )
                            }))
                            .when(map.unused, |line| {
                                line.child(present::badge(
                                    t("tournaments.maps.unused"),
                                    colors.muted,
                                    colors,
                                ))
                            }),
                    )
                })
                .when(!rows.is_empty(), |footer| {
                    footer.child(div().flex().flex_col().children(
                        rows.into_iter().enumerate().map(|(index, (name, value))| {
                            // A generator's code is longer than the card is
                            // wide: it goes under its name.
                            let long = value.chars().count() > 22;
                            div()
                                .flex()
                                .gap_x(px(10.))
                                .py(px(4.))
                                .when(long, |row| row.flex_col())
                                .when(index > 0, |row| {
                                    row.border_t_1().border_color(colors.border)
                                })
                                .child(
                                    div()
                                        .min_w_0()
                                        .when(!long, |name| name.flex_1())
                                        .text_color(colors.muted)
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .when(!long, |value| {
                                            value.max_w(relative(0.6)).text_right()
                                        })
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.text)
                                        .child(value),
                                )
                        }),
                    ))
                })
                .children(
                    map.seed
                        .clone()
                        .map(|seed| muted(seed, colors).text_size(px(11.))),
                ),
        );
    card
}

/// Whether two names stand for the same fact, whatever their spelling: a note
/// says "Spawns Team 1" where the field is called "Spawns team 1".
fn same_fact(a: &str, b: &str) -> bool {
    let plain = |text: &str| {
        text.chars()
            .filter(|letter| letter.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    plain(a) == plain(b)
}

/// The facts an organiser typed into a map's note as "Name: value" lines. A name
/// alone on its line takes the next line as its value. What a note says beyond
/// that describes the map, which its picture and the map vault do better.
fn note_rows(note: &str) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut lines = note
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .peekable();
    while let Some(line) = lines.next() {
        let fact = line.split_once(':').filter(|(name, value)| {
            !name.trim().is_empty()
                && name.chars().count() <= 24
                && !value.starts_with("//")
                && !name.contains(['[', '!', '*', '#'])
        });
        match fact {
            Some((name, value)) if !value.trim().is_empty() => {
                rows.push((name.trim().to_owned(), value.trim().to_owned()));
            }
            Some((name, _)) if lines.peek().is_some_and(|next| !next.contains(':')) => {
                let value = lines.next().unwrap_or_default();
                rows.push((name.trim().to_owned(), value.to_owned()));
            }
            _ => {}
        }
    }
    rows
}

/// The large preview of a map with what the map vault offers there: wheel and
/// buttons zoom, dragging moves it, and a map that is on this computer opens in
/// 3D and in the pathing and reclaim view. One that is not can be fetched here.
struct LargeMap {
    core: Entity<Core>,
    name: String,
    size: Option<String>,
    source: Option<MapSource>,
    picture: ImageSource,
    copied: bool,
    zoom: Entity<map_zoom::ZoomState>,
    _maps: Subscription,
}

impl LargeMap {
    fn tools(&self, cx: &mut Context<Self>) -> Option<Div> {
        use crate::views::map_3d;
        use faf_domain::state::maps::MapInstallStatus;
        let source = self.source.as_ref()?;
        let colors = crate::theme::tokens(cx);
        let row = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap(colors.space(2))
            .pt(colors.space(2));
        let Some(folder) = map_3d::local_folder(&self.core, &source.folder, cx) else {
            let (busy, generating) = self.core.read(cx).read(|state| {
                (
                    matches!(
                        state.maps.install_status,
                        MapInstallStatus::Installing { .. }
                    ),
                    state.map_generator.status.is_busy(),
                )
            });
            let (label, icon, busy, command) = if source.generated {
                (
                    "lobby.details.generateMap",
                    "refresh",
                    generating,
                    faf_domain::AppCommand::from(MapGeneratorCommand::GenerateNamed {
                        map_name: source.folder.clone(),
                    }),
                )
            } else {
                (
                    if busy {
                        "maps.vault.installing"
                    } else {
                        "maps.vault.installMap"
                    },
                    "download",
                    busy,
                    faf_domain::AppCommand::from(source.download.clone()?),
                )
            };
            let core = self.core.clone();
            return Some(
                row.child(
                    crate::controls::button("tourney-map-fetch")
                        .icon(crate::theme::icon(icon).size(px(15.)))
                        .label(t(label))
                        .disabled(busy)
                        .on_click(move |_, _, cx| core.read(cx).dispatch(command.clone())),
                ),
            );
        };
        let core = self.core.clone();
        let name = self.name.clone();
        Some(
            row.children(map_3d::view_button(
                "tourney-map-view3d",
                &self.core,
                &folder,
                &self.name,
                cx,
            ))
            .child(
                crate::controls::button("tourney-map-analyse")
                    .ghost()
                    .icon(crate::theme::icon("grid").size(px(15.)))
                    .label(t("maps.analysis.open"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        crate::views::maps::MapsView::open_analysis(
                            &core,
                            folder.clone(),
                            name.clone(),
                            window,
                            cx,
                        );
                    }),
            ),
        )
    }
}

impl Render for LargeMap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let side = px(map_zoom::preview_side(window, self.source.is_some()));
        let picture = crate::http::pictures::img(self.picture.clone())
            .size_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element();
        let copy = self
            .source
            .as_ref()
            .map_or(map_zoom::CopySource::Nothing, |source| {
                crate::views::play::maps::large_preview_copy(&self.core, &source.folder, None, cx)
            });
        let generated = self.source.as_ref().is_some_and(|source| source.generated);
        let text = self.name.clone();
        let copy_name =
            map_zoom::copy_name_button("tourney-map-copy-name", self.copied, generated, cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    this.copied = true;
                    cx.notify();
                }));
        let size = self.size.as_ref().map(|size| {
            div()
                .child(t_args("tournaments.maps.sizeShort", &[("size", size)]))
                .into_any_element()
        });
        let tools = self.tools(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .w(side)
            .max_w_full()
            .child(map_zoom::preview_header(
                self.name.clone(),
                Some(copy_name),
                size,
                cx,
            ))
            .child(map_zoom::zoomable(&self.zoom, picture, copy, side, cx))
            .children(tools)
    }
}

fn preview(map: &Tile, picture: &ImageSource, window: &mut Window, cx: &mut App) {
    let zoom = cx.new(|cx| map_zoom::ZoomState::new(map.name.clone(), cx));
    let footer = map.source.is_some();
    let view = cx.new(|cx| {
        cx.observe(&zoom, |_, _, cx| cx.notify()).detach();
        LargeMap {
            core: map.core.clone(),
            name: map.name.clone(),
            size: map.size.clone(),
            source: map.source.clone(),
            picture: picture.clone(),
            copied: false,
            zoom,
            // A map that arrives while this is open gets its buttons.
            _maps: cx.subscribe(&map.core, |_, _, event: &crate::core::StateChanged, cx| {
                if event.touches(crate::core::Slice::Maps)
                    || event.touches(crate::core::Slice::MapGenerator)
                {
                    cx.notify();
                }
            }),
        }
    });
    window.open_dialog(cx, move |dialog, window, cx| {
        map_zoom::preview_frame(dialog, map_zoom::preview_side(window, footer), cx)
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

#[cfg(test)]
mod tests {
    use super::{note_rows, same_fact};

    #[test]
    fn facts_typed_into_a_note_become_rows() {
        let rows =
            note_rows("Mapcode: \nneroxis_1\nSpawns Team 1: 1, 3\nhttps://example.com\nHave fun");
        assert_eq!(
            rows,
            [
                ("Mapcode".to_owned(), "neroxis_1".to_owned()),
                ("Spawns Team 1".to_owned(), "1, 3".to_owned()),
            ]
        );
        assert!(same_fact("Spawns Team 1", "Spawns team 1"));
        assert!(!same_fact("Spawns Team 1", "Spawns team 2"));
    }
}
