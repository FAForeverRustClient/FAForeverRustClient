//! The overview: the hero with the replay review and the community, what the
//! recommendations are based on, the recommended rail and "learn the basics"
//! (`TrainingHero.tsx` and the hub in `TrainingView.tsx`).

use faf_domain::state::training::{official_map_name, TrainingCommand};
use gpui_kit::component::button::ButtonVariants;

use super::model::{self, Reason};
use super::*;
use crate::theme::Tokens;

/// The hero's side and top inset (the web `clamp(20px, 3vw, 32px)` at the
/// client's usual widths).
const HERO_INSET: f32 = 32.;

impl TrainingView {
    pub(super) fn hub(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        div()
            .flex()
            .flex_col()
            // `.training-hub`: clamp(20px, 3vw, 32px), 32 px on a desktop
            // window.
            .gap(px(32.))
            .child(self.hero(&colors, cx))
            .child(self.recommended(&colors, cx))
            .child(self.basics(&colors, cx))
    }

    fn hero(&self, colors: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let links = &self.training.links;
        let discord = links.discord_url.clone();
        let reviews = if links.replay_review_channel.is_empty() {
            links.discord_url.clone()
        } else {
            links.replay_review_channel.clone()
        };
        let mut actions: Vec<AnyElement> =
            vec![
                ui::button("training-request-review", t("training.hero.requestReview"))
                    .h(px(40.))
                    .primary()
                    .icon(ui::glyph("replays"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send(
                            TrainingCommand::OpenReview {
                                replay_uid: None,
                                local_path: None,
                            },
                            cx,
                        )
                    }))
                    .into_any_element(),
            ];
        if !discord.is_empty() {
            actions.push(
                ui::button("training-open-discord", t("training.hero.openDiscord"))
                    .h(px(40.))
                    .icon(ui::glyph("discord"))
                    .child(external_mark(colors))
                    .tooltip(t("training.hero.openDiscordHint"))
                    .on_click(move |_, _, cx| Self::open_url(&discord, cx))
                    .into_any_element(),
            );
        }
        if !reviews.is_empty() {
            actions.push(
                ui::button("training-past-reviews", t("training.hero.pastReviews"))
                    .h(px(40.))
                    .icon(ui::glyph("discord"))
                    .child(external_mark(colors))
                    .on_click(move |_, _, cx| Self::open_url(&reviews, cx))
                    .into_any_element(),
            );
        }
        div()
            .id("training-hero")
            .flex()
            .flex_col()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .pt(px(HERO_INSET))
                    .px(px(HERO_INSET))
                    .pb(px(24.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight(650.))
                            .text_color(colors.muted)
                            .child(t("training.hero.eyebrow").to_uppercase()),
                    )
                    .child(
                        div()
                            .id("training-hero-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .mt(px(6.))
                            .mb(px(10.))
                            .text_size(px(30.))
                            .line_height(px(34.))
                            .font_weight(FontWeight::BOLD)
                            .child(t("training.hero.title")),
                    )
                    .child(
                        div()
                            .max_w(px(483.))
                            .text_size(px(14.))
                            .line_height(px(22.))
                            .text_color(colors.muted)
                            .child(t("training.hero.lead")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x(colors.space(3))
                            .gap_y(colors.space(2))
                            .mt(px(20.))
                            .children(actions),
                    ),
            )
            .child(self.basis(colors))
    }

