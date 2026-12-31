//! The lobby map preview shared by Play and game notifications.

use gpui_kit::component::scroll::ScrollableElement;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use faf_domain::protocol::map_generator::is_generated_map;
use faf_domain::state::lobby::rating_gate_blocks;
use faf_domain::state::map_generator::is_valid_preset_name;
use faf_domain::state::maps::{MapInstallStatus, MapListStatus};
use faf_domain::state::settings::PreferenceList;
use gpui_kit::component::WindowExt;

use crate::views::map_zoom::{zoomable, ZoomState};

use super::*;

type JoinAction = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) fn open(
    core: Entity<Core>,
    id: i32,
    window: &mut Window,
    cx: &mut App,
    on_join: impl Fn(&mut Window, &mut App) + 'static,
) -> bool {
    let game = core
        .read(cx)
        .read(|state| state.lobby.games.iter().find(|game| game.id == id).cloned());
    let Some(game) = game else {
        return false;
    };
    if window.has_active_dialog(cx) {
        return true;
    }
    if core
        .read(cx)
        .read(|state| state.maps.vault_status == MapListStatus::Idle)
    {
        core.read(cx).dispatch(MapsCommand::LoadVault);
    }
    if core
        .read(cx)
        .read(|state| state.maps.installed_status == MapListStatus::Idle)
    {
        core.read(cx).dispatch(MapsCommand::LoadInstalled);
    }
    let preview = cx.new(|cx| Preview::new(core, game, Rc::new(on_join), window, cx));
    window.open_dialog(cx, move |dialog, window, cx| {
        let map = &preview.read(cx).game.map;
        let size = preview_size(window, is_generated_map(map));
        dialog::surface(dialog, size + 50., 24., cx)
            .py(px(20.))
            .child(preview.clone())
    });
    true
}

pub(super) fn preview_size(window: &Window, generated: bool) -> f32 {
    let size = window.viewport_size();
    let allowance = if generated { 370. } else { 290. };
    let width = f32::from(size.width);
    (f32::from(size.height) * 0.88 - allowance)
        .clamp(280., 1040.)
        .min(width * 0.84)
        .min((width - 100.).max(140.))
}

pub(super) fn join_block(
    game: &Game,
    join: &JoinState,
    own_name: &str,
    own_profile: Option<&PlayerProfile>,
) -> Option<&'static str> {
    if !own_name.is_empty() && game.host.eq_ignore_ascii_case(own_name) {
        return Some("lobby.details.hostedByYou");
    }
    if !own_name.is_empty()
        && game
            .teams
            .values()
            .flatten()
            .any(|name| name.eq_ignore_ascii_case(own_name))
    {
        return Some("lobby.details.inGame");
    }
    match join {
        JoinState::Preparing { .. } => Some("lobby.details.preparing"),
        JoinState::Joining { id, .. } | JoinState::NeedsModReplacement { id, .. }
            if *id == game.id =>
        {
            Some("lobby.details.joining")
        }
        JoinState::Launched { launch } if launch.uid == game.id => Some("lobby.details.inGame"),
        JoinState::Joining { .. }
        | JoinState::NeedsModReplacement { .. }
        | JoinState::Launched { .. }
        | JoinState::InGame => Some("lobby.details.alreadyInGame"),
        _ if rating_gate_blocks(
            game,
            own_profile.and_then(|player| rating_for_game(player, game)),
        ) =>
        {
            Some("lobby.details.ratingLocked")
        }
        _ => None,
    }
}

struct Preview {
    core: Entity<Core>,
    game: Game,
    on_join: JoinAction,
    index: MapIndex,
    art: PreviewCache,
    zoom: Entity<ZoomState>,
    preset_name: Entity<InputState>,
    naming: bool,
    preset_request: Option<u32>,
    preset_failed: bool,
    copied: bool,
    generating: bool,
    _subscriptions: [Subscription; 2],
}

