//! What the client is doing between Watch and Forged Alliance appearing: a
//! port of `ui/src/features/replays/ReplayStartDialog.tsx`, the same overlay
//! the Play tab shows for a join.
//!
//! The replay port reports no steps, only what is being fetched and, for a
//! measured step, how far along it is. Hide takes the overlay away and leaves
//! the launch running; Cancel stops it. A failure is shown only when this
//! dialog is why the player is waiting.

use faf_domain::state::replays::{ReplayLaunch, ReplayPreparation, ReplayStatus};
use faf_domain::state::settings::GamePreferencesPatch;
use faf_domain::state::{ReplayCommand, SettingsCommand};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens};
use crate::views::leaderboard::format::plain_error;
use crate::views::play::maps::{MapIndex, PreviewCache};

/// Which replay is starting, as `replayLaunchContext` finds it.
#[derive(Debug, Clone, PartialEq)]
struct LaunchContext {
    name: String,
    map: Option<String>,
    detail: Option<String>,
}

pub struct ReplayStartDialog {
    core: Entity<Core>,
    status: ReplayStatus,
    preparing: Option<ReplayPreparation>,
    /// `settings.game.show_replay_progress`; off, the status bar narrates alone.
    enabled: bool,
    hidden: bool,
    /// A launch this dialog showed; a failure is reported only after one.
    announced: bool,
    /// The launch a failure ended, so the head still names it.
    last_launch: Option<ReplayLaunch>,
    context: Option<LaunchContext>,
    maps: MapIndex,
    maps_dirty: bool,
    art: PreviewCache,
    _subscription: Subscription,
}

