use std::time::Duration;

use crate::controls::PrimaryDisabled;
use crate::views::map_zoom::{self, ZoomState};
use crate::views::play::maps::large_preview_copy;

use faf_domain::state::replays::{OnlineLookup, ReplayDownloadStatus};
use faf_domain::state::settings::{REPLAY_TAGS_PER_REPLAY, REPLAY_TAG_CHARACTER_LIMIT};

use super::{
    analysis,
    rows::{live_target, ReplayItem},
    *,
};

pub(super) fn open(
    core: Entity<Core>,
    watched: Entity<watched::Watched>,
    item: ReplayItem,
    window: &mut Window,
    cx: &mut App,
) {
    open_dialog(core, watched, item, false, window, cx);
}

pub(super) fn open_for_delete(
    core: Entity<Core>,
    watched: Entity<watched::Watched>,
    item: ReplayItem,
    window: &mut Window,
    cx: &mut App,
) {
    open_dialog(core, watched, item, true, window, cx);
}

fn open_dialog(
    core: Entity<Core>,
    watched: Entity<watched::Watched>,
    item: ReplayItem,
    confirming_delete: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| {
        let mut detail = ReplayDetail::new(core, watched, item, window, cx);
        detail.confirming_delete = confirming_delete;
        detail
    });
    // `.replay-detail-modal-wide`: min(1040px, 96vw), the hero and the toolbar
    // running to its edges, so the window keeps no padding of its own.
    window.open_dialog(cx, move |dialog, window, cx| {
        let colors = tokens(cx);
        let width = (f32::from(window.viewport_size().width) * 0.96).min(1040.);
        dialog
            .centered()
            .width(px(width))
            .p(px(0.))
            .bg(colors.surface)
            .border_color(colors.border)
            .rounded(colors.radius("xl"))
            .child(view.clone())
    });
}

struct ReplayDetail {
    core: Entity<Core>,
    item: ReplayItem,
    watched: Entity<watched::Watched>,
    art: PreviewCache,
    maps: MapIndex,
    show_result: bool,
    show_notes: bool,
    confirming_delete: bool,
    copied: [Option<Task<()>>; 3],
    /// Live community rating from `state.reviews` once opened/updated on this game.
    live_rating: Option<(Option<f32>, Option<i32>)>,
    comment: Entity<InputState>,
    tags: Entity<InputState>,
    _subscriptions: [Subscription; 3],
    _delay: Option<Task<()>>,
}

