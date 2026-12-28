//! Rating distribution histogram and bell-curve dialog for the Ratings tab.
//!
//! Opens over the leaderboard like [`super::explainer`], showing how players on
//! the chosen rating board are distributed across 100-point rating brackets,
//! highlighting the signed-in player's rating and percentile.

use faf_domain::state::{
    LeaderboardCommand, LeaderboardStatus, RatingDistribution, RatingDistributionBucket,
    RatingDistributionQuery, RatingLeaderboard,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Selectable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::tokens;

use super::format;
use super::player_card::parts::{empty, eyebrow, panel, tip};

const PLOT_HEIGHT: f32 = 216.;
const Y_AXIS_WIDTH: f32 = 48.;

/// Open the rating distribution dialog for the currently viewed rating board.
pub fn open(core: Entity<Core>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| DistributionDialog::new(core, window, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        let width = f32::from(window.viewport_size().width);
        dialog
            .width(px((width * 0.92).clamp(520., 940.)))
            .margin_top(px(32.))
            .child(view.clone())
    });
}

struct DistributionDialog {
    core: Entity<Core>,
    boards: Vec<RatingLeaderboard>,
    query: RatingDistributionQuery,
    distribution: Option<RatingDistribution>,
    status: LeaderboardStatus,
    cached_at: Option<u32>,
    me_id: Option<i32>,
    hovered_bucket: Option<usize>,
    _subscription: Subscription,
}

impl DistributionDialog {
    fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscription =
            cx.subscribe_in(&core, window, |this, _, event: &StateChanged, _, cx| {
                if event.touches(Slice::Leaderboard) || event.touches(Slice::Auth) {
                    this.sync_from_core(cx);
                    cx.notify();
                }
            });
        let (boards, initial_query, distribution, status, cached_at, me_id) =
            core.read(cx).read(|state| {
                let lb = &state.leaderboard;
                let board = if !lb.rating_query.leaderboard.is_empty() {
                    lb.rating_query.leaderboard.clone()
                } else {
                    lb.rating_leaderboards
                        .first()
                        .map(|b| b.technical_name.clone())
                        .unwrap_or_else(|| "global".into())
                };
                let query = RatingDistributionQuery {
                    leaderboard: board,
                    active_only: lb.rating_query.active_only,
                };
                (
                    lb.rating_leaderboards.clone(),
                    query,
                    lb.distribution.clone(),
                    lb.distribution_status.clone(),
                    lb.distribution_cached_at,
                    state.auth.player.as_ref().map(|p| p.id),
                )
            });

        let already_loaded = distribution.as_ref().is_some_and(|d| {
            d.leaderboard == initial_query.leaderboard
                && d.active_only == initial_query.active_only
                && d.own_player_id == me_id
        }) && status == LeaderboardStatus::Ready
            && cached_at.is_none();