impl Preview {
    fn new(
        core: Entity<Core>,
        game: Game,
        on_join: JoinAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let zoom = cx.new(|cx| ZoomState::new(game.map.clone(), cx));
        let preset_name = new_input(
            window,
            cx,
            "maps.generate.presetNamePlaceholder",
            String::new(),
        );
        let input = cx.subscribe(&preset_name, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let state = cx.subscribe(&core, |this, _, event: &StateChanged, cx| {
            if event.touches(Slice::MapGenerator) {
                if let Some(outcome) = this
                    .core
                    .read(cx)
                    .read(|state| state.map_generator.preset_save)
                    .filter(|outcome| Some(outcome.request_id) == this.preset_request)
                {
                    this.preset_request = None;
                    this.preset_failed = !outcome.saved;
                    this.naming = !outcome.saved;
                }
            }
            if [
                Slice::Lobby,
                Slice::Auth,
                Slice::Social,
                Slice::Settings,
                Slice::Maps,
                Slice::Install,
                Slice::MapGenerator,
            ]
            .into_iter()
            .any(|slice| event.touches(slice))
            {
                cx.notify();
            }
        });
        cx.on_release(|this: &mut Self, cx| this.art.clear(cx))
            .detach();
        let this = Self {
            core,
            game,
            on_join,
            index: MapIndex::default(),
            art: PreviewCache::default(),
            zoom,
            preset_name,
            naming: false,
            preset_request: None,
            preset_failed: false,
            copied: false,
            generating: false,
            _subscriptions: [input, state],
        };
        this.decode(cx);
        this
    }

    fn decode(&self, cx: &App) {
        if is_generated_map(&self.game.map)
            && !self
                .core
                .read(cx)
                .read(|state| state.map_generator.decoded.contains_key(&self.game.map))
        {
            self.core
                .read(cx)
                .dispatch(MapGeneratorCommand::DecodeNames {
                    map_names: vec![self.game.map.clone()],
                });
        }
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let core = self.core.clone();
        let snapshot = core.read(cx).read(|state| {
            self.index.refresh(&state.maps.vault);
            let live = state
                .lobby
                .games
                .iter()
                .find(|game| game.id == self.game.id);
            let name = state
                .auth
                .player
                .as_ref()
                .map_or("", |player| player.name.as_str());
            let profile = state.social.player(name);
            (
                live.cloned(),
                live.and_then(|game| join_block(game, &state.lobby.join, name, profile)),
                matches!(state.lobby.join, JoinState::Failed { id, .. } if id == self.game.id),
                state.lobby.status == LobbyStatus::Connected,
            )
        });
        let (live, blocked, retry, connected) = snapshot;
        let available = live.is_some() && connected;
        if let Some(live) = live {
            if self.game.map != live.map {
                self.zoom = cx.new(|cx| ZoomState::new(live.map.clone(), cx));
                self.copied = false;
                self.naming = false;
                self.generating = false;
                self.game = live;
                self.decode(cx);
            } else {
                self.game = live;
            }
        }
        let folder = self.game.map.clone();
        let generated = is_generated_map(&folder);
        let (size, installed, favorite, installing, decoded, generator_status) =
            core.read(cx).read(|state| {
                (
                    maps::map_size(&self.index, &folder, state),
                    maps::official_map(&folder).is_some()
                        || maps::installed_map(&state.maps, &folder).is_some(),
                    state
                        .settings
                        .browsing
                        .favorite_maps
                        .iter()
                        .any(|map| map.eq_ignore_ascii_case(&folder)),
                    matches!(
                        state.maps.install_status,
                        MapInstallStatus::Installing { .. }
                    ),
                    state.map_generator.decoded.get(&folder).cloned(),
                    state.map_generator.status.clone(),
                )
            });
        let title = self.index.display_name(&folder).to_owned();
        let vault_title = title.clone();
        let copy_text = if generated {
            folder.clone()
        } else {
            title.clone()
        };
        let art = self.art.image(&core, &self.index, &folder, true, cx);
        let copy = maps::large_preview_copy(&core, &folder, self.index.find(&folder), cx);
        let height = preview_size(window, generated);
        let download = (!installed)
            .then(|| maps::download_command(&self.index, &folder))
            .flatten();
        let preset_options = decoded.as_ref().and_then(|decoded| decoded.options.clone());
        let busy = generator_status.is_busy();
        let generated_here = matches!(&generator_status, GeneratorStatus::Generated { maps }
            if maps.iter().any(|map| map.eq_ignore_ascii_case(&folder)));
        let show_generate = generated && !installed && !generated_here;
        let generator_error = match &generator_status {
            GeneratorStatus::Failed { reason } if self.generating => Some(reason.clone()),
            _ => None,
        };
        let favorite_key = if favorite {
            "lobby.browser.removeFavoriteMap"
        } else {
            "lobby.browser.addFavoriteMap"
        };
        let favorite_download = download.clone();
        let favorite_folder = folder.clone();
        let join_key = blocked.unwrap_or(if retry {
            "lobby.details.joinAgain"
        } else {
            "lobby.details.joinGame"
        });
        let over_picture = height >= 520.;
        let seat = |action: AnyElement| {
            if over_picture {
                on_picture(action, &colors)
            } else {
                div().child(action)
            }
        };
        let map_actions = div()
            .flex()
            .flex_wrap()
            .gap(colors.space(2))
            .justify_end()
            .children(
                crate::views::map_3d::view_button(
                    "preview-view-3d",
                    &self.core,
                    &folder,
                    &vault_title,
                    cx,
                )
                .map(|action| seat(action.into_any_element())),
            )
            .when(!generated, |row| {
                let vault_name = vault_title.clone();
                row.child(seat(
                    button("preview-open-in-vault", "maps.preview.openInVault")
                        .icon(crate::theme::icon("maps").size(px(14.)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if window.has_active_dialog(cx) {
                                window.close_dialog(cx);
                            }
                            crate::views::maps::show_in_vault(&this.core, vault_name.clone(), cx);
                        }))
                        .into_any_element(),
                ))
            })
            .when(generated, |row| {
                row.child(seat(
                    button("preview-preset", "maps.generate.presetFromMap")
                        .ghost()
                        .icon(crate::theme::icon("settings").size(px(14.)))
                        .disabled(preset_options.is_none())
                        .tooltip(t(if preset_options.is_some() {
                            "maps.generate.presetFromMapHint"
                        } else {
                            "maps.generate.presetFromMapUnavailable"
                        }))
                        .aria_expanded(self.naming)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.naming = !this.naming;
                            if this.naming {
                                this.preset_name.focus_handle(cx).focus(window, cx);
                            }
                            cx.notify();
                        }))
                        .into_any_element(),
                ))
            })
            .child(seat(
                crate::controls::button("preview-favorite")
                    .h(px(32.))
                    .w(px(32.))
                    .icon(
                        crate::theme::icon("star")
                            .size(px(15.))
                            .text_color(if favorite {
                                colors.color("rating")
                            } else {
                                colors.muted
                            }),
                    )
                    .accessibility_label(t(favorite_key))
                    .tooltip(t(favorite_key))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.core.read(cx).dispatch(SettingsCommand::SetListMember {
                            list: PreferenceList::FavoriteMaps,
                            value: favorite_folder.clone(),
                            member: !favorite,
                        });
                        if !favorite && !installing {
                            if let Some(command) = favorite_download.clone() {
                                this.core.read(cx).dispatch(command);
                            }
                        }
                    }))
                    .into_any_element(),
            ));
        let picture = div()
            .relative()
            .child(zoomable(&self.zoom, art, copy, px(height), cx))
            .when(self.game.password_protected, |map| {
                map.child(
                    div()
                        .id("preview-private-game")
                        .role(Role::Image)
                        .aria_label(t("lobby.browser.privateGame"))
                        .absolute()
                        .top(colors.space(3))
                        .left(colors.space(3))
                        .flex()
                        .items_center()
                        .gap(colors.space(1))
                        .px(colors.space(2))
                        .py(colors.space(1))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(colors.bg.opacity(0.82))
                        .border_1()
                        .border_color(colors.border)
                        .rounded(colors.radius("sm"))
                        .child(crate::theme::icon("lock").size(px(14.)))
                        .child(t("lobby.browser.private")),
                )
            })
            .when(show_generate, |map| {
                map.child(
                    div()
                        .absolute()
                        .right(colors.space(3))
                        .bottom(px(54.))
                        .child(on_picture(
                            button(
                                "preview-generate-map",
                                if busy {
                                    "lobby.browser.generatingMap"
                                } else {
                                    "lobby.browser.generateMap"
                                },
                            )
                            .icon(crate::theme::icon("plus").size(px(14.)))
                            .disabled(busy)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.generating = true;
                                    crate::views::maps::generator::start_run(
                                        &this.core,
                                        MapGeneratorCommand::GenerateNamed {
                                            map_name: folder.clone(),
                                        },
                                        cx,
                                    );
                                },
                            )),
                            &colors,
                        )),
                )
            });
        let artwork = if over_picture {
            picture.child(map_actions.absolute().bottom(px(2.)).right(px(0.)))
        } else {
            div()
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .child(picture)
                .child(map_actions)
        };
        let mut body = div()
            .id("full-game-preview")
            .role(Role::Group)
            .aria_label(t("lobby.browser.mapPreview"))
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .max_h(px(
                (f32::from(window.viewport_size().height) - 130.).max(150.)
            ))
            .overflow_y_scrollbar()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(colors.space(2))
                    .pr(colors.space(4))
                    .child(dialog::title(title, 20.).pr_0())
                    .child(
                        crate::controls::button("copy-preview-map-name")
                            .ghost()
                            .h(px(30.))
                            .icon(
                                crate::theme::icon(if self.copied { "check" } else { "copy" })
                                    .size(px(14.)),
                            )
                            .tooltip(t(if self.copied {
                                "lobby.browser.mapNameCopied"
                            } else if generated {
                                "lobby.browser.copyMapNameGenerated"
                            } else {
                                "lobby.browser.copyMapName"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                                this.copied = true;
                                cx.notify();
                            })),
                    )
                    .children(size.map(|size| {
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(format!("({size})"))
                    })),
            )
            .child(artwork)
            .children(generator_error.map(|reason| div().text_color(colors.error).child(reason)))
            .children(decoded.map(|map| {
                let facts = crate::views::maps::generator::generator_parameters(&map);
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(3))
                    .children(facts.into_iter().map(|(label, value)| {
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(colors.muted)
                                    .child(label),
                            )
                            .child(value)
                    }))
            }));
        if let Some(options) = preset_options.filter(|_| self.naming) {
            let name = self.preset_name.read(cx).value().trim().to_owned();
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(2))
                    .child(
                        input(&self.preset_name, "maps.generate.presetNamePlaceholder")
                            .bg(colors.bg),
                    )
                    .when(self.preset_failed, |section| {
                        section.child(
                            div()
                                .text_color(colors.error)
                                .child(t("maps.generate.presetFromMapFailed")),
                        )
                    })
                    .child(actions(
                        colors.space(2),
                        button("cancel-map-preset", "maps.generate.presetFromMapCancel").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.naming = false;
                                cx.notify();
                            }),
                        ),
                        button("save-map-preset", "maps.generate.presetSave")
                            .disabled(self.preset_request.is_some() || !is_valid_preset_name(&name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                static NEXT: AtomicU32 = AtomicU32::new(1 << 31);
                                let request_id = NEXT.fetch_add(1, Ordering::Relaxed);
                                this.preset_request = Some(request_id);
                                this.preset_failed = false;
                                this.core
                                    .read(cx)
                                    .dispatch(MapGeneratorCommand::SavePreset {
                                        name: name.clone(),
                                        options: options.clone(),
                                        request_id,
                                    });
                                cx.notify();
                            })),
                    )),
            );
        }
        body.child(
            dialog::footer(&colors)
                .children(download.map(|command| {
                    button(
                        "preview-download-map",
                        if installing {
                            "maps.vault.installing"
                        } else {
                            "lobby.browser.downloadMap"
                        },
                    )
                    .disabled(installing)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.core.read(cx).dispatch(command.clone())
                    }))
                }))
                .child(
                    button("close-game-preview", "lobby.browser.close")
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(
                    button("join-preview-game", join_key)
                        .primary()
                        .disabled(!available || blocked.is_some())
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.close_dialog(cx);
                            (this.on_join)(window, cx);
                        })),
                ),
        )
    }
}