impl ReplayDetail {
    fn new(
        core: Entity<Core>,
        watched: Entity<watched::Watched>,
        item: ReplayItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut maps = MapIndex::default();
        let note = core.read(cx).read(|state| {
            maps.refresh(&state.maps.vault);
            state
                .settings
                .social
                .replay_note_for(item.uid().unwrap_or_default(), item.path())
                .cloned()
        });
        let (resolving, resolve_sim_mods) = core.read(cx).read(|state| {
            let resolving = item.preview_data(state, &maps).resolving;
            let resolve_sim_mods = match &item {
                ReplayItem::Online(replay) if replay.replay_available && replay.uid > 0 => {
                    let key = replay_read_key(replay.uid, None);
                    let has_details = state
                        .replays
                        .replay_details
                        .get(&key)
                        .is_some_and(|d| !d.sim_mods.is_empty());
                    let has_local = state
                        .replays
                        .local
                        .iter()
                        .any(|file| file.uid == Some(replay.uid));
                    let has_resolved = state.replays.resolved_sim_mods.contains_key(&replay.uid);
                    (!has_details && !has_local && !has_resolved).then_some(replay.uid)
                }
                _ => None,
            };
            (resolving, resolve_sim_mods)
        });
        if resolving {
            if let Some(uid) = item.uid() {
                core.read(cx)
                    .dispatch(ReplayCommand::ResolveMaps { uids: vec![uid] });
            }
        }
        if let Some(uid) = resolve_sim_mods {
            core.read(cx)
                .dispatch(ReplayCommand::ResolveSimMods { uid });
        }
        let comment = vault::input(
            window,
            cx,
            "replays.notes.commentPlaceholder",
            note.as_ref()
                .map(|note| note.comment.as_str())
                .unwrap_or_default()
                .to_owned(),
        );
        let tags = vault::input(
            window,
            cx,
            "replays.notes.tagsPlaceholder",
            note.map(|note| note.tags.join(", ")).unwrap_or_default(),
        );
        let _state = cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| {
                if event.touches(Slice::Maps) {
                    this.core
                        .read(cx)
                        .read(|state| this.maps.refresh(&state.maps.vault));
                }
                if event.touches(Slice::Lobby) {
                    if let ReplayItem::Live(game) = &mut this.item {
                        let updated = this.core.read(cx).read(|state| {
                            state
                                .lobby
                                .live_games
                                .iter()
                                .find(|item| item.id == game.id)
                                .cloned()
                        });
                        if let Some(updated) = updated {
                            *game = updated;
                        } else {
                            cx.defer_in(window, |_, window, cx| window.close_dialog(cx));
                            return;
                        }
                    }
                }
                if event.touches(Slice::Replays) {
                    if let ReplayItem::Local(replay) = &mut this.item {
                        if let Some(updated) = this.core.read(cx).read(|state| {
                            state
                                .replays
                                .local
                                .iter()
                                .find(|item| item.path == replay.path)
                                .cloned()
                        }) {
                            *replay = updated;
                        }
                    }
                }
                if event.touches(Slice::Reviews) {
                    if let Some(uid) = this.item.uid().filter(|uid| *uid > 0) {
                        let fresh = this.core.read(cx).read(|state| {
                            let target = state.reviews.target.as_ref()?;
                            if target.kind == ReviewKind::Game
                                && target.id == uid
                                && state.reviews.status == ReviewsStatus::Ready
                            {
                                let total = state.reviews.summary.total;
                                let avg = (total > 0)
                                    .then(|| state.reviews.summary.average_tenths as f32 / 10.);
                                Some((avg, Some(total)))
                            } else {
                                None
                            }
                        });
                        if let Some(rating) = fresh {
                            this.live_rating = Some(rating);
                        }
                    }
                }
                if [
                    Slice::Maps,
                    Slice::Replays,
                    Slice::Reviews,
                    Slice::Settings,
                    Slice::Social,
                    Slice::Lobby,
                    Slice::MapGenerator,
                    Slice::Install,
                    Slice::Coop,
                ]
                .into_iter()
                .any(|slice| event.touches(slice))
                {
                    cx.notify();
                }
            },
        );
        let watched_subscription = cx.observe(&watched, |_, _, cx| cx.notify());
        // The tag limit line follows what is typed.
        let tags_subscription = cx.subscribe(&tags, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let _delay = matches!(item, ReplayItem::Live(_)).then(|| {
            cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            })
        });
        cx.on_release(|this: &mut Self, cx| this.art.clear(cx))
            .detach();
        Self {
            core,
            item,
            art: PreviewCache::default(),
            maps,
            show_result: false,
            show_notes: false,
            confirming_delete: false,
            copied: [None, None, None],
            live_rating: None,
            comment,
            tags,
            watched,
            _subscriptions: [_state, watched_subscription, tags_subscription],
            _delay,
        }
    }

    fn send(&self, command: impl Into<faf_domain::AppCommand>, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let busy = self
            .core
            .read(cx)
            .read(|state| matches!(state.replays.status, ReplayStatus::Connecting { .. }));
        if self.item.watchable() && !busy {
            self.watched
                .update(cx, |marks, cx| marks.set(&self.item, true, cx));
            self.send(self.item.watch(), cx);
            window.close_dialog(cx);
        }
    }

    fn open_insights(&self, online: Option<&VaultReplay>, window: &mut Window, cx: &mut App) {
        let title = if self.item.title().is_empty() {
            self.item.uid().map_or_else(
                || t("common.notAvailable"),
                |uid| t_args("replays.starting.unnamed", &[("uid", &uid.to_string())]),
            )
        } else {
            self.item.title().to_owned()
        };
        let teams: Vec<ReplayTeam> = match (&self.item, online) {
            (ReplayItem::Online(replay), _) | (ReplayItem::Local(_), Some(replay)) => {
                replay.teams.clone()
            }
            (ReplayItem::Local(replay), None) => replay
                .teams
                .iter()
                .map(|team| ReplayTeam {
                    team: if team.team == "null" {
                        -1
                    } else {
                        team.team.parse().unwrap_or(0)
                    },
                    players: team
                        .players
                        .iter()
                        .map(|p| ReplayPlayer {
                            name: p.name.clone(),
                            avatar_url: None,
                            avatar_tooltip: None,
                            faction: p.faction,
                            rating: p.rating,
                            rating_change: None,
                            outcome: String::new(),
                            score: None,
                            country: p.country.clone(),
                            start_spot: p.start_spot,
                        })
                        .collect(),
                })
                .collect(),
            (ReplayItem::Live(_), _) => Vec::new(),
        };
        analysis::open(
            self.core.clone(),
            self.item.clone(),
            title,
            teams,
            window,
            cx,
        );
    }

    fn notes(&self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let tags = parse_tags(&self.tags.read(cx).value());
        let too_many = tags.len() > REPLAY_TAGS_PER_REPLAY;
        let limit = REPLAY_TAGS_PER_REPLAY.to_string();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::i18n::label("replays.notes.title")),
            )
            .child(vault::field(
                "replays.notes.comment",
                Input::new(&self.comment)
                    .small()
                    .min_h(px(32.))
                    .bg(colors.bg)
                    .text_size(crate::text_scale::body())
                    .aria_label(crate::i18n::label("replays.notes.comment")),
                cx,
            ))
            .child(vault::field(
                "replays.notes.tags",
                Input::new(&self.tags)
                    .small()
                    .min_h(px(32.))
                    .bg(colors.bg)
                    .text_size(crate::text_scale::body())
                    .aria_label(crate::i18n::label("replays.notes.tags")),
                cx,
            ))
            .child(
                div()
                    .id("replay-note-tag-limit")
                    .when(too_many, |line| line.role(Role::Alert))
                    .text_size(px(12.))
                    .text_color(if too_many {
                        colors.color("error-text")
                    } else {
                        colors.muted
                    })
                    .child(t_args(
                        if too_many {
                            "replays.notes.tagsOverLimit"
                        } else {
                            "replays.notes.tagsLimit"
                        },
                        &[("limit", &limit)],
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap(colors.space(2))
                    .child(
                        vault::button("save-replay-note", "replays.notes.save")
                            .primary()
                            .disabled(too_many)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let comment = this.comment.read(cx).value().to_string();
                                let tags = parse_tags(&this.tags.read(cx).value());
                                if tags.len() <= REPLAY_TAGS_PER_REPLAY {
                                    this.save_note(comment, tags, cx);
                                }
                            })),
                    )
                    .child(
                        vault::button("clear-replay-note", "replays.notes.clear").on_click(
                            cx.listener(|this, _, window, cx| {
                                this.comment
                                    .update(cx, |state, cx| state.set_value("", window, cx));
                                this.tags
                                    .update(cx, |state, cx| state.set_value("", window, cx));
                                this.save_note(String::new(), Vec::new(), cx);
                            }),
                        ),
                    )
                    .child(
                        div()
                            .text_color(colors.muted)
                            .text_size(px(11.))
                            .self_center()
                            .child(crate::i18n::label("replays.notes.private")),
                    ),
            )
    }

    fn save_note(&mut self, comment: String, tags: Vec<String>, cx: &mut Context<Self>) {
        self.send(
            SettingsCommand::SetReplayNote {
                replay_id: self.item.uid().unwrap_or_default(),
                local_path: self.item.path().map(str::to_owned),
                comment,
                tags,
            },
            cx,
        );
        self.show_notes = false;
        cx.notify();
    }

    fn live_actions(
        &self,
        tracking: Option<&LiveReplayTracking>,
        wait: u32,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let ReplayItem::Live(game) = &self.item else {
            return vec![];
        };
        if wait == 0 {
            return vec![self
                .watch_button("replays.live.watch", busy, cx)
                .accessibility_label(t_args("replays.live.watchTitle", &[("title", &game.title)]))
                .into_any_element()];
        }
        let mut actions = vec![div()
            .self_center()
            .text_color(tokens(cx).muted)
            .child(t_args(
                "replays.live.readyIn",
                &[("time", &duration_text(wait as i32))],
            ))
            .into_any_element()];
        if let Some(tracking) = tracking.filter(|tracking| tracking.target.uid == game.id) {
            actions.push(
                div()
                    .self_center()
                    .child(t(match tracking.action {
                        LiveReplayTrackingAction::Notify => "replays.live.notificationSet",
                        LiveReplayTrackingAction::Watch => "replays.live.autoWatchSet",
                    }))
                    .into_any_element(),
            );
            actions.push(
                vault::button("replay-track-cancel", "replays.live.cancelTracking")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send(ReplayCommand::CancelLiveTracking, cx)
                    }))
                    .into_any_element(),
            );
        } else {
            for (action, key) in [
                (LiveReplayTrackingAction::Notify, "replays.live.notifyMe"),
                (
                    LiveReplayTrackingAction::Watch,
                    "replays.live.watchAutomatically",
                ),
            ] {
                let target = live_target(game);
                actions.push(
                    vault::button(key, key)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send(
                                ReplayCommand::TrackLive {
                                    target: target.clone(),
                                    action,
                                },
                                cx,
                            );
                        }))
                        .into_any_element(),
                );
            }
        }
        actions
    }

    fn copy_button(
        &self,
        action: CopyAction,
        value: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = tokens(cx).clone();
        let copied = self.copied[action as usize].is_some();
        let key = match (action, copied) {
            (CopyAction::Id, false) => "replays.detail.copyId",
            (CopyAction::Id, true) => "replays.detail.idCopied",
            (CopyAction::Link, false) => "replays.detail.copyLink",
            (CopyAction::Link, true) => "replays.detail.copiedShort",
            (CopyAction::Map, false) => "lobby.browser.copyMapName",
            (CopyAction::Map, true) => "lobby.browser.mapNameCopied",
        };
        let label = t(key);
        let hint = if action == CopyAction::Map && !copied {
            format!("{label}\n{value}")
        } else {
            label.clone()
        };
        let icon_name = if copied {
            "check"
        } else if action == CopyAction::Link {
            "external"
        } else {
            "copy"
        };
        let click_value = value.clone();
        let key_value = value;
        // `.replay-card-icon-btn`: 22 px, muted icon at 13 px brightening on hover.
        div()
            .id(("replay-copy", action as usize))
            .role(Role::Button)
            .aria_label(label)
            .tab_index(0)
            .flex_none()
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(colors.radius("sm"))
            .text_color(colors.muted)
            .cursor_pointer()
            .hover(move |button| button.bg(colors.surface_hover).text_color(colors.text))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |view, _, _, cx| {
                view.trigger_copy(action, click_value.clone(), cx);
            }))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                if !event.keystroke.modifiers.modified()
                    && matches!(event.keystroke.key.as_str(), "enter" | "space")
                {
                    view.trigger_copy(action, key_value.clone(), cx);
                    cx.stop_propagation();
                }
            }))
            .child(crate::theme::icon(icon_name).size(px(13.)))
    }

    fn trigger_copy(&mut self, action: CopyAction, value: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(value));
        let index = action as usize;
        self.copied[index] = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = view.update(cx, |view, cx| {
                view.copied[index] = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// `.replay-detail-eyebrow`: the number people quote at each other, and
    /// the two things done with it: copy the number, copy the link.
    fn eyebrow(&self, uid: i32, offline: bool, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .min_h(px(22.))
            .text_size(px(11.))
            .font_weight(FontWeight(650.))
            .text_color(colors.muted)
            .child(if uid > 0 {
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(format!("#{uid}"))
            } else {
                div().child(t("replays.local.noReplayId").to_uppercase())
            })
            .when(uid > 0, |row| {
                row.child(self.copy_button(CopyAction::Id, uid.to_string(), cx))
                    .when(
                        !offline && !matches!(self.item, ReplayItem::Live(_)),
                        |row| {
                            row.child(self.copy_button(
                                CopyAction::Link,
                                format!("https://replay.faforever.com/{uid}"),
                                cx,
                            ))
                        },
                    )
            })
    }

    /// `.replay-detail-map`: the map's name, and what can be done to have it.
    fn map_bar(
        &self,
        preview: &rows::PreviewData,
        generator: &GeneratorStatus,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = tokens(cx).clone();
        let generated = is_generated_map(&preview.map);
        let (installed, download) = self.core.read(cx).read(|state| {
            let folder = faf_domain::state::maps::base_folder_name(&preview.map);
            let installed = state.maps.installed.iter().any(|map| {
                faf_domain::state::maps::base_folder_name(&map.folder_name)
                    .eq_ignore_ascii_case(&folder)
            });
            let download = (!generated && !installed && state.auth.mode != AuthMode::Offline)
                .then(|| self.maps.find(&preview.map))
                .flatten()
                .filter(|record| !record.download_url.is_empty())
                .map(|record| MapsCommand::InstallMap {
                    folder_name: record.folder_name.clone(),
                    download_url: record.download_url.clone(),
                });
            (installed, download)
        });
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(colors.space(2))
            .gap_y(px(6.))
            .min_w_0()
            .text_size(px(15.))
            .text_color(colors.text)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .child(crate::theme::icon("maps").size(px(15.))),
            )
            .child(div().min_w_0().child(preview.label.clone()))
            .when(
                generated || matches!(self.item, ReplayItem::Live(_)) && !preview.map.is_empty(),
                |row| row.child(self.copy_button(CopyAction::Map, preview.map.clone(), cx)),
            );
        if preview.resolving {
            row = row.child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(crate::i18n::label("replays.detail.resolvingMap")),
            );
        } else if generated && !installed {
            let folder = preview.map.clone();
            let button = map_action(
                "replay-generate-map",
                "refresh",
                "lobby.details.generateMap",
            )
            .disabled(generator.is_busy())
            .on_click(cx.listener(move |view, _, _, cx| {
                view.send(
                    MapGeneratorCommand::GenerateNamed {
                        map_name: folder.clone(),
                    },
                    cx,
                );
            }));
            row = row
                .child(button)
                .children(generator_progress(generator).map(|state| {
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(state)
                }));
        } else if let Some(command) = download {
            row = row.child(
                map_action(
                    "replay-download-map",
                    "download",
                    "lobby.details.downloadMap",
                )
                .on_click(cx.listener(move |view, _, _, cx| view.send(command.clone(), cx))),
            );
        }
        row
    }

    /// `.replay-detail-hero`: the map as a dimmed backdrop across the top of
    /// the window, and in front of it the whole preview, what the replay is,
    /// and the way in.
    #[allow(clippy::too_many_arguments)]
    fn hero(
        &mut self,
        preview: &rows::PreviewData,
        generator: &GeneratorStatus,
        card_title: String,
        uid: i32,
        offline: bool,
        dialog_width: f32,
        (busy, wait, tracking): (bool, u32, Option<&LiveReplayTracking>),
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = tokens(cx).clone();
        let narrow = dialog_width <= 760.;
        let backdrop = preview.image(&mut self.art, &self.core, &self.maps, true, cx);
        let image = preview.image(&mut self.art, &self.core, &self.maps, true, cx);
        let preview_label = t_args("maps.preview.enlarge", &[("name", &preview.label)]);
        let to_enlarge = preview.clone();
        let thumb = div()
            .id("replay-map-enlarge")
            .group("replay-map-enlarge")
            .relative()
            .flex_none()
            .size(px(if narrow { 104. } else { 148. }))
            .overflow_hidden()
            .border_1()
            .border_color(colors.border)
            .hover(|thumb| thumb.border_color(colors.border_strong))
            .rounded(colors.radius("lg"))
            .bg(colors.surface_raised)
            .shadow(vec![BoxShadow {
                color: colors.bg.opacity(0.6),
                offset: point(px(0.), px(6.)),
                blur_radius: px(18.),
                spread_radius: px(0.),
                inset: false,
            }])
            .role(Role::Button)
            .aria_label(preview_label.clone())
            .tab_index(0)
            .cursor_pointer()
            .focus_visible(|style| style.border_color(colors.accent))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(preview_label.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |view, _, window, cx| {
                view.enlarge_map(to_enlarge.clone(), window, cx)
            }))
            .on_a11y_action(AccessibleAction::Click, {
                let weak = cx.weak_entity();
                let preview = preview.clone();
                move |_, window, cx| {
                    let _ =
                        weak.update(cx, |view, cx| view.enlarge_map(preview.clone(), window, cx));
                }
            })
            .on_key_down(cx.listener({
                let preview = preview.clone();
                move |view, event: &KeyDownEvent, window, cx| {
                    if !event.keystroke.modifiers.modified()
                        && matches!(event.keystroke.key.as_str(), "enter" | "space")
                    {
                        view.enlarge_map(preview.clone(), window, cx);
                        cx.stop_propagation();
                    }
                }
            }))
            .child(image)
            // `.replay-detail-thumb-zoom`: says the preview opens larger,
            // on the pointed preview only.
            .child(
                div()
                    .absolute()
                    .right(px(6.))
                    .bottom(px(6.))
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("sm"))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border)
                    .text_color(colors.text)
                    .opacity(0.)
                    .group_hover("replay-map-enlarge", |zoom| zoom.opacity(1.))
                    .child(crate::theme::icon("search").size(px(14.))),
            );
        let processing =
            matches!(&self.item, ReplayItem::Online(replay) if !replay.replay_available);
        let headtext = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(self.eyebrow(uid, offline, cx))
            .child(
                div()
                    .text_size(px(if narrow { 22. } else { 30. }))
                    .font_weight(FontWeight::BOLD)
                    .line_height(relative(1.15))
                    .text_color(colors.text)
                    .child(card_title),
            )
            .child(self.map_bar(preview, generator, cx))
            .when(processing, |text| {
                text.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.warn)
                        .child(crate::i18n::label("replays.detail.processing")),
                )
            });
        let way_in = if matches!(self.item, ReplayItem::Live(_)) {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .items_end()
                .gap(colors.space(2))
                .children(self.live_actions(tracking, wait, busy, cx))
        } else {
            let key = if !self.item.watchable() && matches!(self.item, ReplayItem::Online(_)) {
                "replays.detail.notUploaded"
            } else {
                "replays.detail.watch"
            };
            let btn = self.watch_button(key, busy || !self.item.watchable(), cx);
            div()
                .flex_none()
                .when(narrow, |box_| box_.w_full())
                .child(if narrow { btn.w_full() } else { btn })
        };
        let surface = colors.surface;
        let container = div()
            .relative()
            .overflow_hidden()
            .pt(px(24.))
            .pb(px(24.))
            .pl(px(24.))
            .pr(px(if narrow { 40. } else { 56. }))
            .rounded_t(colors.radius("xl"))
            .border_b_1()
            .border_color(colors.border)
            // `.replay-detail-hero-backdrop`: decoration only, the map cropped
            // to the hero at 60 %, darkened towards the text on the left and
            // towards the facts below.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex_none()
                            .w_full()
                            .aspect_square()
                            .opacity(0.6)
                            .child(backdrop),
                    )
                    // Three-stop horizontal wash matching `.replay-detail-hero-backdrop::after`:
                    // 94 % at 0 %, 80 % at 45 %, 35 % at 100 %.
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(relative(0.45))
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(surface.opacity(0.94), 0.),
                                linear_color_stop(surface.opacity(0.80), 1.),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(relative(0.45))
                            .right_0()
                            .bg(linear_gradient(
                                90.,
                                linear_color_stop(surface.opacity(0.80), 0.),
                                linear_color_stop(surface.opacity(0.35), 1.),
                            )),
                    )
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        0.,
                        linear_color_stop(surface.opacity(0.6), 0.),
                        linear_color_stop(surface.opacity(0.), 0.55),
                    ))),
            );
        if narrow {
            container
                .flex()
                .flex_col()
                .gap(colors.space(4))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(20.))
                        .child(thumb)
                        .child(headtext),
                )
                .child(way_in)
        } else {
            container
                .flex()
                .items_center()
                .gap(px(20.))
                .child(thumb)
                .child(headtext)
                .child(way_in)
        }
    }

    /// The community rating fact: five stars and the score, opening the
    /// game's reviews where it can be rated. No score, no stars: five empty
    /// stars read as a score of zero, so the word alone stays the way in.
    fn rating_fact(
        &self,
        (average, count): (Option<f32>, Option<i32>),
        rateable: bool,
        colors: &crate::theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = match average {
            Some(average) => {
                let rating = colors.color("rating");
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .child(div().flex().gap(px(2.)).children((1..=5).map(|step| {
                        let filled = average >= step as f32 - 0.5;
                        div()
                            .flex()
                            .text_color(if filled { rating } else { colors.subtle })
                            .child(crate::theme::star(filled).size(px(15.)))
                    })))
                    .child(format!("{average:.1}"))
                    .children(count.filter(|count| *count > 0).map(|count| {
                        div()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(colors.muted)
                            .child(format!("\u{b7} {count}"))
                    }))
            }
            None => div().child(t("replays.detail.notReviewed")),
        };
        let score = average.map_or_else(
            || t("replays.detail.noRatingYet"),
            |average| {
                t_args(
                    "reviews.scoreAria",
                    &[("score", &format!("{average:.1}")), ("of", "5")],
                )
            },
        );
        if !rateable {
            return div()
                .id("replay-rating")
                .role(Role::Label)
                .aria_label(score.clone())
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(score.clone()).build(window, cx)
                })
                .child(value)
                .into_any_element();
        }
        let hint = t("replays.detail.rateReplay");
        div()
            .id("replay-rating")
            .flex()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("replay-rate")
                    .role(Role::Button)
                    .aria_label(format!("{hint}: {score}"))
                    .tab_index(0)
                    .cursor_pointer()
                    .px(px(4.))
                    .py(px(2.))
                    .mx(px(-4.))
                    .my(px(-2.))
                    .rounded(colors.radius("sm"))
                    .hover(|button| button.bg(colors.surface_hover))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(|view, _, window, cx| view.open_reviews(window, cx)))
                    .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                        if !event.keystroke.modifiers.modified()
                            && matches!(event.keystroke.key.as_str(), "enter" | "space")
                        {
                            view.open_reviews(window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(value),
            )
            .into_any_element()
    }

    fn enlarge_map(&self, preview: rows::PreviewData, window: &mut Window, cx: &mut Context<Self>) {
        let label = preview.label.clone();
        let card_title = self.item.title().to_owned();
        let subtitle = (!card_title.is_empty() && card_title != label).then_some(card_title);
        let parent = cx.entity();
        let view = cx.new(|cx| {
            let subscription = cx.observe(&parent, |_, _, cx| cx.notify());
            let zoom = cx.new(|cx| ZoomState::new(label.clone(), cx));
            ReplayMapPreview {
                parent,
                preview,
                subtitle,
                zoom,
                _subscription: subscription,
            }
        });
        // `.modal-panel.replay-preview-overlay`: 16 px inside, as wide as
        // `min(92vh - 180px, 100vw - 48px, 1040px)`.
        window.open_dialog(cx, move |dialog, window, cx| {
            let colors = tokens(cx);
            dialog
                .centered()
                .entrance(gpui_kit::component::dialog::DialogEntrance::None)
                .width(px(replay_preview_width(window)))
                .p(px(16.))
                .bg(colors.surface)
                .border_color(colors.border)
                .rounded(colors.radius("xl"))
                .child(view.clone())
        });
    }

    /// `.replay-watch-button.replay-detail-hero-watch`: the way in, large, on
    /// the right of the hero.
    fn watch_button(&self, key: &'static str, disabled: bool, cx: &mut Context<Self>) -> Button {
        crate::controls::button("replay-watch")
            .primary()
            .primary_disabled(disabled, cx)
            .min_w(px(200.))
            .h(px(52.))
            .px(px(20.))
            .accessibility_label(t(key))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::theme::icon("play").size(px(18.)))
                    .child(t(key)),
            )
            .on_click(cx.listener(|this, _, window, cx| this.watch(window, cx)))
    }

    fn open_reviews(&self, window: &mut Window, cx: &mut App) {
        let Some(uid) = self.item.uid().filter(|uid| *uid > 0) else {
            return;
        };
        vault::reviews::open(
            &self.core,
            ReviewTarget {
                kind: ReviewKind::Game,
                id: uid,
                name: self.item.title().to_owned(),
            },
            window,
            cx,
        );
    }

    /// `.replay-detail-toolbar`'s tools: what can be done with the replay
    /// besides watching it, along the window's bottom edge.
    fn tools(
        &self,
        download: &ReplayDownloadStatus,
        online: Option<&VaultReplay>,
        cx: &mut Context<Self>,
    ) -> Vec<Button> {
        let colors = tokens(cx).clone();
        let mut tools = Vec::new();
        if let ReplayItem::Online(replay) = &self.item {
            let uid = replay.uid;
            match download {
                ReplayDownloadStatus::Downloading {
                    uid: downloading,
                    progress,
                } if *downloading == uid => {
                    let label = progress.map_or_else(
                        || t("replays.detail.downloading"),
                        |percent| format!("{} {percent}%", t("replays.detail.downloading")),
                    );
                    tools.push(
                        tool("download-replay", "download", label, false, &colors).disabled(true),
                    );
                    tools.push(
                        tool(
                            "cancel-replay-download",
                            "close",
                            t("common.cancel"),
                            false,
                            &colors,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send(ReplayCommand::CancelDownload { uid }, cx);
                        })),
                    );
                }
                ReplayDownloadStatus::Downloaded {
                    uid: downloaded, ..
                } if *downloaded == uid => {
                    tools.push(
                        tool(
                            "download-replay",
                            "download",
                            t("replays.detail.downloaded"),
                            false,
                            &colors,
                        )
                        .disabled(true),
                    );
                }
                _ => tools.push(
                    tool(
                        "download-replay",
                        "download",
                        t("replays.detail.downloadShort"),
                        false,
                        &colors,
                    )
                    .tooltip(crate::i18n::label("replays.detail.downloadReplay"))
                    .accessibility_label(crate::i18n::label("replays.detail.downloadReplay"))
                    .disabled(!replay.replay_available)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(ReplayCommand::DownloadVault { uid }, cx)
                    })),
                ),
            }
        }
        // The shortest path from "that game went badly" to a request someone
        // can answer: Training reads the replay back out of state.
        tools.push(
            tool(
                "replay-request-review",
                "book",
                t("replays.detail.requestReviewShort"),
                false,
                &colors,
            )
            .tooltip(crate::i18n::label("replays.detail.requestReview"))
            .on_click(cx.listener(|this, _, window, cx| {
                let replay_uid = this.item.uid().filter(|uid| *uid > 0);
                let local_path = this.item.path().map(str::to_owned);
                this.send(
                    TrainingCommand::OpenReview {
                        replay_uid,
                        local_path,
                    },
                    cx,
                );
                this.send(NavCommand::Select { tab: Tab::Training }, cx);
                window.close_dialog(cx);
            })),
        );
        // A toggle keeps one name and says its state by being lit; the
        // tooltip says what pressing it again does.
        let marked = self.watched.read(cx).contains(&self.item);
        tools.push(
            tool(
                "toggle-replay-watched",
                if marked { "check" } else { "eye" },
                t("replays.watched.mark"),
                marked,
                &colors,
            )
            .tooltip(crate::i18n::label(watched::label(marked)))
            .accessibility_label(watched::aria(marked, self.item.title()))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.watched
                    .update(cx, |marks, cx| marks.set(&view.item, !marked, cx));
            })),
        );
        let uid = self.item.uid().unwrap_or_default();
        if uid > 0 || self.item.path().is_some() {
            // Lit when there is a note, so a tagged game says so before the
            // notes are opened.
            let has_note = self.core.read(cx).read(|state| {
                state
                    .settings
                    .social
                    .replay_note_for(uid, self.item.path())
                    .is_some()
            });
            tools.push(
                tool(
                    "replay-notes-toggle",
                    "edit",
                    t("replays.notes.open"),
                    has_note || self.show_notes,
                    &colors,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_notes = !this.show_notes;
                    cx.notify();
                })),
            );
        }
        if self.item.path().is_some() {
            tools.push(
                tool(
                    "reveal-local-replay",
                    "folder",
                    t("replays.detail.showInExplorer"),
                    false,
                    &colors,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Some(path) = view.item.path() {
                        cx.reveal_path(Path::new(path));
                    }
                })),
            );
        }
        // What the replay file itself holds: chat, options, mods and the
        // analysis tabs.
        if self.item.watchable() {
            let online = online.cloned();
            tools.push(
                tool(
                    "replay-details-toggle",
                    "list",
                    t("replays.detail.loadDetailsShort"),
                    false,
                    &colors,
                )
                .tooltip(crate::i18n::label("replays.insights.openHint"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_insights(online.as_ref(), window, cx);
                })),
            );
        }
        tools
    }

    fn delete_prompt(&self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let key = "replays.local.confirmDeleteBody";
        let body = t_args(key, &[("name", self.item.title())]);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .p(colors.space(3))
            .rounded(colors.radius("md"))
            .border_1()
            .border_color(colors.error)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::i18n::label("replays.local.confirmDelete")),
            )
            .child(if body == key {
                self.item.title().to_owned()
            } else {
                body
            })
            .child(
                div()
                    .flex()
                    .gap(colors.space(2))
                    .child(
                        vault::button("cancel-replay-delete", "replays.local.cancel").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.confirming_delete = false;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        vault::button("confirm-replay-delete", "replays.local.delete")
                            .danger()
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(path) = this.item.path().map(str::to_owned) {
                                    this.send(ReplayCommand::DeleteLocal { path }, cx);
                                    window.close_dialog(cx);
                                }
                            })),
                    ),
            )
    }

    /// `.replay-detail-lineup`: the teams, with the result switch over them on
    /// the right and the reason a game has no result in its place. The count
    /// of teams and players stays the section's name, not a heading: the team
    /// titles and the facts already say it.
    fn lineup(
        &self,
        online: Option<&VaultReplay>,
        local: Option<&LocalReplay>,
        offline: bool,
        dialog_width: f32,
        (has_result, result_note): (bool, Option<String>),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = tokens(cx).clone();
        let live = matches!(self.item, ReplayItem::Live(_));
        let teams = roster::lineup(&self.item, online, local);
        let (team_count, player_count) = roster::counts(&teams);
        let summary = if player_count == 0 {
            t(if live {
                "replays.live.lineup"
            } else {
                "replays.detail.lineup"
            })
        } else {
            let players = crate::i18n::t_count("replays.detail.playerCount", player_count as i64);
            if team_count > 1 {
                t_args(
                    "replays.detail.teamSummary",
                    &[("teams", &team_count.to_string()), ("players", &players)],
                )
            } else {
                players
            }
        };
        let menu = (!offline).then(|| roster::PlayerActions {
            core: self.core.clone(),
            replay_id: self.item.uid(),
            close_replay: true,
        });
        let show_result = self.show_result;
        let reveal = has_result.then(|| {
            let key = if show_result {
                "replays.detail.hideResults"
            } else {
                "replays.detail.gameResult"
            };
            crate::controls::button("replay-results-toggle")
                .flex_none()
                .h(px(32.))
                .min_w(px(132.))
                .px(px(10.))
                .when(show_result, |button| {
                    button
                        .border_color(colors.border_strong)
                        .bg(colors.surface_hover)
                })
                .accessibility_label(t(key))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .child(crate::theme::icon("eye").size(px(13.)))
                        .child(t(key)),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_result = !this.show_result;
                    cx.notify();
                }))
        });
        let versus = roster::is_versus(&teams);
        let sole = roster::is_sole_team(&teams);
        // `.replay-detail-section-head-end` overlaid on the 38 px team headings
        // row for 2-team matchups and lone teams when the dialog is wide enough
        // (`online-replays.css` lines 2937-2968).
        let overlay_head = !teams.is_empty() && (versus || sole) && dialog_width > 860.;
        let head = (result_note.is_some() || reveal.is_some()).then(|| {
            let mut row = div()
                .flex()
                .items_center()
                .justify_end()
                .gap_x(colors.space(3))
                .gap_y(colors.space(2));
            if overlay_head {
                let inner_width = (dialog_width - 32.).max(0.);
                let max_width = if versus {
                    (inner_width * 0.5 - 190.).max(160.)
                } else {
                    (inner_width - 220.).max(160.)
                };
                row = row
                    .absolute()
                    .top(colors.space(3))
                    .right_0()
                    .h(px(38.))
                    .max_w(px(max_width));
            } else {
                row = row.flex_wrap().min_h(px(34.)).mb(colors.space(2));
            }
            row.children(result_note.map(|note| {
                // The icon sits in the line, so a reason that wraps keeps it.
                div()
                    .id("replay-result-reason")
                    .role(Role::Note)
                    .aria_label(note.clone())
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .when(overlay_head, |el| el.justify_end())
                    .gap(px(5.))
                    .text_size(px(12.))
                    .line_height(relative(1.35))
                    .text_color(colors.muted)
                    .child(
                        div()
                            .flex_none()
                            .pt(px(1.))
                            .child(crate::theme::icon("info").size(px(14.))),
                    )
                    .child(div().min_w_0().child(note))
            }))
            .children(reveal)
        });
        let content = if teams.is_empty() {
            div()
                .p(colors.space(4))
                .flex()
                .justify_center()
                .text_color(colors.muted)
                .child(t(if live {
                    "replays.live.lineupUnavailable"
                } else {
                    "replays.detail.noLineup"
                }))
        } else {
            roster::render(
                teams,
                true,
                self.show_result && !live,
                menu,
                self.core.read(cx),
                cx,
            )
        };
        let mut section = div()
            .id("replay-lineup")
            .role(Role::Group)
            .aria_label(summary)
            .flex()
            .flex_col()
            .min_w_0()
            .pt(colors.space(3));
        if overlay_head {
            section = section.relative().child(content).children(head);
        } else {
            section = section.children(head).child(content);
        }
        section
    }
}

