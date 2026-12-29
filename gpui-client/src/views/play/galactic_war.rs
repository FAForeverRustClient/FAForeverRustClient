//! Native Galactic War view inside the Play tab: client install/launch dial
//! with territory ring, cycle statistics, faction standings, and explainer.

mod model;
pub(in crate::views::play) use model::faction_emblem_svg;

use gpui_kit::component::scroll::ScrollableElement;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use faf_domain::state::{
    GalacticWarCommand, GalacticWarFaction, GalacticWarState, GalacticWarStatus,
    PlayerFactionStatus, StatisticsStatus,
};
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args, t_count};
use crate::theme::{icon, tokens};

use super::coop::model::plain_error;
use model::{
    by_share, cycle_age_in_days, faction_color_token, faction_number, galactic_war_faction_label,
    megabytes, now_unix_seconds, online_commanders, planets_total, ring_segments, sky, star_fade,
    RingSegment, Star, NEBULA, NO_VALUE, SKY_HEIGHT, SKY_WIDTH, UNKNOWN_FACTION,
};

const POLL_INTERVAL: Duration = Duration::from_secs(60);
const STACK_AT: f32 = 1100.;
const RING_DIAMETER: f32 = 230.;
const RING_RADIUS: f32 = 90.;
const RING_STROKE: f32 = 10.4;
/// What a side column keeps free for its scrollbar (`scrollbar-gutter`).
const SCROLLBAR_ROOM: f32 = 12.;
/// The dial's row, with room around the dashed ring outside the territory one
/// (`--gw-hero-height`).
const HERO_HEIGHT: f32 = 288.;
const OUTER_RING: f32 = 252.;
const RING_GAP_RADIANS: f32 = 0.045;

const LINKS: [(&str, &str); 2] = [
    (
        "lobby.galacticWar.link.site",
        "https://galactic-war.spidarna.com",
    ),
    (
        "lobby.galacticWar.link.forum",
        "https://forum.faforever.com",
    ),
];

const HOW_IT_WORKS: [(&str, &str); 4] = [
    (
        "lobby.galacticWar.how.galaxy.title",
        "lobby.galacticWar.how.galaxy.body",
    ),
    (
        "lobby.galacticWar.how.avatar.title",
        "lobby.galacticWar.how.avatar.body",
    ),
    (
        "lobby.galacticWar.how.battles.title",
        "lobby.galacticWar.how.battles.body",
    ),
    (
        "lobby.galacticWar.how.client.title",
        "lobby.galacticWar.how.client.body",
    ),
];

pub(super) struct GalacticWarView {
    core: Entity<Core>,
    visible: bool,
    dirty: bool,
    state: GalacticWarState,
    player_name: Option<String>,
    _subscription: Subscription,
    _poll_task: Task<()>,
}