impl ReplayStartDialog {
    pub fn new(core: Entity<Core>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&core, |this, _, event: &StateChanged, cx| {
            if event.touches(Slice::Maps) {
                this.maps_dirty = true;
            }
            // While hidden, only `Replays` or `Settings` can make the dialog visible.
            if !this.is_visible()
                && !event.touches(Slice::Replays)
                && !event.touches(Slice::Settings)
            {
                return;
            }
            if event.touches(Slice::Replays)
                || event.touches(Slice::Settings)
                || event.touches(Slice::Maps)
                || event.touches(Slice::Lobby)
            {
                this.refresh(cx);
            }
        });
        let mut dialog = Self {
            core,
            status: ReplayStatus::Idle,
            preparing: None,
            enabled: true,
            hidden: false,
            announced: false,
            last_launch: None,
            context: None,
            maps: MapIndex::default(),
            maps_dirty: true,
            art: PreviewCache::default(),
            _subscription: subscription,
        };
        dialog.refresh(cx);
        dialog
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let was_visible = self.is_visible();
        let (status, preparing, enabled) = self.core.read(cx).read(|state| {
            (
                state.replays.status.clone(),
                state.replays.preparing.clone(),
                state.settings.game.show_replay_progress,
            )
        });
        let unchanged =
            status == self.status && preparing == self.preparing && enabled == self.enabled;
        match &status {
            ReplayStatus::Connecting { launch } => {
                if !matches!(self.status, ReplayStatus::Connecting { .. }) {
                    self.hidden = false;
                }
                self.announced = true;
                self.last_launch = Some(launch.clone());
            }
            ReplayStatus::Failed { .. } => {}
            _ => self.announced = false,
        }
        self.status = status;
        self.preparing = preparing;
        self.enabled = enabled;
        let now_visible = self.is_visible();
        if !was_visible && !now_visible {
            return;
        }
        if now_visible {
            let next_context = self.last_launch.as_ref().and_then(|launch| {
                let maps = &mut self.maps;
                let maps_dirty = &mut self.maps_dirty;
                self.core.read(cx).read(|state| {
                    if *maps_dirty {
                        maps.refresh(&state.maps.vault);
                        *maps_dirty = false;
                    }
                    context_of(launch, state, |map| maps.display_name(map).to_owned())
                })
            });
            if unchanged && next_context == self.context && was_visible {
                return;
            }
            self.context = next_context;
        }
        cx.notify();
    }

    fn failed(&self) -> Option<&str> {
        match &self.status {
            ReplayStatus::Failed { reason } if self.announced => Some(reason),
            _ => None,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.enabled
            && !self.hidden
            && (matches!(self.status, ReplayStatus::Connecting { .. }) || self.failed().is_some())
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.announced = false;
        self.hidden = true;
        cx.notify();
    }

    /// Escape hides the overlay; a launch keeps running.
    pub fn handle_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.is_visible() {
            return false;
        }
        self.close(cx);
        true
    }

    pub fn render_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.is_visible() {
            return None;
        }
        let colors = tokens(cx).clone();
        let failed = self.failed().map(str::to_owned);
        let percent = self
            .preparing
            .as_ref()
            .and_then(|step| step.progress)
            .map(|percent| percent.min(100));
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 32.).clamp(320., 480.);

        let thumb = self
            .context
            .as_ref()
            .and_then(|context| context.map.clone())
            .map(|map| {
                let image = self.art.image(&self.core, &self.maps, &map, false, cx);
                div()
                    .flex_none()
                    .size(px(52.))
                    .bg(colors.color("picture-backdrop"))
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("sm"))
                    .overflow_hidden()
                    .child(image)
            });
        let title = t(if failed.is_some() {
            "replays.starting.failedTitle"
        } else {
            "replays.starting.title"
        });
        let head = div()
            .flex()
            .items_center()
            .gap(colors.space(3))
            .px(colors.space(4))
            .py(colors.space(3))
            .bg(colors.surface_raised)
            .border_b_1()
            .border_color(colors.border)
            .child(match thumb {
                Some(thumb) => thumb.into_any_element(),
                None => div()
                    .flex_none()
                    .text_color(if failed.is_some() {
                        colors.color("error-text")
                    } else {
                        colors.muted
                    })
                    .child(icon(if failed.is_some() { "alert" } else { "replays" }).size(px(20.)))
                    .into_any_element(),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("replay-starting-heading")
                            .role(Role::Heading)
                            .aria_level(2)
                            .aria_label(title.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title.clone()),
                    )
                    .when_some(self.context.clone(), |column, context| {
                        column
                            .child(div().truncate().child(context.name))
                            .when_some(context.detail, |column, detail| {
                                column.child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(colors.muted)
                                        .child(detail),
                                )
                            })
                    }),
            );

        let phase = self
            .preparing
            .as_ref()
            .map(|step| step.detail.clone())
            .filter(|detail| !detail.is_empty());
        let fill = match percent {
            Some(percent) => div()
                .h_full()
                .w(relative(f32::from(percent) / 100.))
                .bg(colors.accent),
            // No measure: a short faint bar says "running" without claiming
            // to know how far along it is.
            None => div()
                .h_full()
                .w(relative(0.3))
                .bg(colors.accent.opacity(0.6)),
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .p(colors.space(4))
            .when(failed.is_none(), |body| {
                body.child(
                    div()
                        .id("replay-starting-status")
                        .role(Role::Status)
                        .aria_label(crate::i18n::label("replays.starting.detail"))
                        .flex()
                        .justify_between()
                        .gap(colors.space(2))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(crate::i18n::label("replays.starting.detail"))
                        .when_some(percent, |row, percent| row.child(format!("{percent}%"))),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(colors.surface_raised)
                        .overflow_hidden()
                        .child(fill),
                )
                .when_some(phase, |body, phase| {
                    body.child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .font_family(colors.mono_font_family.clone())
                            .text_color(colors.muted)
                            .child(phase),
                    )
                })
            })
            .when_some(failed.clone(), |body, reason| {
                // Plainly, with the launcher's own words on hover.
                let plain = plain_error(&reason);
                body.child(
                    div()
                        .id("replay-starting-error")
                        .role(Role::Alert)
                        .aria_label(plain.clone())
                        .p(colors.space(2))
                        .rounded(colors.radius("md"))
                        .border_1()
                        .border_color(colors.error.opacity(0.5))
                        .text_size(px(12.))
                        .text_color(colors.color("error-text"))
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(reason.clone())
                                .build(window, cx)
                        })
                        .child(plain),
                )
            });

        let footer = div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .px(colors.space(4))
            .pb(colors.space(4))
            .child(div().flex_1().when(failed.is_none(), |start| {
                start.child(
                    crate::controls::button("replay-starting-dont-show")
                        .ghost()
                        .small()
                        .h(px(32.))
                        .label(crate::i18n::label("replays.starting.dontShowAgain"))
                        .tooltip(crate::i18n::label("replays.starting.dontShowAgainHint"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.read(cx).dispatch(SettingsCommand::PatchGame {
                                patch: Box::new(GamePreferencesPatch {
                                    show_replay_progress: Some(false),
                                    ..Default::default()
                                }),
                            });
                            this.close(cx);
                        })),
                )
            }))
            .map(|footer| {
                if failed.is_some() {
                    footer.child(
                        crate::controls::button("replay-starting-close")
                            .primary()
                            .small()
                            .h(px(32.))
                            .label(crate::i18n::label("replays.starting.close"))
                            .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    )
                } else {
                    footer
                        .child(
                            crate::controls::button("replay-starting-cancel")
                                .small()
                                .h(px(32.))
                                .label(crate::i18n::label("replays.starting.cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.read(cx).dispatch(ReplayCommand::CancelWatch);
                                    this.close(cx);
                                })),
                        )
                        .child(
                            crate::controls::button("replay-starting-hide")
                                .primary()
                                .small()
                                .h(px(32.))
                                .label(crate::i18n::label("replays.starting.hide"))
                                .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                        )
                }
            });

        Some(
            div()
                .id("replay-starting-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.color("picture-backdrop").opacity(0.55))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("replay-starting")
                        .role(Role::Dialog)
                        .aria_label(title)
                        .w(px(width))
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .bg(colors.surface)
                        .border_1()
                        .border_color(colors.border_strong)
                        .rounded(colors.radius("lg"))
                        .shadow(colors.popover_shadow())
                        .child(head)
                        .child(body)
                        .child(footer),
                )
                .into_any_element(),
        )
    }
}