/// `.replay-detail-toolbar > .replay-detail-tool`: an even share of the
/// toolbar, an icon and a short label, lit while its state is on.
fn tool(
    id: &'static str,
    icon_name: &'static str,
    label: String,
    on: bool,
    colors: &crate::theme::Tokens,
) -> Button {
    crate::controls::button(id)
        .ghost()
        .flex_auto()
        .h(px(48.))
        .px(px(14.))
        .rounded(colors.radius("md"))
        .when(on, |tool| tool.bg(colors.surface_hover))
        .accessibility_label(label.clone())
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight(550.))
                .text_color(colors.text)
                .whitespace_nowrap()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .text_color(if on { colors.text } else { colors.muted })
                        .child(crate::theme::icon(icon_name).size(px(16.))),
                )
                .child(label),
        )
}

/// `.replay-detail-facts`: one fact, its name in small capitals over its
/// value, divided from the one before it by a rule when laid out in columns.
fn fact(
    label: &'static str,
    value: AnyElement,
    first: bool,
    last: bool,
    divided: bool,
    colors: &crate::theme::Tokens,
) -> Div {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .when(divided, |cell| {
            cell.px(colors.space(4))
                .when(first, |cell| cell.pl_0())
                .when(last, |cell| cell.pr_0())
                .when(!first, |cell| cell.border_l_1().border_color(colors.border))
        })
        .when(!divided, |cell| cell.flex_1())
        .child(
            div()
                .truncate()
                .text_size(px(11.))
                .font_weight(FontWeight(650.))
                .text_color(colors.subtle)
                .child(t(label).to_uppercase()),
        )
        .child(
            div()
                .min_w_0()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(value),
        )
}

