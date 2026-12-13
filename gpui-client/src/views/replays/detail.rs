use std::time::Duration;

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
    let title = if item.title().is_empty() {
        item.uid().map_or_else(
            || t("common.notAvailable"),
            |uid| t_args("replays.starting.unnamed", &[("uid", &uid.to_string())]),
        )
    } else {
        item.title().to_owned()
    };
    let view = cx.new(|cx| {
        let mut detail = ReplayDetail::new(core, watched, item, window, cx);
        detail.confirming_delete = confirming_delete;
        detail
    });
    window.open_dialog(cx, move |dialog, window, _| {
        let width = (f32::from(window.viewport_size().width) - 32.).clamp(280., 780.);
        dialog
            .title(title.clone())
            .width(px(width))
            .footer(
                vault::button("close-replay-detail", "common.close")
                    .on_click(move |_, window, cx| window.close_dialog(cx)),
            )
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
        let resolving = core
            .read(cx)
            .read(|state| item.preview_data(state, &maps).resolving);
        if resolving {
            if let Some(uid) = item.uid() {
                core.read(cx)
                    .dispatch(ReplayCommand::ResolveMaps { uids: vec![uid] });
            }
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
                if [
                    Slice::Maps,
                    Slice::Replays,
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
                    .text_size(crate::text_scale::body())
                    .aria_label(crate::i18n::label("replays.notes.comment")),
                cx,
            ))
            .child(vault::field(
                "replays.notes.tags",
                Input::new(&self.tags)
                    .small()
                    .min_h(px(32.))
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
            return vec![vault::button("replay-watch", "replays.live.watch")
                .accessibility_label(t_args("replays.live.watchTitle", &[("title", &game.title)]))
                .primary()
                .disabled(busy)
                .on_click(cx.listener(|this, _, window, cx| this.watch(window, cx)))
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

    fn copy_button(&self, action: CopyAction, value: String, cx: &mut Context<Self>) -> Button {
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
            format!("{label}\\n{value}")
        } else {
            label.clone()
        };
        crate::controls::button(("replay-copy", action as usize))
            .small()
            .ghost()
            .icon(
                crate::theme::icon(if copied {
                    "check"
                } else if action == CopyAction::Link {
                    "external"
                } else {
                    "copy"
                })
                .size(px(15.)),
            )
            .accessibility_label(label)
            .tooltip(hint)
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                let index = action as usize;
                view.copied[index] = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let _ = view.update(cx, |view, cx| {
                        view.copied[index] = None;
                        cx.notify();
                    });
                }));
                cx.notify();
            }))
    }

    fn identity_bar(&self, uid: i32, offline: bool, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(tokens(cx).space(1))
            .child(if uid > 0 {
                format!("#{uid}")
            } else {
                t("replays.local.noReplayId")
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
            .gap(colors.space(2))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child(preview.label.clone()),
            )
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
            let button = vault::button("replay-generate-map", "lobby.details.generateMap")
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
                vault::button("replay-download-map", "lobby.details.downloadMap")
                    .on_click(cx.listener(move |view, _, _, cx| view.send(command.clone(), cx))),
            );
        }
        row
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

    fn actions(
        &self,
        busy: bool,
        download: &ReplayDownloadStatus,
        offline: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut buttons = vec![vault::button(
            "replay-watch",
            if self.item.watchable() {
                "replays.detail.watch"
            } else if matches!(self.item, ReplayItem::Online(_)) {
                "replays.detail.notUploaded"
            } else {
                "replays.detail.watch"
            },
        )
        .primary()
        .disabled(busy || !self.item.watchable())
        .on_click(cx.listener(|this, _, window, cx| this.watch(window, cx)))
        .into_any_element()];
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
                    buttons.push(div().self_center().child(label).into_any_element());
                    buttons.push(
                        vault::button("cancel-replay-download", "common.cancel")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(ReplayCommand::CancelDownload { uid }, cx);
                            }))
                            .into_any_element(),
                    );
                }
                ReplayDownloadStatus::Downloaded {
                    uid: downloaded, ..
                } if *downloaded == uid => {
                    buttons.push(
                        vault::button("download-replay", "replays.detail.downloaded")
                            .disabled(true)
                            .into_any_element(),
                    );
                }
                _ => buttons.push(
                    vault::button("download-replay", "replays.detail.downloadShort")
                        .tooltip(crate::i18n::label("replays.detail.downloadReplay"))
                        .accessibility_label(crate::i18n::label("replays.detail.downloadReplay"))
                        .disabled(!replay.replay_available)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send(ReplayCommand::DownloadVault { uid }, cx)
                        }))
                        .into_any_element(),
                ),
            }
            if !offline && uid > 0 {
                buttons.push(
                    vault::button("replay-reviews", "replays.detail.rateReplay")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            vault::reviews::open(
                                &this.core,
                                ReviewTarget {
                                    kind: ReviewKind::Game,
                                    id: uid,
                                    name: this.item.title().to_owned(),
                                },
                                window,
                                cx,
                            );
                        }))
                        .into_any_element(),
                );
            }
        }
        let marked = self.watched.read(cx).contains(&self.item);
        buttons.push(
            vault::button("toggle-replay-watched", watched::label(marked))
                .selected(marked)
                .accessibility_label(watched::aria(marked, self.item.title()))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.watched
                        .update(cx, |marks, cx| marks.set(&view.item, !marked, cx));
                }))
                .into_any_element(),
        );
        // The shortest path from "that game went badly" to a request someone
        // can answer: Training reads the replay back out of state.
        buttons.push(
            vault::button("replay-request-review", "replays.detail.requestReviewShort")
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
                }))
                .into_any_element(),
        );
        if self.item.path().is_some() {
            buttons.push(
                vault::button("reveal-local-replay", "replays.detail.showInExplorer")
                    .on_click(cx.listener(|view, _, _, cx| {
                        if let Some(path) = view.item.path() {
                            cx.reveal_path(Path::new(path));
                        }
                    }))
                    .into_any_element(),
            );
            buttons.push(
                vault::button("replay-delete", "replays.local.delete")
                    .accessibility_label(t_args(
                        "replays.local.deleteAria",
                        &[("name", self.item.title())],
                    ))
                    .danger()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirming_delete = true;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        buttons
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

    fn teams(
        &self,
        online: Option<&VaultReplay>,
        local: Option<&LocalReplay>,
        offline: bool,
        cx: &App,
    ) -> Div {
        let colors = tokens(cx);
        let live = matches!(self.item, ReplayItem::Live(_));
        let teams = roster::lineup(&self.item, online, local);
        let (team_count, player_count) = roster::counts(&teams);
        let heading = if player_count == 0 {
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
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
            .child(if teams.is_empty() {
                div().text_color(colors.muted).child(t(if live {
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
            })
    }
}

impl Render for ReplayDetail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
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
        ) = self.core.read(cx).read(|state| {
            let data = &state.replays;
            let lookup = data.online_lookups.get(&uid).cloned();
            let online = lookup.as_ref().and_then(|answer| match answer {
                OnlineLookup::Found(replay) => Some((**replay).clone()),
                _ => None,
            });
            let sim_mods = match &self.item {
                ReplayItem::Local(replay) => replay.sim_mods.clone(),
                ReplayItem::Live(game) => game.sim_mods.values().cloned().collect(),
                ReplayItem::Online(_) => data
                    .replay_details
                    .get(&key)
                    .map(|detail| detail.sim_mods.clone())
                    .unwrap_or_default(),
            };
            (
                self.item.preview_data(state, &self.maps),
                matches!(data.status, ReplayStatus::Connecting { .. }),
                data.download_status.clone(),
                data.live_tracking.clone(),
                online,
                (uid > 0 && matches!(self.item, ReplayItem::Online(_)))
                    .then(|| {
                        data.local
                            .iter()
                            .find(|file| file.uid == Some(uid))
                            .cloned()
                    })
                    .flatten(),
                sim_mods,
                state.auth.mode == AuthMode::Offline,
                lookup,
                state.map_generator.status.clone(),
            )
        });
        let live = matches!(self.item, ReplayItem::Live(_));
        let wait = if let ReplayItem::Live(game) = &self.item {
            live::delay(game)
        } else {
            0
        };
        let actions = if live {
            self.live_actions(tracking.as_ref(), wait, busy, cx)
        } else {
            self.actions(busy, &download, offline, cx)
        };
        let unknown = || Some(t("replays.detail.unknown"));
        let mut fields = Vec::new();
        if let ReplayItem::Live(game) = &self.item {
            fields.push((
                "replays.column.started",
                game.launched_at
                    .filter(|time| *time > 0)
                    .map(|time| crate::datetime::short_date_time(time.into()))
                    .or_else(|| Some(t("replays.live.startUnavailable"))),
            ));
        } else {
            // Date over time, and both durations, as `ReplayDetailFacts`: the
            // real and the game time are routinely minutes apart.
            let started = self.item.timestamp();
            fields.push((
                "replays.detail.date",
                started.map(crate::datetime::short_date).or_else(unknown),
            ));
            fields.push((
                "replays.detail.time",
                started.map(crate::datetime::time).or_else(unknown),
            ));
            let (real, game) = match &self.item {
                ReplayItem::Online(replay) => {
                    (replay.duration_seconds, replay.game_duration_seconds)
                }
                ReplayItem::Local(replay) => (replay.duration_seconds, None),
                ReplayItem::Live(_) => (None, None),
            };
            fields.push((
                "replays.detail.realTime",
                real.map(duration_text).or_else(unknown),
            ));
            if matches!(self.item, ReplayItem::Online(_)) {
                fields.push((
                    "replays.detail.gameTime",
                    game.map(duration_text).or_else(unknown),
                ));
            }
        }
        fields.push((
            "replays.detail.players",
            Some(self.item.player_count().to_string()),
        ));
        fields.push((
            "replays.detail.avgRating",
            Some(
                self.item
                    .rating()
                    .map_or_else(|| t("replays.detail.unrated"), |rating| rating.to_string()),
            ),
        ));
        if live {
            fields.push((
                "replays.live.runningFor",
                self.item.length().map(duration_text),
            ));
        }
        fields.push((
            "replays.detail.featuredMod",
            (!self.item.mod_name().is_empty())
                .then(|| live::mod_label(self.item.mod_name()))
                .or_else(unknown),
        ));
        if let ReplayItem::Online(replay) = &self.item {
            fields.push((
                "replays.detail.quality",
                replay
                    .quality
                    .map(|quality| format!("{quality}%"))
                    .or_else(unknown),
            ));
            // No score, no stars: the word says nobody has rated it yet, and
            // Rate replay below stays the way in.
            fields.push((
                "maps.vault.communityRating",
                Some(replay.reviews_average.map_or_else(
                    || t("replays.detail.notReviewed"),
                    |average| match replay.reviews_count.filter(|count| *count > 0) {
                        Some(count) => format!("{average:.1} \u{b7} {count}"),
                        None => format!("{average:.1}"),
                    },
                )),
            ));
        }
        if let ReplayItem::Live(game) = &self.item {
            fields.extend([
                ("replays.column.host", Some(game.host.clone())),
                (
                    "replays.live.gameType",
                    Some(live::game_type_label(&game.game_type)),
                ),
                (
                    "replays.live.gameSize",
                    Some(crate::i18n::t_count(
                        "replays.live.slots",
                        game.max_players.into(),
                    )),
                ),
            ]);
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
            fields.push(("lobby.details.visibility", Some(visibility)));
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
                fields.push(("lobby.details.ratingRange", Some(range)));
            }
        }
        let metadata = div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(colors.space(3))
            .children(fields.into_iter().map(|(label, value)| {
                div()
                    .flex()
                    .flex_col()
                    .w(px(106.))
                    .min_w_0()
                    .gap(colors.space(1))
                    .child(
                        div()
                            .text_color(colors.muted)
                            .text_size(px(11.))
                            .child(t(label)),
                    )
                    .child(
                        div().id(SharedString::from(format!("replay-fact-{label}")))
                            .truncate()
                            .when(label == "maps.vault.communityRating"
                                && matches!(&self.item, ReplayItem::Online(replay) if replay.reviews_average.is_none()), |cell| {
                                cell.role(Role::Label).aria_value(crate::i18n::label("replays.detail.noRatingYet"))
                                    .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t("replays.detail.noRatingYet")).build(window, cx))
                            })
                            .child(value.unwrap_or_else(|| t("common.notAvailable"))),
                    )
            }));
        let image = preview.image(&mut self.art, &self.core, &self.maps, true, cx);
        let preview_label = t_args("maps.preview.enlarge", &[("name", &preview.label)]);
        let to_enlarge = preview.clone();
        let layout = div()
            .flex()
            .flex_wrap()
            .gap(colors.space(3))
            .child(
                div().id("replay-map-enlarge")
                    .size(px(164.))
                    .flex_none()
                    .overflow_hidden()
                    .rounded(colors.radius("md"))
                    .role(Role::Button)
                    .aria_label(preview_label.clone())
                    .tab_index(0)
                    .cursor_pointer()
                    .focus_visible(|style| style.border_1().border_color(colors.accent))
                    .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(preview_label.clone()).build(window, cx))
                    .on_click(cx.listener(move |view, _, window, cx| view.enlarge_map(to_enlarge.clone(), window, cx)))
                    .on_a11y_action(AccessibleAction::Click, {
                        let weak = cx.weak_entity();
                        let preview = preview.clone();
                        move |_, window, cx| {
                            let _ = weak.update(cx, |view, cx| view.enlarge_map(preview.clone(), window, cx));
                        }
                    })
                    .on_key_down(cx.listener({
                        let preview = preview.clone();
                        move |view, event: &KeyDownEvent, window, cx| {
                            if !event.keystroke.modifiers.modified() && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                view.enlarge_map(preview.clone(), window, cx);
                                cx.stop_propagation();
                            }
                        }
                    }))
                    .child(image),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(190.))
                    .gap(colors.space(3))
                    .child(self.identity_bar(uid, offline, cx))
                    .child(self.map_bar(&preview, &generator, cx))
                    .when(matches!(&self.item, ReplayItem::Online(replay) if !replay.replay_available), |node| {
                        node.child(div().text_size(px(12.)).text_color(colors.warn).child(crate::i18n::label("replays.detail.processing")))
                    })
                    .child(metadata),
            );
        let download_error = match download {
            ReplayDownloadStatus::Failed {
                uid: failed,
                reason,
            } if failed == uid => Some(t_args(
                "replays.detail.downloadFailed",
                &[("error", &reason)],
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
        div()
            .id("replay-detail-scroll")
            .max_h(px(
                (f32::from(window.viewport_size().height) - 180.).max(144.)
            ))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .pr(colors.space(1))
            .child(layout)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .children(actions),
            )
            .children(download_error.map(|error| div().text_color(colors.error).child(error)))
            .when(self.confirming_delete, |node| {
                node.child(self.delete_prompt(cx))
            })
            .when(wait > 0, |node| {
                node.child(
                    div()
                        .text_color(colors.muted)
                        .child(crate::i18n::label("replays.live.delayHint")),
                )
            })
            .when_some(result_note, |node, note| {
                // The icon sits in the line, so a reason that wraps keeps it.
                node.child(
                    div()
                        .id("replay-result-reason")
                        .role(Role::Note)
                        .aria_label(note.clone())
                        .flex()
                        .items_start()
                        .gap(colors.space(2))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(
                            div()
                                .flex_none()
                                .pt(px(1.))
                                .child(crate::theme::icon("info").size(px(14.))),
                        )
                        .child(div().flex_1().min_w_0().child(note)),
                )
            })
            .child(self.teams(online.as_ref(), local.as_ref(), offline, cx))
            .when(!sim_mods.is_empty(), |node| {
                node.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(colors.space(1))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::i18n::label("replays.detail.simMods")),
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
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .when(has_result, |node| {
                        node.child(
                            vault::button(
                                "replay-results-toggle",
                                if self.show_result {
                                    "replays.detail.hideResults"
                                } else {
                                    "replays.detail.gameResult"
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_result = !this.show_result;
                                cx.notify();
                            })),
                        )
                    })
                    .when(!live && (uid > 0 || self.item.path().is_some()), |node| {
                        node.child(
                            vault::button("replay-notes-toggle", "replays.notes.open").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.show_notes = !this.show_notes;
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .when(!live && self.item.watchable(), |node| {
                        let online_for_insights = online.clone();
                        node.child(
                            vault::button(
                                "replay-details-toggle",
                                "replays.detail.loadDetailsShort",
                            )
                            .tooltip(crate::i18n::label("replays.insights.openHint"))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.open_insights(online_for_insights.as_ref(), window, cx);
                                },
                            )),
                        )
                    }),
            )
            .when(self.show_notes, |node| node.child(self.notes(cx)))
    }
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