impl GalacticWarView {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscription =
            cx.subscribe_in(&core, window, |this, _, event: &StateChanged, _, cx| {
                this.refresh(event, cx);
            });
        let poll_task = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL_INTERVAL).await;
            let keep_going = this.update(cx, |this, cx| {
                if this.visible {
                    this.core
                        .read(cx)
                        .dispatch(GalacticWarCommand::RefreshStatistics);
                }
            });
            if keep_going.is_err() {
                break;
            }
        });
        let mut view = Self {
            core,
            visible: true,
            dirty: false,
            state: GalacticWarState::default(),
            player_name: None,
            _subscription: subscription,
            _poll_task: poll_task,
        };
        view.send(GalacticWarCommand::Refresh, cx);
        view.refresh(&StateChanged([Slice::All].into()), cx);
        view
    }

    pub(super) fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if visible {
            if self.dirty {
                self.dirty = false;
                self.refresh(&StateChanged([Slice::GalacticWar, Slice::Auth].into()), cx);
            }
            self.send(GalacticWarCommand::Refresh, cx);
        }
    }

    fn send(&self, command: GalacticWarCommand, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    fn refresh(&mut self, event: &StateChanged, cx: &mut Context<Self>) {
        let gw = event.touches(Slice::GalacticWar);
        let auth = event.touches(Slice::Auth);
        if !(gw || auth) {
            return;
        }
        if !self.visible {
            self.dirty = true;
            return;
        }
        self.core.read(cx).read(|state| {
            if gw {
                self.state = state.galactic_war.clone();
            }
            if auth {
                self.player_name = state.auth.player.as_ref().map(|p| p.name.clone());
            }
        });
        cx.notify();
    }

    fn action_label(&self) -> String {
        match &self.state.status {
            GalacticWarStatus::Running => t("lobby.galacticWar.action.running"),
            GalacticWarStatus::Downloading {
                downloaded_bytes, ..
            } => t_args(
                "lobby.galacticWar.action.downloading",
                &[("received", &megabytes(*downloaded_bytes).to_string())],
            ),
            GalacticWarStatus::Installing { .. } => t("lobby.galacticWar.action.unpacking"),
            GalacticWarStatus::CheckingVersion => t("lobby.galacticWar.action.checking"),
            _ if self.state.is_busy() => t("lobby.galacticWar.action.working"),
            _ if !self.state.is_installed() => t("lobby.galacticWar.action.install"),
            _ if self.state.update_available() || self.state.below_minimum => {
                t("lobby.galacticWar.action.update")
            }
            _ => t("lobby.galacticWar.action.launch"),
        }
    }

    fn own_faction(
        &self,
    ) -> (
        Option<u8>,
        Option<&faf_domain::state::GalacticWarPlayerFaction>,
    ) {
        let own = match &self.state.player_faction {
            PlayerFactionStatus::Loaded { faction } => faction.as_ref(),
            _ => None,
        };
        let number = own
            .map(|f| faction_number(&f.name))
            .filter(|&n| n != UNKNOWN_FACTION);
        (number, own)
    }

    fn render_info_column(
        &self,
        theme_color: Option<Hsla>,
        stacked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let target = self.state.install_target().unwrap_or("");
        let required = self
            .state
            .versions
            .as_ref()
            .map(|v| v.required_version.as_str())
            .filter(|v| !v.is_empty());
        let client_facts = [
            (
                t("lobby.galacticWar.client.installed"),
                self.state
                    .installed_version
                    .as_deref()
                    .unwrap_or(NO_VALUE)
                    .to_owned(),
                self.state.installed_version.is_none(),
            ),
            (
                t("lobby.galacticWar.client.available"),
                if target.is_empty() {
                    NO_VALUE.to_owned()
                } else {
                    target.to_owned()
                },
                target.is_empty(),
            ),
            (
                t("lobby.galacticWar.client.minimum"),
                required.unwrap_or(NO_VALUE).to_owned(),
                required.is_none(),
            ),
        ];

        let failure_reason = match &self.state.status {
            GalacticWarStatus::Failed { reason } => Some(reason.clone()),
            _ => None,
        };
        let panel_bg = colors.surface.opacity(0.86);

        div()
            .id("gw-info-column")
            .when(!stacked, |column| column.flex_1())
            .flex()
            .flex_col()
            .min_h_0()
            .min_w(px(230.))
            .overflow_hidden()
            .bg(panel_bg)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(column_header(
                t("lobby.galacticWar.client.title"),
                self.state
                    .installed_version
                    .is_none()
                    .then(|| t("lobby.galacticWar.notInstalled")),
                theme_color,
                cx,
            ))
            .child(
                div()
                    .flex()
                    .border_b_1()
                    .border_color(colors.border)
                    .py(px(14.))
                    .px(colors.space(4))
                    .children(client_facts.into_iter().enumerate().map(
                        |(index, (label, value, unknown))| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .pr(colors.space(3))
                                .when(index > 0, |node| {
                                    node.pl(colors.space(3))
                                        .border_l_1()
                                        .border_color(colors.border)
                                })
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.subtle)
                                        .truncate()
                                        .child(label.to_uppercase()),
                                )
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(if unknown {
                                            FontWeight::MEDIUM
                                        } else {
                                            FontWeight::SEMIBOLD
                                        })
                                        .text_color(if unknown {
                                            colors.muted
                                        } else {
                                            colors.text
                                        })
                                        .truncate()
                                        .child(value),
                                )
                        },
                    )),
            )
            .child(crate::scrollbars::panel(
                div()
                    .id("gw-info-scroll")
                    .when(!stacked, |body| body.flex_1().min_h_0().overflow_y_scroll())
                    .p(colors.space(4))
                    .pr(colors.space(4) + px(SCROLLBAR_ROOM))
                    .flex()
                    .flex_col()
                    .gap(colors.space(4))
                    .when(self.state.below_minimum, |node| {
                        node.child(
                            div()
                                .id("gw-below-minimum")
                                .role(Role::Alert)
                                .aria_label(crate::i18n::label("lobby.galacticWar.belowMinimum"))
                                .p(colors.space(2))
                                .rounded(colors.radius("sm"))
                                .bg(colors.warn.opacity(0.12))
                                .border_1()
                                .border_color(colors.warn.opacity(0.45))
                                .text_size(px(12.))
                                .text_color(colors.warn)
                                .child(crate::i18n::label("lobby.galacticWar.belowMinimum")),
                        )
                    })
                    .when_some(failure_reason, |node, reason| {
                        let summary = plain_error(&reason);
                        node.child(
                            crate::notice::StatusNotice::new(
                                "gw-status-failure",
                                crate::notice::Tone::Error,
                                summary,
                            )
                            .action(
                                crate::controls::button("gw-retry")
                                    .label(crate::i18n::label("common.retry"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send(GalacticWarCommand::Refresh, cx)
                                    })),
                            ),
                        )
                    })
                    .child(
                        div()
                            .p(colors.space(3))
                            .rounded(colors.radius("md"))
                            .bg(colors.surface.blend(colors.bg.opacity(0.45)))
                            .border_1()
                            .border_dashed()
                            .border_color(colors.border_strong)
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight(650.))
                                    .text_color(theme_color.unwrap_or(colors.subtle))
                                    .child(t("lobby.galacticWar.news.title").to_uppercase()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.subtle)
                                    .line_height(relative(1.5))
                                    .child(crate::i18n::label("lobby.galacticWar.news.empty")),
                            ),
                    ),
                None,
            ))
            .child(
                div()
                    .p(colors.space(2))
                    .border_t_1()
                    .border_color(colors.border)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(LINKS.into_iter().enumerate().map(|(index, (key, url))| {
                        let label = t(key);
                        div()
                            .id(("gw-external-link", index))
                            .role(Role::Link)
                            .aria_label(label.clone())
                            .cursor_pointer()
                            .px(colors.space(3))
                            .py(px(7.))
                            .rounded(colors.radius("sm"))
                            .hover(|s| s.bg(colors.surface_hover))
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .on_click(move |_, _, cx| cx.open_url(url))
                            .child(icon("external").size(px(15.)).text_color(colors.muted))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(label),
                            )
                    })),
            )
    }

    fn render_center_column(
        &self,
        own_number: Option<u8>,
        own_faction: Option<&faf_domain::state::GalacticWarPlayerFaction>,
        theme_color: Option<Hsla>,
        wide_center: bool,
        narrow_cards: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let season = self.state.statistics.as_ref().map(|s| &s.season);
        let factions: &[GalacticWarFaction] = self
            .state
            .statistics
            .as_ref()
            .map(|s| s.factions.as_slice())
            .unwrap_or(&[]);
        let segments = ring_segments(factions);
        let stats_failed = matches!(
            self.state.statistics_status,
            StatisticsStatus::Failed { .. }
        );
        let cycle_age = season.and_then(|s| cycle_age_in_days(&s.started_at, now_unix_seconds()));

        let busy = self.state.is_busy();
        let running = self.state.status == GalacticWarStatus::Running;
        let target = self.state.install_target().unwrap_or("");
        let disabled = busy || running || (!self.state.can_launch() && target.is_empty());
        let action_label = self.action_label();

        let download_share = match &self.state.status {
            GalacticWarStatus::Downloading {
                downloaded_bytes,
                total_bytes,
                ..
            } if *total_bytes > 0 => {
                Some((*downloaded_bytes as f32 / *total_bytes as f32).clamp(0.0, 1.0))
            }
            _ => None,
        };
        let indeterminate =
            matches!(
                self.state.status,
                GalacticWarStatus::Installing { .. } | GalacticWarStatus::CheckingVersion
            ) || (matches!(self.state.status, GalacticWarStatus::Downloading { .. })
                && download_share.is_none());

        let accent = theme_color.unwrap_or(colors.accent);
        let ring_segments_painted: Vec<(Hsla, f32, f32)> = segments
            .iter()
            .map(|segment| {
                (
                    colors.color(segment.color_token),
                    segment.share,
                    segment.offset,
                )
            })
            .collect();
        let track_color = colors.border;

        let ring_canvas = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let center = point(
                    bounds.origin.x + bounds.size.width / 2.0,
                    bounds.origin.y + bounds.size.height / 2.0,
                );
                let radius = (f32::from(bounds.size.width).min(f32::from(bounds.size.height))
                    / 2.0
                    - RING_STROKE)
                    .min(RING_RADIUS);

                // Background track ring.
                paint_arc(center, radius, 0.0, TAU, RING_STROKE, track_color, window);

                if indeterminate {
                    paint_arc(
                        center,
                        radius,
                        -FRAC_PI_2,
                        -FRAC_PI_2 + TAU * 0.18,
                        RING_STROKE,
                        accent,
                        window,
                    );
                } else if let Some(share) = download_share {
                    if share > 0.001 {
                        paint_arc(
                            center,
                            radius,
                            -FRAC_PI_2,
                            -FRAC_PI_2 + TAU * share,
                            RING_STROKE,
                            accent,
                            window,
                        );
                    }
                } else {
                    let gap = if ring_segments_painted.len() > 1 {
                        RING_GAP_RADIANS
                    } else {
                        0.0
                    };
                    for &(color, share, offset) in &ring_segments_painted {
                        let sweep = (share * TAU - gap).max(0.0);
                        if sweep > 0.005 {
                            let start = -FRAC_PI_2 + offset * TAU;
                            paint_arc(
                                center,
                                radius,
                                start,
                                start + sweep,
                                RING_STROKE,
                                color,
                                window,
                            );
                        }
                    }
                }
            },
        )
        .size(px(RING_DIAMETER));

        let launch_button = div()
            .id("gw-launch-button")
            .role(Role::Button)
            .aria_label(format!("{action_label}: {}", t("lobby.galacticWar.title")))
            .tab_index(0)
            .size(px(136.))
            .rounded_full()
            .bg(if disabled {
                colors.surface
            } else {
                colors.surface_raised
            })
            .border_1()
            .border_color(colors.border_strong)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .when(!disabled, |el| {
                el.cursor_pointer()
                    .hover(|s| s.border_color(accent).bg(colors.surface_hover))
                    .focus_visible(|s| s.border_color(accent).bg(colors.surface_hover))
                    .on_click(cx.listener(|this, _, _, cx| this.send(GalacticWarCommand::Play, cx)))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.send(GalacticWarCommand::Play, cx);
                            cx.stop_propagation();
                        }
                    }))
            })
            .child(match own_number.and_then(faction_emblem_svg) {
                Some(svg_bytes) => div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        Icon::default()
                            .data(svg_bytes)
                            .size(px(62.))
                            .text_color(if disabled { colors.muted } else { accent }),
                    )
                    .child(
                        div()
                            .max_w(px(110.))
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if disabled { colors.muted } else { accent })
                            .child(action_label.to_uppercase()),
                    )
                    .into_any_element(),
                None => div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(action_label.to_uppercase()),
                    )
                    .child(
                        div()
                            .text_size(px(38.))
                            .font_weight(FontWeight::BOLD)
                            .line_height(relative(1.0))
                            .text_color(if disabled { colors.subtle } else { colors.text })
                            .child(crate::i18n::label("lobby.galacticWar.short")),
                    )
                    .into_any_element(),
            });

        let hero = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(colors.space(4))
            .px(colors.space(3))
            .h(px(HERO_HEIGHT))
            .flex_none()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_end()
                    .text_right()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.subtle)
                            .child(t("lobby.galacticWar.cycle.title").to_uppercase()),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .line_height(relative(1.2))
                            .child(
                                season
                                    .map(|s| s.name.as_str())
                                    .filter(|name| !name.is_empty())
                                    .unwrap_or(NO_VALUE)
                                    .to_owned(),
                            ),
                    )
                    .children(if stats_failed {
                        Some(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.subtle)
                                .child(crate::i18n::label("lobby.galacticWar.statsUnavailable")),
                        )
                    } else {
                        cycle_age.map(|days| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .child(crate::i18n::label("lobby.galacticWar.cycle.age"))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.text)
                                        .child(t_count("lobby.galacticWar.cycle.days", days)),
                                )
                        })
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(RING_DIAMETER))
                    .flex()
                    .items_center()
                    .justify_center()
                    // The dashed ring outside the territory one; it stands
                    // still here, a repeating animation would keep the window
                    // painting.
                    .child(
                        div()
                            .absolute()
                            .top(px((RING_DIAMETER - OUTER_RING) / 2.))
                            .left(px((RING_DIAMETER - OUTER_RING) / 2.))
                            .size(px(OUTER_RING))
                            .rounded_full()
                            .border_1()
                            .border_dashed()
                            .border_color(theme_color.unwrap_or(colors.muted).opacity(0.28)),
                    )
                    .child(
                        div()
                            .id("gw-launch-ring")
                            .absolute()
                            .inset_0()
                            .role(Role::Image)
                            .aria_label(t(if busy {
                                "lobby.galacticWar.ringWorking"
                            } else {
                                "lobby.galacticWar.ringCaption"
                            }))
                            .child(ring_canvas),
                    )
                    .child(
                        div()
                            .size(px(156.))
                            .rounded_full()
                            .bg(colors.bg)
                            .border_1()
                            .border_color(
                                theme_color
                                    .map(|c| c.opacity(0.45))
                                    .unwrap_or(colors.border),
                            )
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(launch_button),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(3.))
                    .when(
                        self.player_name.is_some()
                            && self.state.player_faction != PlayerFactionStatus::Unknown,
                        |node| {
                            let commander = self.player_name.clone().unwrap_or_default();
                            let faction_text = match &self.state.player_faction {
                                PlayerFactionStatus::Loading => {
                                    t("lobby.galacticWar.player.loading")
                                }
                                PlayerFactionStatus::Failed { .. } => {
                                    t("lobby.galacticWar.player.unavailable")
                                }
                                PlayerFactionStatus::Loaded { .. } => match own_faction {
                                    Some(faction) => {
                                        let fallback = if faction.long_name.is_empty() {
                                            faction.name.as_str()
                                        } else {
                                            faction.long_name.as_str()
                                        };
                                        galactic_war_faction_label(&faction.name, fallback)
                                    }
                                    None => t("lobby.galacticWar.player.noFaction"),
                                },
                                PlayerFactionStatus::Unknown => String::new(),
                            };
                            node.child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.subtle)
                                    .child(t("lobby.galacticWar.player.title").to_uppercase()),
                            )
                            .child(
                                div()
                                    .max_w_full()
                                    .truncate()
                                    .text_size(px(22.))
                                    .font_weight(FontWeight::BOLD)
                                    .line_height(relative(1.2))
                                    .child(commander),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme_color.unwrap_or(colors.muted))
                                    .child(faction_text.to_uppercase()),
                            )
                        },
                    ),
            );

        let board_bg = colors.surface.opacity(0.84);

        let cycle_board = div()
            .id("gw-cycle-board")
            .flex_none()
            .p(colors.space(4))
            .bg(board_bg)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(match season {
                Some(season) => {
                    let facts = [
                        (
                            t("lobby.galacticWar.stat.players"),
                            season.num_players.to_string(),
                            false,
                        ),
                        (
                            t("lobby.galacticWar.stat.online"),
                            online_commanders(self.state.statistics.as_ref()).to_string(),
                            true,
                        ),
                        (
                            t("lobby.galacticWar.stat.avatars"),
                            season.num_avatars.to_string(),
                            false,
                        ),
                        (
                            t("lobby.galacticWar.stat.battles"),
                            season.num_battles.to_string(),
                            false,
                        ),
                        (
                            t("lobby.galacticWar.stat.planets"),
                            season.num_planets.to_string(),
                            false,
                        ),
                        (
                            t("lobby.galacticWar.stat.activeAttacks"),
                            season.num_active_attacks.to_string(),
                            false,
                        ),
                    ];
                    let row_size = if wide_center { 6 } else { 3 };
                    div()
                        .flex()
                        .flex_col()
                        .gap(colors.space(2))
                        .children(facts.chunks(row_size).map(|chunk| {
                            div().flex().gap(colors.space(2)).children(chunk.iter().map(
                                |(label, value, emphasis)| {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .py(colors.space(2))
                                        .px(colors.space(3))
                                        .rounded(colors.radius("md"))
                                        .bg(if let Some(tint) = theme_color {
                                            tint.opacity(0.06)
                                        } else {
                                            colors.surface_raised
                                        })
                                        .border_1()
                                        .border_color(colors.border)
                                        .flex()
                                        .flex_col()
                                        .justify_between()
                                        .gap(colors.space(1))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .font_weight(FontWeight(650.))
                                                .text_color(if *emphasis {
                                                    colors.text
                                                } else {
                                                    colors.subtle
                                                })
                                                .child(label.to_uppercase()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(22.))
                                                .line_height(relative(1.15))
                                                .font_weight(if *emphasis {
                                                    FontWeight::BOLD
                                                } else {
                                                    FontWeight::SEMIBOLD
                                                })
                                                .text_color(if *emphasis {
                                                    accent
                                                } else {
                                                    colors.text
                                                })
                                                .child(value.clone()),
                                        )
                                },
                            ))
                        }))
                        .into_any_element()
                }
                None => div()
                    .text_color(colors.subtle)
                    .child(crate::i18n::label("lobby.galacticWar.noSeason"))
                    .into_any_element(),
            });

        let total_planets = planets_total(&segments);
        let factions_board = crate::scrollbars::panel(
            div()
                .id("gw-factions-board")
                .flex_1()
                .min_h(px(160.))
                .overflow_y_scroll()
                .p(colors.space(4))
                .bg(board_bg)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("lg"))
                .child(if segments.is_empty() {
                    div()
                        .text_color(colors.subtle)
                        .child(crate::i18n::label("lobby.galacticWar.noFactions"))
                        .into_any_element()
                } else {
                    let per_row = if narrow_cards { 1 } else { 2 };
                    let cards: Vec<AnyElement> = factions
                        .iter()
                        .zip(&segments)
                        .enumerate()
                        .map(|(index, (faction, segment))| {
                            render_faction_card(
                                index,
                                faction,
                                segment,
                                &segments,
                                total_planets,
                                own_number == Some(segment.faction),
                                cx,
                            )
                            .into_any_element()
                        })
                        .collect();
                    let mut rows = Vec::new();
                    let mut iter = cards.into_iter();
                    loop {
                        let mut row_items = Vec::new();
                        for _ in 0..per_row {
                            if let Some(card) = iter.next() {
                                row_items.push(card);
                            }
                        }
                        if row_items.is_empty() {
                            break;
                        }
                        let missing = per_row - row_items.len();
                        rows.push(
                            div()
                                .flex()
                                .gap(colors.space(3))
                                .children(row_items)
                                .children((0..missing).map(|_| div().flex_1())),
                        );
                    }
                    div()
                        .id("gw-factions-list")
                        .role(Role::List)
                        .aria_label(crate::i18n::label("lobby.galacticWar.factions.title"))
                        .flex()
                        .flex_col()
                        .gap(colors.space(3))
                        .children(rows)
                        .into_any_element()
                }),
            None,
        );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(360.))
            .min_h_0()
            .gap(colors.space(3))
            .child(hero)
            .child(cycle_board)
            .child(factions_board)
    }

    fn render_how_column(
        &self,
        theme_color: Option<Hsla>,
        stacked: bool,
        cx: &App,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let panel_bg = colors.surface.opacity(0.86);
        div()
            .id("gw-how-column")
            .when(!stacked, |column| column.flex_1())
            .flex()
            .flex_col()
            .min_h_0()
            .min_w(px(230.))
            .overflow_hidden()
            .bg(panel_bg)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(column_header(
                t("lobby.galacticWar.how.title"),
                None,
                theme_color,
                cx,
            ))
            .child(crate::scrollbars::panel(
                div()
                    .id("gw-how-scroll")
                    .when(!stacked, |body| body.flex_1().min_h_0().overflow_y_scroll())
                    .p(colors.space(4))
                    .pr(colors.space(4) + px(SCROLLBAR_ROOM))
                    .flex()
                    .flex_col()
                    .gap(colors.space(4))
                    .children(HOW_IT_WORKS.into_iter().enumerate().map(
                        |(index, (title_key, body_key))| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .when(index > 0, |node| {
                                    node.pt(colors.space(4))
                                        .border_t_1()
                                        .border_color(colors.border)
                                })
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(t(title_key)),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(colors.muted)
                                        .line_height(relative(1.6))
                                        .child(t(body_key)),
                                )
                        },
                    )),
                None,
            ))
    }
}