/// Five facts to a row for replays (`.replay-detail-facts-five`); four for live games.
const FACTS_PER_ROW: usize = 5;
const LIVE_FACTS_PER_ROW: usize = 4;

impl Render for ReplayDetail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let dialog_width = (f32::from(window.viewport_size().width) * 0.96).min(1040.);
        let uid = self.item.uid().unwrap_or_default();
        let key = replay_read_key(uid, self.item.path());
        let (
            preview,
            busy,
            download,
            tracking,
            online,
            local,
            sim_mods,
            offline,
            lookup,
            generator,
            map_size,
        ) = self.core.read(cx).read(|state| {
            let data = &state.replays;
            let lookup = data.online_lookups.get(&uid).cloned();
            let online = lookup.as_ref().and_then(|answer| match answer {
                OnlineLookup::Found(replay) => Some((**replay).clone()),
                _ => None,
            });
            let local_match = (uid > 0 && matches!(self.item, ReplayItem::Online(_)))
                .then(|| {
                    data.local
                        .iter()
                        .find(|file| file.uid == Some(uid))
                        .cloned()
                })
                .flatten();
            let sim_mods = match &self.item {
                ReplayItem::Local(replay) => replay.sim_mods.clone(),
                ReplayItem::Live(game) => game.sim_mods.values().cloned().collect(),
                ReplayItem::Online(_) => data
                    .replay_details
                    .get(&key)
                    .filter(|detail| !detail.sim_mods.is_empty())
                    .map(|detail| detail.sim_mods.clone())
                    .or_else(|| {
                        local_match
                            .as_ref()
                            .filter(|file| !file.sim_mods.is_empty())
                            .map(|file| file.sim_mods.clone())
                    })
                    .or_else(|| data.resolved_sim_mods.get(&uid).cloned())
                    .unwrap_or_default(),
            };
            let preview = self.item.preview_data(state, &self.maps);
            let map_size =
                crate::views::play::maps::compact_map_size(&self.maps, &preview.map, state);
            (
                preview,
                matches!(data.status, ReplayStatus::Connecting { .. }),
                data.download_status.clone(),
                data.live_tracking.clone(),
                online,
                local_match,
                sim_mods,
                state.auth.mode == AuthMode::Offline,
                lookup,
                state.map_generator.status.clone(),
                map_size,
            )
        });
        let live = matches!(self.item, ReplayItem::Live(_));
        let wait = if let ReplayItem::Live(game) = &self.item {
            live::delay(game)
        } else {
            0
        };
        let unknown = || t("replays.detail.unknown");
        let text = |value: String| value.into_any_element();
        let mut fields: Vec<(&'static str, AnyElement)> = Vec::new();
        if let ReplayItem::Live(game) = &self.item {
            fields.push((
                "replays.column.started",
                text(
                    game.launched_at
                        .filter(|time| *time > 0)
                        .map(|time| crate::datetime::short_date_time(time.into()))
                        .unwrap_or_else(|| t("replays.live.startUnavailable")),
                ),
            ));
            fields.push((
                "replays.detail.players",
                text(self.item.player_count().to_string()),
            ));
            fields.push((
                "replays.detail.avgRating",
                text(
                    self.item
                        .rating()
                        .map_or_else(|| t("replays.detail.unrated"), |rating| rating.to_string()),
                ),
            ));
            fields.push((
                "replays.live.runningFor",
                text(
                    self.item
                        .length()
                        .map_or_else(|| t("common.notAvailable"), format_duration),
                ),
            ));
            fields.push((
                "replays.detail.featuredMod",
                text(live::mod_label(self.item.mod_name())),
            ));
            fields.push(("replays.column.host", text(game.host.clone())));
            fields.push((
                "replays.live.gameType",
                text(live::game_type_label(&game.game_type)),
            ));
            fields.push((
                "replays.live.gameSize",
                text(crate::i18n::t_count(
                    "replays.live.slots",
                    game.max_players.into(),
                )),
            ));
            let visibility = t(if game.visibility.eq_ignore_ascii_case("friends") {
                "lobby.host.visibility.friends"
            } else {
                "lobby.host.visibility.public"
            });
            let visibility = if game.password_protected {
                format!("{visibility} \u{b7} {}", t("lobby.host.passwordProtected"))
            } else {
                visibility
            };
            fields.push(("lobby.details.visibility", text(visibility)));
            if game.rating_min.is_some() || game.rating_max.is_some() {
                let min = game
                    .rating_min
                    .map_or_else(|| t("common.notAvailable"), |value| value.to_string());
                let max = game
                    .rating_max
                    .map_or_else(|| t("common.notAvailable"), |value| value.to_string());
                let mut range = format!("{min} - {max}");
                if game.enforce_rating_range {
                    range = format!("{} ({})", range, t("replays.live.ratingEnforced"));
                }
                fields.push(("lobby.details.ratingRange", text(range)));
            }
        } else {
            // `ReplayDetailFacts`, in its order: the date over the time, the
            // real time over the game time, which are routinely minutes apart.
            let started = self.item.timestamp();
            let (real, game) = match &self.item {
                ReplayItem::Online(replay) => {
                    (replay.duration_seconds, replay.game_duration_seconds)
                }
                ReplayItem::Local(replay) => (replay.duration_seconds, None),
                ReplayItem::Live(_) => (None, None),
            };
            let (quality, reviews) = match &self.item {
                ReplayItem::Online(replay) => (
                    replay.quality,
                    (replay.reviews_average, replay.reviews_count),
                ),
                _ => (
                    online.as_ref().and_then(|found| found.quality),
                    online.as_ref().map_or((None, None), |found| {
                        (found.reviews_average, found.reviews_count)
                    }),
                ),
            };
            let reviews = self.live_rating.unwrap_or(reviews);
            let rating = self.rating_fact(reviews, uid > 0 && !offline, &colors, cx);
            fields.extend([
                (
                    "replays.detail.date",
                    text(started.map_or_else(unknown, crate::datetime::date)),
                ),
                (
                    "replays.detail.realTime",
                    text(real.map_or_else(unknown, format_duration)),
                ),
                (
                    "replays.detail.players",
                    text(self.item.player_count().to_string()),
                ),
                (
                    "replays.detail.avgRating",
                    text(
                        self.item.rating().map_or_else(
                            || t("replays.detail.unrated"),
                            |rating| rating.to_string(),
                        ),
                    ),
                ),
                (
                    "replays.filters.mapSize",
                    text(map_size.unwrap_or_else(unknown)),
                ),
                (
                    "replays.detail.time",
                    text(started.map_or_else(unknown, crate::datetime::time)),
                ),
                (
                    "replays.detail.gameTime",
                    text(game.map_or_else(unknown, format_duration)),
                ),
                (
                    "replays.detail.featuredMod",
                    text(if self.item.mod_name().is_empty() {
                        unknown()
                    } else {
                        self.item.mod_name().to_owned()
                    }),
                ),
                (
                    "replays.detail.quality",
                    text(quality.map_or_else(unknown, |quality| format!("{quality}%"))),
                ),
                ("maps.vault.communityRating", rating),
            ]);
        }
        // Match `.replay-detail-facts` / `.replay-detail-facts-five`:
        // centred `minmax(120px, max-content)` columns (140 px for live) with
        // hairlines when wide, falling back to stretched rows when narrow.
        let cols = if live {
            LIVE_FACTS_PER_ROW
        } else {
            FACTS_PER_ROW
        };
        let centred_facts = if live {
            dialog_width > 700.
        } else {
            dialog_width > 960.
        };
        let sim_mods_row = (!sim_mods.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight(650.))
                        .text_color(colors.subtle)
                        .child(t("replays.detail.simMods").to_uppercase()),
                )
                .child(div().flex().flex_wrap().gap(colors.space(1)).children(
                    sim_mods.iter().enumerate().map(|(ix, name)| {
                        crate::views::mods::vault_link(
                            &self.core,
                            ("replay-sim-mod", ix),
                            name.clone(),
                            true,
                        )
                    }),
                ))
        });
        let facts = if centred_facts {
            let col_min = if live { 140. } else { 120. };
            let mut columns: Vec<Vec<(&'static str, AnyElement)>> =
                (0..cols).map(|_| Vec::new()).collect();
            for (ix, entry) in fields.into_iter().enumerate() {
                columns[ix % cols].push(entry);
            }
            let active_cols = columns.iter().filter(|col| !col.is_empty()).count();
            let grid = div().flex().items_start().children(
                columns
                    .into_iter()
                    .take(active_cols)
                    .enumerate()
                    .map(|(col_ix, items)| {
                        div()
                            .flex_none()
                            .min_w(px(col_min))
                            .flex()
                            .flex_col()
                            .gap(colors.space(3))
                            .children(items.into_iter().map(|(label, value)| {
                                fact(
                                    label,
                                    value,
                                    col_ix == 0,
                                    col_ix + 1 == active_cols,
                                    true,
                                    &colors,
                                )
                            }))
                    }),
            );
            div()
                .flex()
                .justify_center()
                .py(colors.space(4))
                .border_b_1()
                .border_color(colors.border)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(colors.space(3))
                        .min_w_0()
                        .child(grid)
                        .children(sim_mods_row),
                )
        } else {
            let narrow_cols = if dialog_width <= 700. {
                2
            } else {
                ((dialog_width - 32. + 16.) / (140. + 16.)).floor().max(2.) as usize
            };
            let mut rows = Vec::new();
            let mut fields = fields.into_iter().peekable();
            while fields.peek().is_some() {
                let row: Vec<_> = fields.by_ref().take(narrow_cols).collect();
                let count = row.len();
                rows.push(div().flex().gap(colors.space(4)).children(
                    row.into_iter().enumerate().map(|(ix, (label, value))| {
                        fact(label, value, ix == 0, ix + 1 == count, false, &colors)
                    }),
                ));
            }
            div()
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .py(colors.space(4))
                .border_b_1()
                .border_color(colors.border)
                .children(rows)
                .children(sim_mods_row)
        };

        let card_title = if self.item.title().is_empty() {
            preview.label.clone()
        } else {
            self.item.title().to_owned()
        };
        let hero = self.hero(
            &preview,
            &generator,
            card_title,
            uid,
            offline,
            dialog_width,
            (busy, wait, tracking.as_ref()),
            cx,
        );
        let download_error = match &download {
            ReplayDownloadStatus::Failed {
                uid: failed,
                reason,
            } if *failed == uid => Some(t_args(
                "replays.detail.downloadFailed",
                &[("error", reason)],
            )),
            _ => None,
        };
        // Who won, and why it did not count: asked separately, so an unrated
        // game with a decisive outcome shows both (`replayValidity.ts`).
        let (has_result, result_note) = match &self.item {
            ReplayItem::Online(replay) => (
                validity::has_game_result(&replay.validity, &replay.teams),
                validity::result_note(&replay.validity, &replay.teams),
            ),
            ReplayItem::Local(_) => (
                online
                    .as_ref()
                    .is_some_and(|found| validity::has_game_result(&found.validity, &found.teams)),
                validity::local_rating_note(uid, lookup.as_ref()),
            ),
            ReplayItem::Live(_) => (false, None),
        };
        let result_note =
            result_note.or_else(|| (!live && !has_result).then(|| t("replays.detail.noResultYet")));
        let tools = if live {
            Vec::new()
        } else {
            self.tools(&download, online.as_ref(), cx)
        };
        let lineup = self.lineup(
            online.as_ref(),
            local.as_ref(),
            offline,
            dialog_width,
            (has_result, result_note),
            cx,
        );
        // Dialog::child supplies the one scrollable body, including the toolbar.
        div()
            .id("replay-detail-scroll")
            .flex()
            .flex_col()
            .child(hero)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(colors.space(4))
                    .children(download_error.map(|error| {
                        div()
                            .pt(colors.space(3))
                            .text_color(colors.error)
                            .child(error)
                    }))
                    .when(self.confirming_delete, |body| {
                        body.child(div().pt(colors.space(3)).child(self.delete_prompt(cx)))
                    })
                    .child(facts)
                    .when(wait > 0, |body| {
                        body.child(
                            div()
                                .pt(colors.space(3))
                                .text_color(colors.muted)
                                .child(crate::i18n::label("replays.live.delayHint")),
                        )
                    })
                    .child(lineup)
                    .when(self.show_notes, |body| {
                        body.child(div().pt(colors.space(4)).child(self.notes(cx)))
                    }),
            )
            .map(|panel| {
                if tools.is_empty() {
                    return panel.child(div().h(colors.space(4)));
                }
                let toolbar = colors.surface.blend(colors.bg.opacity(0.55));
                let mut row: Vec<AnyElement> = Vec::with_capacity(tools.len().saturating_mul(2));
                for (ix, tool) in tools.into_iter().enumerate() {
                    if ix > 0 {
                        // A sibling rule between tools so hover and active
                        // fills never enclose the divider.
                        row.push(
                            div()
                                .flex_none()
                                .w(px(1.))
                                .h(px(24.))
                                .mx(px(2.))
                                .bg(colors.border)
                                .into_any_element(),
                        );
                    }
                    row.push(tool.into_any_element());
                }
                panel.child(
                    div()
                        .mt(colors.space(4))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .px(colors.space(2))
                        .py(px(4.))
                        .border_t_1()
                        .border_color(colors.border)
                        .bg(toolbar)
                        .rounded_b(colors.radius("xl"))
                        .children(row),
                )
            })
    }
}