        let dialog = Self {
            core: core.clone(),
            boards,
            query: initial_query.clone(),
            distribution,
            status,
            cached_at,
            me_id,
            hovered_bucket: None,
            _subscription: subscription,
        };
        if !already_loaded {
            core.read(cx)
                .dispatch(LeaderboardCommand::LoadDistribution {
                    query: initial_query,
                });
        }
        dialog
    }

    fn sync_from_core(&mut self, cx: &App) {
        self.core.read(cx).read(|state| {
            let lb = &state.leaderboard;
            self.boards = lb.rating_leaderboards.clone();
            self.distribution = lb.distribution.clone();
            self.status = lb.distribution_status.clone();
            self.cached_at = lb.distribution_cached_at;
            self.me_id = state.auth.player.as_ref().map(|p| p.id);
        });
    }

    fn request(&mut self, query: RatingDistributionQuery, cx: &mut Context<Self>) {
        self.query = query.clone();
        self.hovered_bucket = None;
        self.core
            .read(cx)
            .dispatch(LeaderboardCommand::LoadDistribution { query });
        cx.notify();
    }

    fn active_distribution(&self) -> Option<&RatingDistribution> {
        self.distribution.as_ref().filter(|d| {
            d.leaderboard == self.query.leaderboard && d.active_only == self.query.active_only
        })
    }

    fn render_controls(&self, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let boards = self.boards.iter().map(|board| {
            let tech = board.technical_name.clone();
            let active = self.query.leaderboard == tech;
            let active_only = self.query.active_only;
            crate::controls::button(("dist-board", board.id as usize))
                .ghost()
                .h(px(30.))
                .selected(active)
                .toggled(active)
                .label(format::leaderboard_label(&tech))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.request(
                        RatingDistributionQuery {
                            leaderboard: tech.clone(),
                            active_only,
                        },
                        cx,
                    );
                }))
        });

        let active_toggle = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                crate::controls::button("dist-window-active")
                    .ghost()
                    .h(px(30.))
                    .selected(self.query.active_only)
                    .toggled(self.query.active_only)
                    .label(t("leaderboard.ratings.activeThisMonth"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.query.active_only {
                            let mut next = this.query.clone();
                            next.active_only = true;
                            this.request(next, cx);
                        }
                    })),
            )
            .child(
                crate::controls::button("dist-window-all")
                    .ghost()
                    .h(px(30.))
                    .selected(!self.query.active_only)
                    .toggled(!self.query.active_only)
                    .label(t("leaderboard.ratings.allPlayers"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.query.active_only {
                            let mut next = this.query.clone();
                            next.active_only = false;
                            this.request(next, cx);
                        }
                    })),
            );

        let refresh = crate::controls::button("dist-refresh")
            .h(px(30.))
            .w(px(34.))
            .icon(crate::theme::icon("refresh").size(px(14.)))
            .accessibility_label(t("leaderboard.ratings.refresh"))
            .tooltip(t("leaderboard.ratings.refresh"))
            .on_click(cx.listener(|this, _, _, cx| {
                let query = this.query.clone();
                this.request(query, cx);
            }));

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(colors.space(2))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .children(boards),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .child(active_toggle)
                    .child(refresh),
            )
    }

    fn render_stats(&self, dist: &RatingDistribution, cx: &App) -> Div {
        let colors = tokens(cx).clone();
        let median_text = dist
            .estimated_median_rating()
            .map_or_else(|| t("common.notAvailable"), |v| format::number(v as i64));

        let peak = dist
            .buckets
            .iter()
            .max_by_key(|b| b.count)
            .filter(|b| b.count > 0);
        let (peak_value, peak_sub) = match peak {
            Some(bucket) => {
                let share = if dist.total_players > 0 {
                    bucket.count as f64 / dist.total_players as f64 * 100.0
                } else {
                    0.0
                };
                (
                    bucket_range_label(bucket),
                    Some(format!(
                        "{} ({}%)",
                        format::number(bucket.count as i64),
                        format::decimal(share)
                    )),
                )
            }
            None => (t("common.notAvailable"), None),
        };

        let own_matches_account = self.me_id.is_some() && dist.own_player_id == self.me_id;
        let (own_value, own_sub) = if own_matches_account {
            if let Some(rating) = dist.own_rating {
                let sub = dist.own_rank.and_then(|rank| {
                    let top = dist.top_percent(rank)?;
                    Some(format!(
                        "#{} · {}",
                        format::number(rank as i64),
                        t_args(
                            "leaderboard.distribution.topPercent",
                            &[("percent", &format::decimal(top))],
                        )
                    ))
                });
                (format::number(rating as i64), sub)
            } else {
                (t("leaderboard.distribution.notRated"), None)
            }
        } else {
            (t("leaderboard.distribution.notRated"), None)
        };

        div()
            .flex()
            .flex_wrap()
            .gap(colors.space(2))
            .child(stat_card(
                t("leaderboard.distribution.totalPlayers"),
                format::number(dist.total_players as i64),
                None,
                false,
                cx,
            ))
            .child(stat_card(
                t("leaderboard.distribution.median"),
                median_text,
                None,
                false,
                cx,
            ))
            .child(stat_card(
                t("leaderboard.distribution.peakBracket"),
                peak_value,
                peak_sub,
                false,
                cx,
            ))
            .child(stat_card(
                t("leaderboard.distribution.yourRating"),
                own_value,
                own_sub,
                own_matches_account && dist.own_rating.is_some(),
                cx,
            ))
    }

    fn render_chart(&self, dist: &RatingDistribution, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        if dist.total_players <= 0 || dist.buckets.is_empty() {
            return panel(cx)
                .p(colors.space(4))
                .child(empty(t("leaderboard.distribution.empty"), cx))
                .into_any_element();
        }

        let max_count = dist
            .buckets
            .iter()
            .map(|b| b.count.max(0))
            .max()
            .unwrap_or(1)
            .max(1);
        let y_max = nice_axis_max(max_count);
        let own_matches_account = self.me_id.is_some() && dist.own_player_id == self.me_id;
        let own_rating = own_matches_account.then_some(dist.own_rating).flatten();
        let own_bucket = own_rating.and_then(|r| dist.bucket_index_for(r));
        let median_rating = dist.estimated_median_rating();

        let counts: Vec<i32> = dist.buckets.iter().map(|b| b.count.max(0)).collect();
        let bucket_count = dist.buckets.len();
        let own_share = own_rating.and_then(|r| rating_x_share(&dist.buckets, r));
        let median_share = median_rating.and_then(|m| rating_x_share(&dist.buckets, m));

        let curve_color = colors.color("chart-1");
        let own_color = colors.color("chart-2");
        let grid_color = colors.border;
        let median_color = colors.subtle;

        // Background canvas: gridlines, smooth curve overlay, and vertical
        // median / own-rating guides.
        let backdrop = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let w = f32::from(bounds.size.width).max(1.);
                let h = f32::from(bounds.size.height).max(1.);
                let ox = f32::from(bounds.origin.x);
                let oy = f32::from(bounds.origin.y);

                // Horizontal gridlines at 0%, 25%, 50%, 75%, 100%.
                for step in 0..=4 {
                    let frac = step as f32 / 4.0;
                    let y = oy + h * (1.0 - frac);
                    window.paint_quad(fill(
                        Bounds::new(point(px(ox), px(y)), size(px(w), px(1.))),
                        if step == 0 {
                            grid_color
                        } else {
                            grid_color.opacity(0.45)
                        },
                    ));
                }

                // Median vertical guide.
                if let Some(share) = median_share {
                    let mx = ox + w * share;
                    window.paint_quad(fill(
                        Bounds::new(point(px(mx), px(oy)), size(px(1.), px(h))),
                        median_color.opacity(0.45),
                    ));
                }

                // Smooth bell-curve polyline tracing bucket peaks.
                if bucket_count >= 2 {
                    let step_w = w / bucket_count as f32;
                    let mut line_pts = Vec::with_capacity(bucket_count);
                    for (ix, &count) in counts.iter().enumerate() {
                        let x = ox + (ix as f32 + 0.5) * step_w;
                        let frac = (count as f32 / y_max as f32).clamp(0.0, 1.0);
                        let y = oy + h * (1.0 - frac * 0.92);
                        line_pts.push(point(px(x), px(y)));
                    }
                    let mut fill_pts = Vec::with_capacity(line_pts.len() + 2);
                    fill_pts.push(point(line_pts[0].x, px(oy + h)));
                    fill_pts.extend_from_slice(&line_pts);
                    fill_pts.push(point(line_pts[line_pts.len() - 1].x, px(oy + h)));
                    let mut area = PathBuilder::fill();
                    area.add_polygon(&fill_pts, true);
                    if let Ok(path) = area.build() {
                        window.paint_path(path, curve_color.opacity(0.10));
                    }
                    let mut stroke = PathBuilder::stroke(px(2.));
                    stroke.move_to(line_pts[0]);
                    for pt in &line_pts[1..] {
                        stroke.line_to(*pt);
                    }
                    if let Ok(path) = stroke.build() {
                        window.paint_path(path, curve_color.opacity(0.85));
                    }
                }

                // Own rating vertical marker line.
                if let Some(share) = own_share {
                    let ux = ox + w * share;
                    window.paint_quad(fill(
                        Bounds::new(point(px(ux - 1.), px(oy)), size(px(2.), px(h))),
                        own_color,
                    ));
                }
            },
        )
        .absolute()
        .inset_0();

        let y_ticks = (0..=4).rev().map(|step| {
            let value = (y_max as f64 * (step as f64 / 4.0)).round() as i64;
            div()
                .text_size(px(11.))
                .text_color(colors.subtle)
                .child(format::number(value))
        });

        let hovered = self.hovered_bucket;
        let bars = dist.buckets.iter().enumerate().map(|(ix, bucket)| {
            let count = bucket.count.max(0);
            let frac = (count as f32 / y_max as f32).clamp(0.0, 1.0);
            let bar_h = if count == 0 {
                0.0
            } else {
                (frac * 0.92 * PLOT_HEIGHT).max(3.0)
            };
            let is_own = own_bucket == Some(ix);
            let is_hot = hovered == Some(ix);
            let bar_fill = if is_own {
                own_color.opacity(if is_hot { 0.95 } else { 0.78 })
            } else if is_hot {
                curve_color.opacity(0.90)
            } else {
                curve_color.opacity(0.45)
            };

            let summary = bucket_tooltip_text(dist, ix);
            div()
                .id(("dist-bar", ix))
                .flex_1()
                .min_w(px(8.))
                .h(px(PLOT_HEIGHT))
                .px(px(1.5))
                .flex()
                .flex_col()
                .justify_end()
                .cursor_pointer()
                .tooltip(tip(summary))
                .on_hover(cx.listener(move |this, is_hovered: &bool, _, cx| {
                    let next = if *is_hovered {
                        Some(ix)
                    } else if this.hovered_bucket == Some(ix) {
                        None
                    } else {
                        this.hovered_bucket
                    };
                    if this.hovered_bucket != next {
                        this.hovered_bucket = next;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(bar_h))
                        .rounded_t(px(3.))
                        .bg(bar_fill)
                        .when(is_own, |bar| bar.border_1().border_color(colors.text)),
                )
        });

        let x_labels = dist.buckets.iter().enumerate().map(|(ix, bucket)| {
            let show = match (bucket.min_rating, bucket.max_rating) {
                (None, _) => true,
                (Some(_), None) => true,
                (Some(lo), Some(_)) => lo % 400 == 0,
            };
            let text = if show {
                match (bucket.min_rating, bucket.max_rating) {
                    (None, Some(hi)) => format!("<{hi}"),
                    (Some(lo), None) => format!("{lo}+"),
                    (Some(lo), Some(_)) => lo.to_string(),
                    (None, None) => String::new(),
                }
            } else {
                String::new()
            };
            div()
                .id(("dist-xlabel", ix))
                .flex_1()
                .min_w(px(8.))
                .flex()
                .justify_center()
                .text_size(px(11.))
                .text_color(if own_bucket == Some(ix) {
                    colors.text
                } else {
                    colors.subtle
                })
                .whitespace_nowrap()
                .child(text)
        });

        let readout = match hovered.filter(|&ix| ix < dist.buckets.len()) {
            Some(ix) => div()
                .text_size(px(12.))
                .text_color(colors.text)
                .child(bucket_tooltip_text(dist, ix)),
            None => div()
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(t("leaderboard.distribution.hoverHint")),
        };

        let legend = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(3))
            .text_size(px(11.))
            .text_color(colors.muted)
            .when_some(median_rating, |row, median| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().w(px(10.)).h(px(2.)).bg(median_color))
                        .child(format!(
                            "{}: {}",
                            t("leaderboard.distribution.median"),
                            format::number(median as i64)
                        )),
                )
            })
            .when_some(own_rating, |row, rating| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_color(colors.text)
                        .child(div().w(px(10.)).h(px(3.)).rounded(px(2.)).bg(own_color))
                        .child(format!(
                            "{}: {}",
                            t("leaderboard.distribution.you"),
                            format::number(rating as i64)
                        )),
                )
            });

        panel(cx)
            .p(colors.space(3))
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(2))
                    .child(readout)
                    .child(legend),
            )
            .child(
                div()
                    .id("rating-distribution-chart")
                    .role(Role::Image)
                    .aria_label(t("leaderboard.distribution.chartAria"))
                    .flex()
                    .items_stretch()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .w(px(Y_AXIS_WIDTH))
                            .h(px(PLOT_HEIGHT))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .items_end()
                            .pr(px(4.))
                            .children(y_ticks),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .relative()
                                    .w_full()
                                    .h(px(PLOT_HEIGHT))
                                    .child(backdrop)
                                    .child(
                                        div()
                                            .relative()
                                            .size_full()
                                            .flex()
                                            .items_end()
                                            .children(bars),
                                    ),
                            )
                            .child(div().flex().w_full().children(x_labels)),
                    ),
            )
            .into_any_element()
    }
}