/// Names the replay from the lists that know it: its title (or file name),
/// its map, and a line with the id, map name and "Live".
fn context_of(
    launch: &ReplayLaunch,
    state: &faf_domain::state::AppState,
    map_name: impl Fn(&str) -> String,
) -> Option<LaunchContext> {
    let replays = &state.replays;
    let (uid, title, map, live) = match launch {
        ReplayLaunch::Vault { uid } => {
            let found = replays
                .vault
                .iter()
                .chain(&replays.recent_matchmaker)
                .find(|replay| replay.uid == *uid);
            (
                Some(*uid),
                found.map(|replay| replay.title.clone()),
                found.map(|replay| replay.map.clone()),
                false,
            )
        }
        ReplayLaunch::Live { target } => {
            let game = state
                .lobby
                .live_games
                .iter()
                .find(|game| game.id == target.uid);
            (
                Some(target.uid),
                game.map(|game| game.title.clone()),
                Some(target.map.clone()),
                true,
            )
        }
        ReplayLaunch::File { path } => {
            let found = replays.local.iter().find(|replay| &replay.path == path);
            let title = found.map(|replay| {
                if replay.title.is_empty() {
                    replay.file_name.clone()
                } else {
                    replay.title.clone()
                }
            });
            (
                found.and_then(|replay| replay.uid),
                title,
                found.map(|replay| replay.map.clone()),
                false,
            )
        }
    };
    let title = title.filter(|title| !title.is_empty());
    let map = map.filter(|map| !map.is_empty());
    let name = match (&title, uid) {
        (Some(title), _) => title.clone(),
        (None, Some(uid)) => t_args("replays.starting.unnamed", &[("uid", &uid.to_string())]),
        (None, None) => return None,
    };
    let mut detail = Vec::new();
    if let (Some(uid), Some(_)) = (uid, &title) {
        detail.push(format!("#{uid}"));
    }
    if let Some(map) = &map {
        detail.push(map_name(map));
    }
    if live {
        detail.push(t("replays.source.live"));
    }
    Some(LaunchContext {
        name,
        map,
        detail: (!detail.is_empty()).then(|| detail.join(" \u{b7} ")),
    })
}