/// `.replay-detail-map-action`: a small button beside the map's name.
fn map_action(id: &'static str, icon_name: &'static str, key: &'static str) -> Button {
    crate::controls::button(id)
        .h(px(26.))
        .px(px(8.))
        .accessibility_label(t(key))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(12.))
                .child(crate::theme::icon(icon_name).size(px(13.)))
                .child(t(key)),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CopyAction {
    Id,
    Link,
    Map,
}

/// The overlay's width: `min(92vh - 180px, 100vw - 48px, 1040px)`, at
/// least `min(320px, 100vw - 48px)`.
fn replay_preview_width(window: &Window) -> f32 {
    let size = window.viewport_size();
    let room = f32::from(size.width) - 48.;
    (f32::from(size.height) * 0.92 - 180.)
        .min(room)
        .min(1040.)
        .max(room.min(320.))
}

struct ReplayMapPreview {
    parent: Entity<ReplayDetail>,
    preview: rows::PreviewData,
    /// The replay's title, under the map's name when it is not the same.
    subtitle: Option<String>,
    zoom: Entity<ZoomState>,
    _subscription: Subscription,
}

impl Render for ReplayMapPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The picture fills the panel less its padding and border.
        let side = px(replay_preview_width(window) - 34.);
        let label = self.preview.label.clone();
        let subtitle = self.subtitle.clone();
        self.parent.update(cx, |parent, cx| {
            let colors = tokens(cx).clone();
            let picture = self
                .preview
                .image(&mut parent.art, &parent.core, &parent.maps, true, cx);
            let record = parent.maps.find(&self.preview.map);
            let copy = large_preview_copy(&parent.core, &self.preview.map, record, cx);
            // `.map-preview-frame`: the heading, the picture and the name, 12 px
            // apart.
            div()
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .pr(px(28.))
                        .child(
                            div()
                                .mt(px(3.))
                                .min_w_0()
                                .truncate()
                                .text_size(px(22.))
                                .font_weight(FontWeight(650.))
                                .child(label),
                        )
                        .children(subtitle.map(|subtitle| {
                            div()
                                .mt(px(4.))
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .child(subtitle)
                        })),
                )
                .child(map_zoom::zoomable(&self.zoom, picture, copy, side, cx))
                .when(!self.preview.map.is_empty(), |view| {
                    // `.replay-preview-overlay-name`
                    view.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.subtle)
                                    .child(t("lobby.browser.mapFullName").to_uppercase()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .font_family(
                                        gpui_kit::component::Theme::global(cx)
                                            .mono_font_family
                                            .clone(),
                                    )
                                    .child(self.preview.map.clone()),
                            )
                            .child(parent.copy_button(
                                CopyAction::Map,
                                self.preview.map.clone(),
                                cx,
                            )),
                    )
                })
        })
    }
}