impl Render for DistributionDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let dist = self.active_distribution().cloned();
        let loading = self.status == LeaderboardStatus::Loading;

        let body: AnyElement = match (&self.status, &dist) {
            (LeaderboardStatus::Failed { reason }, None) => {
                let sentence = t_args(
                    "leaderboard.distribution.loadFailed",
                    &[("reason", &format::plain_error(reason))],
                );
                crate::notice::StatusNotice::new(
                    "dist-failed",
                    crate::notice::Tone::Error,
                    sentence,
                )
                .detail(reason.trim().to_string())
                .action(
                    crate::controls::button("dist-retry")
                        .label(t("leaderboard.view.retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let query = this.query.clone();
                            this.request(query, cx);
                        })),
                )
                .into_any_element()
            }
            (_, Some(dist)) => div()
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .when(loading, |node| node.opacity(0.65))
                .child(self.render_stats(dist, cx))
                .child(self.render_chart(dist, cx))
                .into_any_element(),
            _ => panel(cx)
                .p(colors.space(5))
                .child(empty(t("leaderboard.distribution.loading"), cx))
                .into_any_element(),
        };

        div()
            .id("rating-distribution-dialog")
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .pr(px(28.))
                    .child(
                        div()
                            .id("rating-distribution-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .child(t("leaderboard.distribution.title")),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(t("leaderboard.distribution.subtitle")),
                    ),
            )
            .child(self.render_controls(cx))
            .when_some(self.cached_at, |node, at| {
                node.child(
                    div()
                        .text_size(px(11.))
                        .text_color(colors.muted)
                        .child(t_args(
                            "cache.stored",
                            &[("date", &crate::datetime::short_date_time(i64::from(at)))],
                        )),
                )
            })
            .child(body)
    }
}