impl Render for GalacticWarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let viewport_width = f32::from(window.viewport_size().width);
        let stacked = viewport_width <= STACK_AT;
        let center_width = if stacked {
            viewport_width - 220.
        } else {
            (viewport_width - 184.) * 0.45
        };
        let wide_center = center_width >= 680.;
        let narrow_cards = center_width < 460.;

        let (own_number, own_faction) = self.own_faction();
        let theme_color = own_number.map(|number| colors.color(faction_color_token(number)));
        let star_color = colors.text;

        // The sky is there with or without a faction, as in the web client; a
        // player without one gets the nebula in a neutral colour (#966).
        let tint = theme_color.unwrap_or(colors.muted);
        let backdrop = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let width = f32::from(bounds.size.width).max(1.0);
                let height = f32::from(bounds.size.height).max(1.0);
                let origin = bounds.origin;
                // GPUI has no radial gradient; the shadow of a rounded shape
                // is its soft cloud.
                for cloud in &NEBULA {
                    let (rx, ry) = (cloud.rx * width, cloud.ry * height);
                    let blur = rx.min(ry) * 0.38;
                    let (rx, ry) = (rx - blur * 1.3, ry - blur * 1.3);
                    window.paint_drop_shadows(
                        Bounds::new(
                            origin + point(px(cloud.x * width - rx), px(cloud.y * height - ry)),
                            size(px(rx * 2.0), px(ry * 2.0)),
                        ),
                        Corners::all(px(rx.min(ry))),
                        &[BoxShadow {
                            color: tint.opacity(cloud.opacity),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(blur),
                            spread_radius: px(0.),
                            inset: false,
                        }],
                    );
                }
                let field = sky();
                let scale = (width / SKY_WIDTH).max(height / SKY_HEIGHT);
                let offset_x = (width - SKY_WIDTH * scale) * 0.5;
                let offset_y = (height - SKY_HEIGHT * scale) * 0.5;
                let mut dot = |star: &Star, diameter: f32, opacity: f32| {
                    let x = offset_x + star.x * scale;
                    let y = offset_y + star.y * scale;
                    let opacity = opacity * star_fade(x / width, y / height);
                    if opacity <= 0.0 {
                        return;
                    }
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                origin + point(px(x - diameter * 0.5), px(y - diameter * 0.5)),
                                size(px(diameter), px(diameter)),
                            ),
                            star_color.opacity(opacity),
                        )
                        .corner_radii(px(diameter * 0.5)),
                    );
                };
                for star in &field.faint {
                    let core = (star.r * 2.0 * scale).max(1.0);
                    dot(star, core, star.opacity);
                }
                // The bright ones: a soft halo under a sharp point.
                for star in &field.bright {
                    let core = (star.r * 2.0 * scale).max(2.0);
                    dot(star, core * 4.0, star.opacity * 0.09);
                    dot(star, core * 2.0, star.opacity * 0.16);
                    dot(star, core, star.opacity);
                }
            },
        )
        .size_full();

        let info_col = self.render_info_column(theme_color, stacked, cx);
        let center_col = self.render_center_column(
            own_number,
            own_faction,
            theme_color,
            wide_center,
            narrow_cards,
            cx,
        );
        let how_col = self.render_how_column(theme_color, stacked, cx);

        let columns = if stacked {
            div()
                .id("gw-stacked-scroll")
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .child(div().flex_none().child(info_col))
                .child(div().flex_none().child(center_col))
                .child(div().flex_none().child(how_col))
                .into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(colors.space(3))
                .child(
                    div()
                        .flex_grow(1.)
                        .flex_basis(px(0.))
                        .min_w(px(240.))
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .child(info_col),
                )
                .child(
                    div()
                        .flex_grow(1.6)
                        .flex_basis(px(0.))
                        .min_w(px(380.))
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .child(center_col),
                )
                .child(
                    div()
                        .flex_grow(1.)
                        .flex_basis(px(0.))
                        .min_w(px(240.))
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .child(how_col),
                )
                .into_any_element()
        };

        div()
            .id("galactic-war-panel")
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(div().absolute().inset_0().child(backdrop))
            .child(columns)
    }
}