    /// What the client knows about the player, which is what makes the rail
    /// more than a random list: the web `training-basis`, a heading line,
    /// the facts strip and the recent maps under it.
    fn basis(&self, colors: &Tokens) -> impl IntoElement {
        let profile = &self.training.profile;
        let unknown = t("training.profile.unknown");
        // (label, value, known)
        let mut rows: Vec<(String, String, bool)> = model::RATING_ORDER
            .iter()
            .filter_map(|&mode| {
                let rating = profile.ratings.get(mode)?;
                let label = if mode == "global" {
                    t("training.profile.global")
                } else {
                    mode.to_string()
                };
                Some((label, rating.to_string(), true))
            })
            .collect();
        if rows.is_empty() {
            rows.push(match profile.rating {
                Some(rating) => (t("training.profile.rating"), rating.to_string(), true),
                None => (t("training.profile.rating"), unknown.clone(), false),
            });
        }
        rows.push(if profile.game_modes.is_empty() {
            (t("training.profile.modes"), unknown.clone(), false)
        } else {
            (
                t("training.profile.modes"),
                profile
                    .game_modes
                    .iter()
                    .take(4)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" \u{00b7} "),
                true,
            )
        });
        let maps: Vec<String> = profile
            .maps
            .iter()
            .take(3)
            .map(|map| official_map_name(map).unwrap_or(map).to_string())
            .collect();
        let basis = if profile.games_seen == 0 {
            t("training.profile.noGames")
        } else {
            t_count("training.profile.basis", i64::from(profile.games_seen))
        };
        let label = |text: String| {
            div()
                .mb(px(3.))
                .text_size(px(11.))
                .font_weight(FontWeight(650.))
                .text_color(colors.subtle)
                .child(text.to_uppercase())
        };
        let facts = div()
            .id("training-basis-facts")
            .role(Role::List)
            .flex()
            .flex_wrap()
            .gap_y(colors.space(3))
            .children(
                rows.into_iter()
                    .enumerate()
                    .map(|(index, (name, value, known))| {
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .when(index > 0, |fact| {
                                fact.px(colors.space(4))
                                    .border_l_1()
                                    .border_color(colors.border)
                            })
                            .when(index == 0, |fact| fact.pr(colors.space(4)))
                            .child(label(name))
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .map(|value_line| {
                                        if known {
                                            value_line
                                                .text_size(px(15.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(colors.text)
                                        } else {
                                            value_line
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(colors.muted)
                                        }
                                    })
                                    .child(value),
                            )
                    }),
            );
        let recent_maps = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(6.))
            .child(label(t("training.profile.maps")).mb(px(0.)))
            .child(if maps.is_empty() {
                div()
                    .text_size(px(13.))
                    .text_color(colors.muted)
                    .child(unknown)
            } else {
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .children(maps.into_iter().map(|map| {
                        div()
                            .max_w(px(260.))
                            .px(px(10.))
                            .py(px(3.))
                            .truncate()
                            .text_size(px(13.))
                            .bg(colors.surface_raised)
                            .border_1()
                            .border_color(colors.border)
                            .rounded(colors.radius("md"))
                            .child(map)
                    }))
            });
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .pt(px(16.))
            .px(px(HERO_INSET))
            .pb(px(20.))
            .border_t_1()
            .border_color(colors.border)
            .bg(colors.bg.blend(colors.surface.opacity(0.55)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .justify_between()
                    .gap_x(colors.space(4))
                    .gap_y(px(4.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight(650.))
                            .text_color(colors.muted)
                            .child(t("training.profile.title").to_uppercase()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(basis),
                    ),
            )
            .child(facts)
            .child(recent_maps)
    }

    fn reason_text(reason: Option<Reason>) -> Option<String> {
        Some(match reason? {
            Reason::Rating(rating, None) => {
                t_args("training.reason.rating", &[("rating", &rating.to_string())])
            }
            Reason::Rating(rating, Some(mode)) => t_args(
                "training.reason.ratingIn",
                &[("mode", &mode), ("rating", &rating.to_string())],
            ),
            Reason::Map(map) => t_args("training.reason.map", &[("map", &map)]),
            Reason::Mode(mode) => t_args("training.reason.mode", &[("mode", &mode)]),
        })
    }

    fn recommended(&self, colors: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let recommended: Vec<&TrainingResource> = self
            .training
            .recommended
            .iter()
            .filter_map(|id| self.training.resource(id))
            .collect();
        let pending = self.loading()
            || (self.training.status == TrainingStatus::Ready && self.replay_scan_pending);
        let body = if recommended.is_empty() {
            let text = if self.loading() {
                t("training.loading")
            } else if pending {
                t("training.recommended.pending")
            } else {
                t("training.recommended.empty")
            };
            ui::state_line("training-recommended-state", text, colors)
                .child(
                    ui::button("training-browse", t("training.recommended.browse")).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.set_section(Section::Library, window, cx)
                        }),
                    ),
                )
                .into_any_element()
        } else {
            // One row: the rail shows what fits and the library has the rest.
            let columns = self.columns_hint;
            let cards = recommended
                .into_iter()
                .take(columns)
                .map(|resource| {
                    let reason = Self::reason_text(model::recommendation_reason(
                        resource,
                        &self.training.profile,
                    ));
                    self.card("rail", resource, reason, None, colors)
                        .into_any_element()
                })
                .collect();
            Self::grid(columns, cards, colors).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(ui::section_head(t("training.recommended.title"), colors))
            .child(body)
    }

    fn basics(&self, colors: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = match self.columns_hint {
            0..=2 => 1,
            3..=5 => 2,
            _ => 4,
        };
        // A hint of h columns means the workspace is under (h + 1) * 212 px
        // wide (`TrainingView::columns`), so no tile is wider than this;
        // in steps of 320 px, so resizing rarely decodes the pictures again.
        let widest = ((self.columns_hint + 1) as f32 * 212. / columns as f32 / 320.).ceil() * 320.;
        let bound = size(px(widest.max(640.)), px(widest.max(640.) * 9. / 16.));
        let tiles = TrainingTopic::BASICS
            .iter()
            .enumerate()
            .map(|(index, &topic)| {
                let count = self
                    .training
                    .resources
                    .iter()
                    .filter(|entry| entry.topics.contains(&topic))
                    .count();
                let name = t(&model::topic_key(topic));
                let figure = count.to_string();
                let unit = t_count("training.basics.entries", count as i64);
                let art = self
                    .basics_art
                    .iter()
                    .find(|(held, _)| *held == topic)
                    .map(|(_, bytes)| *bytes);
                let press = self.action(cx, move |this, window, cx| {
                    // A fresh query holding only the topic, so the library
                    // shows exactly what this tile counted.
                    this.set_query(
                        TrainingQuery {
                            topic: Some(topic),
                            ..Default::default()
                        },
                        window,
                        cx,
                    );
                    this.set_section(Section::Library, window, cx);
                });
                ui::pressable(
                    ("training-basic", index),
                    format!("{name}, {figure} {unit}"),
                    colors,
                    press,
                )
                .relative()
                .w_full()
                .aspect_ratio(16. / 9.)
                .overflow_hidden()
                .border_color(colors.border)
                .bg(colors.color("picture-backdrop"))
                .when_some(art, |tile, art| {
                    tile.child(
                        crate::http::pictures::bundled_within(art, ImageFormat::Webp, bound)
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .when(self.basics_art.is_empty(), |tile| {
                    tile.child(
                        div()
                            .p(colors.space(3))
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                })
                .child({
                    let backdrop = colors.color("picture-backdrop");
                    let on_picture = colors.color("on-picture");
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .flex()
                        .items_end()
                        .justify_between()
                        .gap(colors.space(3))
                        .px(colors.space(3))
                        .pt(px(28.))
                        .pb(px(12.))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(backdrop.opacity(0.), 0.),
                            linear_color_stop(backdrop.opacity(0.9), 1.),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(on_picture.opacity(0.9))
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(t(&model::topic_hint_key(topic))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(on_picture)
                                        .child(figure),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(on_picture.opacity(0.62))
                                        .child(unit),
                                ),
                        )
                })
                .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(ui::section_head(t("training.basics.title"), colors))
            .child(Self::grid(columns, tiles, colors))
    }
}

/// The small mark after a label that says the button leaves the client
/// (`.training-hero-external`).
fn external_mark(colors: &Tokens) -> impl IntoElement {
    ui::icon("external", 12.).text_color(colors.subtle)
}