fn stat_card(label: String, value: String, sub: Option<String>, highlight: bool, cx: &App) -> Div {
    let colors = tokens(cx);
    panel(cx)
        .flex_1()
        .min_w(px(140.))
        .px(colors.space(3))
        .py(colors.space(2))
        .when(highlight, |card| card.border_color(colors.color("chart-2")))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(eyebrow(label, cx))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(value),
        )
        .when_some(sub, |card, text| {
            card.child(
                div()
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .truncate()
                    .child(text),
            )
        })
}

fn bucket_range_label(bucket: &RatingDistributionBucket) -> String {
    match (bucket.min_rating, bucket.max_rating) {
        (None, Some(hi)) => t_args(
            "leaderboard.distribution.belowRange",
            &[("max", &format::number(hi as i64))],
        ),
        (Some(lo), None) => t_args(
            "leaderboard.distribution.aboveRange",
            &[("min", &format::number(lo as i64))],
        ),
        (Some(lo), Some(hi)) => format!(
            "{}-{}",
            format::number(lo as i64),
            format::number((hi - 1).max(lo) as i64)
        ),
        (None, None) => t("common.notAvailable"),
    }
}

fn bucket_tooltip_text(dist: &RatingDistribution, ix: usize) -> String {
    let Some(bucket) = dist.buckets.get(ix) else {
        return String::new();
    };
    let count = bucket.count.max(0);
    let share = if dist.total_players > 0 {
        count as f64 / dist.total_players as f64 * 100.0
    } else {
        0.0
    };
    let top = dist.bucket_top_percent(ix).unwrap_or(0.0);
    t_args(
        "leaderboard.distribution.bucketSummary",
        &[
            ("range", &bucket_range_label(bucket)),
            ("count", &format::number(count as i64)),
            ("share", &format::decimal(share)),
            ("top", &format::decimal(top)),
        ],
    )
}