fn generator_progress(status: &GeneratorStatus) -> Option<String> {
    match status {
        GeneratorStatus::Downloading {
            version,
            downloaded_bytes,
            total_bytes,
        } => {
            let label = t_args(
                "replays.detail.downloadingGenerator",
                &[("version", version)],
            );
            Some(total_bytes.filter(|bytes| *bytes > 0).map_or_else(
                || label.clone(),
                |total| {
                    let mb = 1024. * 1024.;
                    format!(
                        "{label} ({:.1}/{:.1} MB)",
                        f64::from(*downloaded_bytes) / mb,
                        f64::from(total) / mb
                    )
                },
            ))
        }
        GeneratorStatus::Generating { detail, .. } if !detail.trim().is_empty() => {
            Some(detail.clone())
        }
        GeneratorStatus::Preparing
        | GeneratorStatus::ResolvingVersion
        | GeneratorStatus::Generating { .. } => Some(t("lobby.details.generatingMap")),
        _ => None,
    }
}

/// The tags typed into the notes, as `parseTagInput`: comma separated, inner
/// spaces collapsed, each cut to the tag length limit, repeats dropped
/// whatever their case.
fn parse_tags(value: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for raw in value.split(',') {
        let tag: String = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(REPLAY_TAG_CHARACTER_LIMIT)
            .collect::<String>()
            .trim()
            .to_owned();
        if !tag.is_empty()
            && !tags
                .iter()
                .any(|known| known.to_lowercase() == tag.to_lowercase())
        {
            tags.push(tag);
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::{generator_progress, parse_tags, t_args, GeneratorStatus};

    #[test]
    fn replay_generator_progress_uses_size_and_activity_when_available() {
        let download = |total_bytes| GeneratorStatus::Downloading {
            version: "1.2".into(),
            downloaded_bytes: 1024 * 1024,
            total_bytes,
        };
        let label = t_args("replays.detail.downloadingGenerator", &[("version", "1.2")]);
        assert_eq!(generator_progress(&download(None)), Some(label.clone()));
        assert_eq!(
            generator_progress(&download(Some(4 * 1024 * 1024))),
            Some(format!("{label} (1.0/4.0 MB)"))
        );
        assert_eq!(
            generator_progress(&GeneratorStatus::Generating {
                version: "1.2".into(),
                detail: "Placing resources".into(),
            }),
            Some("Placing resources".into())
        );
        assert_eq!(generator_progress(&GeneratorStatus::Idle), None);
    }

    #[::core::prelude::v1::test]
    fn tag_input_is_tidied_and_deduplicated() {
        assert_eq!(
            parse_tags(" Lots   finals, casts,, lots finals ,Builds"),
            vec!["Lots finals", "casts", "Builds"]
        );
        assert_eq!(parse_tags(&"x".repeat(40))[0].chars().count(), 32);
    }
}