fn column_header(
    title: String,
    state_note: Option<String>,
    theme_color: Option<Hsla>,
    cx: &App,
) -> Div {
    let colors = tokens(cx);
    div()
        .min_h(px(48.))
        .px(colors.space(4))
        .py(colors.space(2))
        .bg(if let Some(tint) = theme_color {
            tint.opacity(0.08)
        } else {
            colors.surface_raised
        })
        .border_b_1()
        .border_color(colors.border)
        .flex()
        .items_center()
        .justify_between()
        .gap(colors.space(2))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(if theme_color.is_some() {
                    title.to_uppercase()
                } else {
                    title
                }),
        )
        .children(state_note.map(|note| {
            div()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(note)
        }))
}

fn render_faction_card(
    index: usize,
    faction: &GalacticWarFaction,
    segment: &RingSegment,
    all_segments: &[RingSegment],
    total_planets: u32,
    is_own: bool,
    cx: &App,
) -> impl IntoElement {
    let colors = tokens(cx).clone();
    let faction_color = colors.color(segment.color_token);
    let source_name = if faction.name.is_empty() {
        faction.long_name.as_str()
    } else {
        faction.name.as_str()
    };
    let fallback_name = if faction.long_name.is_empty() {
        faction.name.as_str()
    } else {
        faction.long_name.as_str()
    };
    let display_name = galactic_war_faction_label(source_name, fallback_name);
    let share_pct = format!("{}%", (segment.share * 100.0).round() as u32);
    let planets_text = format!(
        "{} / {} {}",
        faction.num_planets,
        total_planets,
        t("lobby.galacticWar.stat.planets")
    );
    let figures = [
        (
            t("lobby.galacticWar.stat.avatars"),
            faction.num_avatars.to_string(),
        ),
        (
            t("lobby.galacticWar.stat.aliveAvatars"),
            faction.num_alive_avatars.to_string(),
        ),
        (
            t("lobby.galacticWar.stat.online"),
            faction.num_online_avatars.to_string(),
        ),
    ];

    div()
        .id(("gw-faction-card", index))
        .role(Role::ListItem)
        .aria_label(if is_own {
            format!("{display_name} ({})", t("lobby.galacticWar.faction.yours"))
        } else {
            display_name.clone()
        })
        .relative()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .bg(if is_own {
            faction_color.opacity(0.1)
        } else {
            colors.surface_raised
        })
        .border_1()
        .border_color(if is_own {
            faction_color
        } else {
            faction_color.opacity(0.55)
        })
        .border_t_2()
        .rounded(colors.radius("md"))
        .flex()
        .flex_col()
        .justify_between()
        .gap(colors.space(2))
        .when_some(faction_emblem_svg(segment.faction), |card, svg_bytes| {
            card.child(
                div()
                    .absolute()
                    .top(colors.space(3))
                    .right(colors.space(4))
                    .opacity(0.16)
                    .child(
                        Icon::default()
                            .data(svg_bytes)
                            .size(px(96.))
                            .text_color(faction_color),
                    ),
            )
        })
        .child(
            div()
                .pl(colors.space(4))
                .pt(colors.space(3))
                .pr(px(128.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight(650.))
                        .line_height(relative(1.25))
                        .child(display_name),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(colors.muted)
                        .child(planets_text),
                ),
        )
        .child(
            div()
                .px(colors.space(4))
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(colors.space(2))
                        .child(
                            div()
                                .text_size(px(30.))
                                .font_weight(FontWeight::BOLD)
                                .line_height(relative(1.0))
                                .text_color(faction_color)
                                .child(share_pct),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight(650.))
                                .text_color(colors.subtle)
                                .child(t("lobby.galacticWar.faction.territory").to_uppercase()),
                        ),
                )
                .child(div().flex().gap(px(2.)).h(px(10.)).children(
                    by_share(all_segments).into_iter().map(|seg_idx| {
                        let seg = &all_segments[seg_idx];
                        let seg_color = colors.color(seg.color_token);
                        let lit = seg_idx == index;
                        div()
                            .flex_basis(px(0.))
                            .flex_grow(seg.share.max(0.01))
                            .min_w(px(2.))
                            .h_full()
                            .rounded(px(2.))
                            .bg(if lit {
                                seg_color
                            } else {
                                seg_color.opacity(0.2)
                            })
                    }),
                )),
        )
        .child(
            div()
                .px(colors.space(4))
                .py(colors.space(2))
                .bg(if is_own {
                    faction_color.opacity(0.08)
                } else {
                    colors.bg.opacity(0.35)
                })
                .border_t_1()
                .border_color(colors.border)
                .flex()
                .children(
                    figures
                        .into_iter()
                        .enumerate()
                        .map(|(col_idx, (label, val))| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(col_idx > 0, |node| {
                                    node.pl(colors.space(2))
                                        .border_l_1()
                                        .border_color(colors.border)
                                })
                                .pr(colors.space(1))
                                .flex()
                                .flex_col()
                                .justify_end()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight(650.))
                                        .line_height(relative(1.25))
                                        .text_color(colors.subtle)
                                        .child(label.to_uppercase()),
                                )
                                .child(
                                    div()
                                        .text_size(px(22.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .line_height(relative(1.2))
                                        .child(val),
                                )
                        }),
                ),
        )
}

fn paint_arc(
    center: Point<Pixels>,
    radius: f32,
    start_angle: f32,
    end_angle: f32,
    stroke_width: f32,
    color: Hsla,
    window: &mut Window,
) {
    let sweep = end_angle - start_angle;
    if sweep <= 0.0 || radius <= 0.0 {
        return;
    }
    let steps = ((sweep / TAU * 72.0).ceil() as usize).clamp(4, 96);
    let cx = f32::from(center.x);
    let cy = f32::from(center.y);
    let mut builder = PathBuilder::stroke(px(stroke_width));
    for step in 0..=steps {
        let angle = start_angle + sweep * (step as f32 / steps as f32);
        let pt = point(px(cx + radius * angle.cos()), px(cy + radius * angle.sin()));
        if step == 0 {
            builder.move_to(pt);
        } else {
            builder.line_to(pt);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}