/// Round `max_count` up to a clean Y-axis ceiling divisible by 4.
fn nice_axis_max(max_count: i32) -> i32 {
    let max_count = max_count.max(4);
    let step = ((max_count as f64) / 4.0).ceil();
    let mag = 10.0_f64.powf(step.log10().floor());
    let norm = step / mag;
    let nice_step = if norm <= 1.0 {
        1.0
    } else if norm <= 2.0 {
        2.0
    } else if norm <= 2.5 {
        2.5
    } else if norm <= 5.0 {
        5.0
    } else {
        10.0
    } * mag;
    (nice_step * 4.0).ceil() as i32
}

/// Horizontal fraction `[0.0, 1.0]` of `rating` across the plotted buckets.
fn rating_x_share(buckets: &[RatingDistributionBucket], rating: i32) -> Option<f32> {
    let n = buckets.len();
    if n == 0 {
        return None;
    }
    let ix = buckets.iter().position(|b| b.contains(rating))?;
    let bucket = &buckets[ix];
    let within = match (bucket.min_rating, bucket.max_rating) {
        (Some(lo), Some(hi)) if hi > lo => {
            ((rating - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0)
        }
        _ => 0.5,
    };
    Some(((ix as f32 + within) / n as f32).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::build_distribution_buckets;
    use std::prelude::rust_2021::test;

    #[test]
    fn nice_axis_max_is_divisible_by_four_and_covers_peak() {
        for peak in [1, 4, 17, 63, 180, 412, 999, 2450] {
            let ceil = nice_axis_max(peak);
            assert!(ceil >= peak, "ceil {ceil} < peak {peak}");
            assert_eq!(ceil % 4, 0, "ceil {ceil} not divisible by 4");
        }
    }

    #[test]
    fn rating_share_is_monotonic_across_tails_and_interior() {
        let buckets = build_distribution_buckets(100, &[(0, 95), (100, 80), (200, 40), (300, 10)]);
        let low = rating_x_share(&buckets, -50).unwrap();
        let mid1 = rating_x_share(&buckets, 25).unwrap();
        let mid2 = rating_x_share(&buckets, 150).unwrap();
        let high = rating_x_share(&buckets, 450).unwrap();
        assert!(low < mid1 && mid1 < mid2 && mid2 < high);
    }

    #[test]
    fn formats_bucket_ranges_in_english() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");
        let low = RatingDistributionBucket {
            min_rating: None,
            max_rating: Some(0),
            count: 5,
        };
        let mid = RatingDistributionBucket {
            min_rating: Some(900),
            max_rating: Some(1000),
            count: 20,
        };
        let high = RatingDistributionBucket {
            min_rating: Some(2400),
            max_rating: None,
            count: 3,
        };
        assert_eq!(bucket_range_label(&low), "Below 0");
        assert_eq!(bucket_range_label(&mid), "900-999");
        assert_eq!(bucket_range_label(&high), "2,400+");
    }
}
