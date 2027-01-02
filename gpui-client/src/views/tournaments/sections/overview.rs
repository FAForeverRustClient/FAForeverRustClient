use std::collections::{BTreeMap, HashSet};

use faf_domain::state::tourney::{
    BracketKind, BracketSide, Competition, FfaMode, Formation, MatchPlan, MatchStatus,
    QualifierKind, TourneyCategory, TourneyMatch, TourneyStatus,
};

use gpui_kit::component::button::ButtonVariants;

use super::super::super::site::rich_document;
use super::prose::{as_typed, picture_box, take_pictures};
use super::*;
use crate::i18n::{t_args, t_count, t_plural};
use crate::theme::icon;
use faf_domain::state::AppState;

pub(super) fn render(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    cx: &Context<TournamentsView>,
) -> Div {
    let colors = d.colors;
    let base = &state.asset_base;
    // The results share the width with the column beside them.
    let beside = if d.narrow {
        px(0.)
    } else {
        (d.width * 0.34).clamp(px(260.), px(400.)) + colors.space(4)
    };
    let main_context = DetailContext {
        width: d.width - beside,
        ..*d
    };
    let mut main = stack(colors).gap(colors.space(4));
    if event.imported {
        main = main.child(
            page_panel(colors)
                .child(panel_label(
                    "tourney-imported",
                    t("tournaments.overview.importedHeading"),
                    colors,
                ))
                .child(muted(t("tournaments.overview.importedBody"), colors))
                .children(shared::https_url(&event.source_url).map(|url| {
                    actions(colors).child(
                        button(
                            "tourney-import-source",
                            t("tournaments.overview.viewOnChallonge"),
                        )
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                })),
        );
    }
    // Streamer mode keeps results back, and this is the biggest of them.
    if !d.display.streamer {
        for (division, label, champion) in champions(event) {
            main = main.child(champion_panel(division, label, champion, colors));
        }
    }
    if let Some(post) = event
        .news
        .first()
        .filter(|_| event.status != TourneyStatus::Finished)
    {
        let tone = if post.important {
            colors.warn
        } else {
            colors.accent
        };
        let ink = if post.important {
            colors.color("warn-text")
        } else {
            colors.accent
        };
        // The one block that changes from visit to visit, so the one in colour.
        main = main.child(
            panel(colors)
                .px(px(20.))
                .py(px(14.))
                .rounded(colors.radius("lg"))
                .border_color(tone.opacity(0.4))
                .bg(colors.surface.blend(tone.opacity(0.08)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(colors.space(2))
                        .h(px(28.))
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .child(
                            heading(
                                "tourney-overview-news",
                                t("tournaments.overview.latestNews"),
                            )
                            .text_color(ink),
                        )
                        .children(
                            post.at
                                .map(|when| muted(present::date(Some(when), true), colors)),
                        )
                        .child(div().flex_1())
                        .child(
                            jump(
                                "tourney-overview-all-news",
                                "tournaments.overview.allNews",
                                Section::News,
                                cx,
                            )
                            .ghost()
                            .h(px(28.))
                            .text_size(px(12.))
                            .icon(crate::theme::icon("arrowRight").size(px(14.))),
                        ),
                )
                .child(
                    div()
                        .max_w(px(READING_WIDTH))
                        .text_size(px(14.))
                        .line_height(relative(1.55))
                        .child(rich_document(
                            "tourney-overview-news-body",
                            &as_typed(&post.body),
                            base,
                        )),
                ),
        );
    }
    if matches!(
        event.status,
        TourneyStatus::Running | TourneyStatus::Finished
    ) {
        // A running score is not masked, so streamer mode leaves the card out.
        let live = live_matches(event);
        if !live.is_empty() && !d.display.streamer {
            main = main.child(
                page_panel(colors)
                    .child(panel_label(
                        "tourney-live-matches",
                        t("tournaments.overview.nowPlaying"),
                        colors,
                    ))
                    .child(result_rows(
                        "tourney-live",
                        event,
                        live,
                        state,
                        &main_context,
                    )),
            );
        }
        let recent = recent_results(event);
        main = main.child(
            page_panel(colors)
                .child(
                    actions(colors)
                        .child(
                            panel_label(
                                "tourney-recent-results",
                                t("tournaments.overview.recentResults"),
                                colors,
                            )
                            .flex_1(),
                        )
                        .when(!recent.is_empty(), |row| {
                            row.child(
                                jump(
                                    "tourney-overview-matches",
                                    "tournaments.section.matches",
                                    Section::Matches,
                                    cx,
                                )
                                .ghost()
                                .icon(crate::theme::icon("arrowRight").size(px(14.))),
                            )
                        }),
                )
                .child(if recent.is_empty() {
                    muted(t("tournaments.overview.noResults"), colors)
                } else {
                    result_rows("tourney-recent", event, recent, state, &main_context)
                }),
        );
    }
    main = main.child(format_panel(event, d, cx));
    let gallery = event
        .desc_images
        .iter()
        .filter(|file| {
            let path = format!("/desc-images/{file}");
            ![
                &event.description,
                &event.rewards,
                &event.sponsors,
                &event.lobby_options,
                &event.mods,
            ]
            .iter()
            .any(|field| field.contains(&path))
        })
        .filter_map(|file| shared::asset_url(base, &format!("/desc-images/{file}")));
    if !event.lobby_options.trim().is_empty() || !event.mods.trim().is_empty() {
        main = main.child(
            page_panel(colors)
                .child(panel_label(
                    "tourney-game-setup",
                    t("tournaments.overview.gameSetup"),
                    colors,
                ))
                .child(
                    div()
                        .flex()
                        .gap(colors.space(3))
                        .when(d.narrow, |cells| cells.flex_col())
                        .children(
                            [
                                (
                                    "tourney-lobby-options",
                                    "tournaments.overview.lobbyOptions",
                                    &event.lobby_options,
                                ),
                                (
                                    "tourney-required-mods",
                                    "tournaments.overview.mods",
                                    &event.mods,
                                ),
                            ]
                            .into_iter()
                            .filter(|(_, _, source)| !source.trim().is_empty())
                            .map(|(id, title, source)| {
                                stack(colors)
                                    .flex_1()
                                    .p(colors.space(3))
                                    .rounded(colors.radius("sm"))
                                    .border_1()
                                    .border_color(colors.border)
                                    .child(
                                        heading((id, 0usize), t(title))
                                            .text_size(px(12.))
                                            .text_color(colors.muted),
                                    )
                                    .child(rich_document(id, source, base))
                            }),
                        ),
                ),
        );
    }
    if !event.description.trim().is_empty() {
        main = main.child(
            page_panel(colors)
                .px(px(24.))
                .pt(px(20.))
                .pb(px(26.))
                .gap(px(14.))
                .child(
                    panel_label(
                        "tourney-briefing",
                        t("tournaments.overview.briefing"),
                        colors,
                    )
                    .text_size(px(20.))
                    .line_height(px(28.)),
                )
                .child(
                    // Long lines are what makes a long text hard to read.
                    div()
                        .max_w(px(READING_WIDTH))
                        .text_size(px(15.))
                        .line_height(relative(1.6))
                        .child(rich_document(
                            "tourney-briefing-body",
                            &as_typed(&event.description),
                            base,
                        )),
                ),
        );
    }
    let mut gallery = gallery.peekable();
    if gallery.peek().is_some() {
        main = main.child(actions(colors).children(gallery.map(|url| {
            crate::http::pictures::img(SharedString::from(url))
                .w(px(160.))
                .h(px(112.))
                .object_fit(ObjectFit::Contain)
                .rounded(colors.radius("sm"))
                .bg(colors.surface_raised)
        })));
    }
    let mut aside = stack(colors).gap(colors.space(4));
    if event.feeds_into.is_some() || !event.qualifiers.is_empty() {
        aside = aside.child(
            page_panel(colors)
                .child(panel_label(
                    "tourney-qualification",
                    t("tournaments.overview.qualification"),
                    colors,
                ))
                .children(event.feeds_into.as_ref().map(|feeds| {
                    div().child(t_args(
                        if feeds.rule.kind == QualifierKind::Points {
                            "tournaments.overview.feedsIntoPoints"
                        } else {
                            "tournaments.overview.feedsIntoTop"
                        },
                        &[
                            ("count", &feeds.rule.n.to_string()),
                            ("name", &feeds.parent_name),
                        ],
                    ))
                }))
                .when(!event.qualifiers.is_empty(), |p| {
                    p.child(muted(t("tournaments.overview.drawsFrom"), colors))
                })
                .children(event.qualifiers.iter().map(|q| {
                    div()
                        .child(q.name.clone())
                        .when(!q.qualified.is_empty(), |p| {
                            p.child(muted(q.qualified.join(", "), colors))
                        })
                })),
        );
    }
    if let Some(proposal) = event.proposal.as_ref().filter(|proposal| {
        event.published
            && !proposal.credit.is_empty()
            && proposal
                .state
                .is_none_or(|phase| phase == faf_domain::state::tourney::ProposalState::Taken)
    }) {
        aside = aside.child(muted(
            t_args("tournaments.proposal.credit", &[("name", &proposal.credit)]),
            colors,
        ));
    }
    let total = event.prize.map(present::prize_text).unwrap_or_default();
    if !event.rewards.trim().is_empty() || !total.is_empty() {
        let (groups, notes) = super::rewards::split(&event.rewards, &total);
        if !groups.is_empty() || !notes.is_empty() || !total.is_empty() {
            let (notes, pictures) = take_pictures(&notes);
            let notes = notes.trim();
            // With no placement to lead, what is written is the reward itself.
            let plain = groups.is_empty();
            aside = aside.child(
                page_panel(colors)
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(colors.space(3))
                            .child(
                                panel_label(
                                    "tourney-rewards",
                                    t("tournaments.overview.rewards"),
                                    colors,
                                )
                                .flex_1(),
                            )
                            .when(!total.is_empty(), |row| {
                                row.child(
                                    div()
                                        .text_size(px(20.))
                                        .line_height(px(26.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(colors.color("league-gold"))
                                        .child(total),
                                )
                            }),
                    )
                    .children(groups.into_iter().enumerate().map(|(index, group)| {
                        reward_group(index, group, base, colors).when(index > 0, |group| {
                            group
                                .mt(px(4.))
                                .pt(px(16.))
                                .border_t_1()
                                .border_color(colors.border_strong)
                        })
                    }))
                    .when(!notes.is_empty(), |p| {
                        p.child(
                            div()
                                .line_height(relative(1.5))
                                .map(|text| {
                                    if plain {
                                        text.text_size(px(14.))
                                    } else {
                                        text.pt(px(12.))
                                            .border_t_1()
                                            .border_color(colors.border)
                                            .text_size(px(12.))
                                            .text_color(colors.muted)
                                    }
                                })
                                .child(rich_document(
                                    "tourney-reward-description",
                                    &as_typed(notes),
                                    base,
                                )),
                        )
                    })
                    .children(reward_pictures("notes", &pictures, base, colors)),
            );
        }
    }
    if !event.sponsors.trim().is_empty() {
        let (text, logos) = take_pictures(&event.sponsors);
        aside = aside.child(
            page_panel(colors)
                .child(quiet_label(
                    "tourney-sponsors",
                    t("tournaments.overview.sponsors"),
                    colors,
                ))
                .when(!logos.is_empty(), |p| {
                    // One sponsor has the width of the card, several share it.
                    let wide = logos.len() == 1;
                    p.child(div().flex().flex_wrap().gap(colors.space(3)).children(
                        logos.iter().enumerate().filter_map(|(index, logo)| {
                            picture_box(
                                ("tourney-sponsor-logo", index),
                                logo,
                                if wide {
                                    size(px(360.), px(130.))
                                } else {
                                    size(px(160.), px(88.))
                                },
                                base,
                            )
                        }),
                    ))
                })
                .when(!text.trim().is_empty(), |p| {
                    let text = text.trim();
                    let note = div().min_w_0().child(rich_document(
                        "tourney-sponsors-text",
                        &as_typed(text),
                        base,
                    ));
                    // A sponsor without a picture has only the name to be seen
                    // by, so the name is set as large as a picture would be.
                    p.child(if logos.is_empty() && text.chars().count() <= 160 {
                        note.px(px(16.))
                            .py(px(18.))
                            .rounded(colors.radius("md"))
                            .border_1()
                            .border_color(colors.border_strong)
                            .bg(colors.text.opacity(0.05))
                            .text_size(px(18.))
                            .line_height(px(27.))
                            .font_weight(FontWeight::SEMIBOLD)
                    } else {
                        note.text_size(px(13.))
                    })
                }),
        );
    }
    if !event.series_name.is_empty() {
        aside = aside.child(
            page_panel(colors)
                .child(quiet_label(
                    "tourney-series-panel",
                    t("tournaments.overview.series"),
                    colors,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(colors.space(1))
                        .child(t("tournaments.overview.partOfSeriesBefore"))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(event.series_name.clone()),
                        )
                        .child(t("tournaments.overview.partOfSeriesAfter")),
                )
                .children(event.series_id.clone().map(|series_id| {
                    actions(colors).child(
                        button(
                            "tourney-series-editions",
                            t("tournaments.overview.allEditions"),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.open_page(SitePage::Series(Some(series_id.clone())), cx)
                        })),
                    )
                })),
        );
    }
    let official = (event.category == TourneyCategory::Official).then_some([
        ("art33adc81d9f78", "tournaments.links.payout"),
        ("art8f783c6882c5", "tournaments.links.rules"),
        ("art7e0d7816a012", "tournaments.links.conduct"),
    ]);
    aside = aside.child(
        page_panel(colors)
            .child(quiet_label(
                "tourney-overview-links",
                t("tournaments.links.title"),
                colors,
            ))
            .child(
                div().flex().flex_col().min_w_0().children(
                    std::iter::once((None, "tournaments.site.faq"))
                        .chain(
                            official
                                .into_iter()
                                .flatten()
                                .map(|(id, key)| (Some(id), key)),
                        )
                        .enumerate()
                        .map(|(index, (id, key))| link_row(index, id, key, colors, cx)),
                ),
            ),
    );
    div()
        .flex()
        .items_start()
        .gap(colors.space(4))
        .when(d.narrow, |p| p.flex_col())
        .child(if d.narrow {
            main.w_full()
        } else {
            main.flex_1()
        })
        .child(aside.when(d.narrow, |p| p.w_full()).when(!d.narrow, |p| {
            p.w(relative(0.34))
                .min_w(px(260.))
                .max_w(px(400.))
                .flex_none()
        }))
}

/// The title of a panel one looks up rather than reads.
fn quiet_label(id: &'static str, label: String, colors: &Tokens) -> Stateful<Div> {
    heading(id, label)
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(colors.muted)
}

/// The avatars that are won, each on a plate of the same size: they are 40 by
/// 20 pixels, and blown up further they only get blurred.
fn reward_pictures(
    id: &str,
    pictures: &[super::prose::Picture],
    base: &str,
    colors: &Tokens,
) -> Option<Div> {
    (!pictures.is_empty()).then(|| {
        div()
            .flex()
            .flex_wrap()
            .flex_none()
            .max_w_full()
            .gap(px(6.))
            .children(pictures.iter().enumerate().filter_map(|(index, source)| {
                picture_box(
                    SharedString::from(format!("tourney-reward-picture-{id}-{index}")),
                    source,
                    size(px(56.), px(28.)),
                    base,
                )
                .map(|picture| {
                    div()
                        .flex_none()
                        .p(px(5.))
                        .rounded(colors.radius("md"))
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.surface)
                        .child(picture)
                })
            }))
    })
}

/// The rewards of one bracket: its name with the avatar that goes with it, then
/// its places. Several brackets share the same columns, so their sums compare.
fn reward_group(index: usize, group: rewards::RewardGroup, base: &str, colors: &Tokens) -> Div {
    let titled = !group.title.is_empty() || !group.pictures.is_empty();
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .when(titled || !group.note.is_empty(), |panel| {
            panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(3))
                    .pb(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(!group.title.is_empty(), |text| {
                                text.child(
                                    heading(("tourney-reward-group", index), group.title)
                                        .text_size(px(14.))
                                        .line_height(px(20.)),
                                )
                            })
                            .when(!group.note.is_empty(), |text| {
                                text.child(
                                    muted(group.note.clone(), colors)
                                        .text_size(px(12.))
                                        .line_height(px(17.)),
                                )
                            }),
                    )
                    .children(reward_pictures(
                        &format!("group-{index}"),
                        &group.pictures,
                        base,
                        colors,
                    )),
            )
        })
        .children(
            group
                .places
                .into_iter()
                .enumerate()
                .map(|(row, reward)| reward_row(index * 100 + row, reward, base, colors)),
        )
}

/// One placement: the place, what it wins, and the money in a column of its own.
/// Every row is built alike, whether an event gives money, an avatar or both.
fn reward_row(index: usize, reward: rewards::Reward, base: &str, colors: &Tokens) -> Div {
    let medal = match (reward.top, reward.place) {
        (false, 1) => colors.color("league-gold"),
        (false, 2) => colors.color("league-silver"),
        (false, 3) => colors.color("league-bronze"),
        _ => colors.subtle,
    };
    let first = !reward.top && reward.place == 1;
    let number = reward.place.to_string();
    let place = if reward.top {
        t_args("tournaments.overview.rewardTop", &[("count", &number)])
    } else {
        number.clone()
    };
    let money_only = reward.rest.trim().is_empty();
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .min_h(px(42.))
        .px(px(8.))
        .py(px(6.))
        .rounded(colors.radius("md"))
        .when(first, |row| row.bg(medal.opacity(0.08)))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .min_w(px(28.))
                .h(px(28.))
                .px(px(6.))
                .border_1()
                .border_color(medal.opacity(0.45))
                .bg(medal.opacity(0.16))
                .text_color(medal)
                .text_size(px(13.))
                .rounded(colors.radius("sm"))
                .font_weight(FontWeight::BOLD)
                .child(place),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_size(px(13.))
                .line_height(px(18.))
                .map(|text| {
                    if money_only && !reward.top {
                        text.text_color(colors.muted).child(t_args(
                            "tournaments.overview.rewardPlace",
                            &[("place", &number)],
                        ))
                    } else if money_only {
                        text
                    } else {
                        text.child(rich_document(
                            ("tourney-reward-place", index),
                            &reward.rest,
                            base,
                        ))
                    }
                }),
        )
        .children(reward_pictures(
            &format!("place-{index}"),
            &reward.pictures,
            base,
            colors,
        ))
        .when(!reward.cash.is_empty(), |row| {
            row.child(
                div()
                    .flex_none()
                    .min_w(px(56.))
                    .text_right()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(first, |cash| cash.text_color(medal))
                    .child(reward.cash),
            )
        })
}

fn link_row(
    index: usize,
    article: Option<&'static str>,
    key: &'static str,
    colors: &Tokens,
    cx: &Context<TournamentsView>,
) -> Stateful<Div> {
    let label = t(key);
    let accent = colors.accent;
    let activate = move |this: &mut TournamentsView, cx: &mut Context<TournamentsView>| {
        this.open_page(SitePage::Faq(article.map(str::to_owned)), cx);
    };
    let weak = cx.weak_entity();
    div()
        .id(key)
        .role(Role::Button)
        .aria_label(label.clone())
        .focusable()
        .tab_stop(true)
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .gap(colors.space(3))
        .py(px(10.))
        .when(index > 0, |row| {
            row.border_t_1().border_color(colors.border)
        })
        .text_size(px(13.))
        .cursor_pointer()
        .hover(move |style| style.text_color(accent))
        .focus_visible(move |style| style.text_color(accent).underline())
        .child(div().flex_1().min_w_0().child(label))
        .child(
            icon("chevronRight")
                .size(px(14.))
                .flex_none()
                .text_color(colors.subtle),
        )
        .on_click(cx.listener(move |this, _, _, cx| activate(this, cx)))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
            if !event.is_held
                && !event.keystroke.modifiers.modified()
                && matches!(event.keystroke.key.as_str(), "enter" | "space")
            {
                activate(this, cx);
                cx.stop_propagation();
            }
        }))
        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
            let _ = weak.update(cx, activate);
        })
}

/// The longest line of running text.
const READING_WIDTH: f32 = 760.;

/// One fact of the format: what it is called, small, and what it is, large.
fn format_cell(label: String, value: String, more: Option<String>, colors: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(3.))
        .child(muted(label, colors).text_size(px(12.)).line_height(px(16.)))
        .child(
            div()
                .text_size(px(15.))
                .line_height(px(21.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(value),
        )
        .children(more.map(|more| muted(more, colors).text_size(px(12.)).line_height(px(17.))))
}

/// A titled list: what each line is on the left, its value on the right. A line
/// without a value is a sentence of its own.
/// How many rows a list of facts shows before the rest is folded away.
const FACT_ROWS: usize = 5;

fn fact_list(
    key: &'static str,
    rows: Vec<(String, String)>,
    d: &DetailContext<'_>,
    cx: &App,
) -> Div {
    let colors = d.colors;
    let hidden = rows.len().saturating_sub(FACT_ROWS);
    let open = d.toggled(key, cx);
    let shown = if open { rows.len() } else { FACT_ROWS };
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(
            muted(t(key), colors)
                .text_size(px(12.))
                .line_height(px(16.))
                .mb(px(4.)),
        )
        .children(
            rows.into_iter()
                .take(shown)
                .enumerate()
                .map(|(index, (name, value))| {
                    div()
                        .flex()
                        .items_baseline()
                        .gap(colors.space(3))
                        .py(px(5.))
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .when(index > 0, |row| {
                            row.border_t_1().border_color(colors.border)
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(value.is_empty(), |name| name.text_color(colors.muted))
                                .child(name),
                        )
                        .when(!value.is_empty(), |row| {
                            row.child(
                                div()
                                    .flex_none()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(value),
                            )
                        })
                }),
        )
        .children(d.more(key, hidden, open))
}

/// The days of the event, one to a line, the first with its starting time.
fn schedule_rows(event: &Tourney) -> Vec<(String, String)> {
    use crate::datetime::{days_from_civil, time, weekday_short};
    present::event_days(&event.event_days)
        .into_iter()
        .enumerate()
        .map(|(index, day)| {
            let number = |range| {
                day.get(range)
                    .and_then(|part: &str| part.parse::<i64>().ok())
            };
            let weekday = (number(0..4).zip(number(5..7)).zip(number(8..10)))
                .map(|((year, month), date)| days_from_civil(year, month as u32, date as u32))
                // The first day of the count was a Thursday.
                .map(|days| weekday_short((days + 4).rem_euclid(7) as u32));
            let date = present::event_days_label(&[day]);
            (
                weekday.map_or_else(|| date.clone(), |weekday| format!("{weekday}, {date}")),
                event
                    .event_date
                    .filter(|_| index == 0)
                    .map_or_else(String::new, |at| time(i64::from(at))),
            )
        })
        .collect()
}

/// The format in columns with a rule between them: who plays how, how long the
/// matches are, and on which days. Below each other where there is no room.
fn format_panel(event: &Tourney, d: &DetailContext<'_>, cx: &App) -> Div {
    let (narrow, colors) = (d.narrow_rules, d.colors);
    let mut facts = div().flex().flex_col().min_w_0().gap(px(14.)).children(
        format_cells(event)
            .into_iter()
            .map(|(label, value)| format_cell(t(label), value, None, colors)),
    );
    // Who may enter and how many fit: questions until it has begun.
    for (label, value) in [
        (
            "tournaments.section.players",
            if event.status == TourneyStatus::Signup {
                present::field_limits(
                    event.competition == Competition::FreeForAll || event.team_size == 1,
                    event.min_teams,
                    event.max_teams,
                )
            } else {
                String::new()
            },
        ),
        (
            "tournaments.overview.ratingRequirements",
            present::rating_line(&event.rating),
        ),
    ] {
        if !value.is_empty() {
            facts = facts.child(format_cell(t(label), value, None, colors));
        }
    }
    if event.stop_at_alive > 0 {
        let progress = if event.early_finish.is_some() {
            Some(t("tournaments.overview.stopAtReached"))
        } else {
            stop_at_remaining(event).map(|left| {
                if left == 0 {
                    t("tournaments.overview.stopAtLast")
                } else {
                    t_count("tournaments.overview.stopAtToGo", i64::from(left))
                }
            })
        };
        facts = facts.child(format_cell(
            t("tournaments.overview.endsEarly"),
            t_count(
                "tournaments.overview.stopAtLine",
                i64::from(event.stop_at_alive),
            ),
            progress,
            colors,
        ));
    }
    let lists = [
        ("tournaments.overview.matchFormat", match_plan(event)),
        ("tournaments.overview.schedule", schedule_rows(event)),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .map(|(label, rows)| fact_list(label, rows, d, cx));
    let strip = div()
        .flex()
        .when(narrow, |strip| strip.flex_col().gap(px(14.)))
        .children(
            std::iter::once(facts)
                .chain(lists)
                .enumerate()
                .map(|(index, column)| {
                    if narrow {
                        return column.when(index > 0, |column| {
                            column.pt(px(14.)).border_t_1().border_color(colors.border)
                        });
                    }
                    column.flex_1().when(index > 0, |column| {
                        column
                            .ml(px(22.))
                            .pl(px(22.))
                            .border_l_1()
                            .border_color(colors.border_strong)
                    })
                }),
        );
    page_panel(colors)
        .child(quiet_label(
            "tourney-overview-format",
            t("tournaments.overview.tournamentFormat"),
            colors,
        ))
        .child(strip)
}

/// The event's format as up to two facts: who plays and how the field is cut
/// down. An import carries none of these apart,
/// so it is the one line it has. The web client's `formatCells`.
fn format_cells(event: &Tourney) -> Vec<(&'static str, String)> {
    if event.imported {
        let mut parts = vec![t("tournaments.overview.imported")];
        if !event.imported_type.trim().is_empty() {
            parts.push(event.imported_type.trim().to_owned());
        }
        if event.standings_only {
            parts.push(t("tournaments.overview.resultsOnly"));
        }
        return vec![("tournaments.overview.format", parts.join(" · "))];
    }
    let mut cells = Vec::new();
    match &event.ffa {
        Some(ffa) if event.competition == Competition::FreeForAll => {
            let size = if event.team_size == 1 {
                t("tournaments.overview.ffaSolo")
            } else {
                t_args(
                    "tournaments.overview.ffaTeams",
                    &[("size", &event.team_size.to_string())],
                )
            };
            let lobby = t_args(
                "tournaments.overview.ffaPerLobby",
                &[("count", &ffa.per_match.to_string())],
            );
            cells.push(("tournaments.overview.format", format!("{size} · {lobby}")));
            cells.push((
                "tournaments.section.bracket",
                t(if ffa.mode == FfaMode::Points {
                    "tournaments.overview.ffaPoints"
                } else {
                    "tournaments.overview.ffaKnockout"
                }),
            ));
        }
        _ => {
            let formation = if event.premade_teams {
                "tournaments.overview.formationPremade"
            } else {
                match event.formation {
                    Formation::Solo => "tournaments.overview.formationSolo",
                    Formation::Open => "tournaments.overview.formationOpen",
                    Formation::Draft => "tournaments.overview.formationDraft",
                }
            };
            let size = event.team_size;
            cells.push((
                "tournaments.overview.format",
                if size == 1 {
                    "1v1".to_owned()
                } else {
                    format!("{size}v{size} · {}", t(formation))
                },
            ));
            cells.push((
                "tournaments.section.bracket",
                t(match event.bracket_kind {
                    BracketKind::Single => "tournaments.bracketKind.single",
                    BracketKind::Double => "tournaments.bracketKind.double",
                    BracketKind::Swiss => "tournaments.bracketKind.swiss",
                }),
            ));
        }
    }
    cells
}

/// How many eliminations are left before a declared early stop ends the
/// event; none unless the event is running with a stop set. The web client's
/// `stopAtRemaining`, counting the teams still in as the service does.
fn stop_at_remaining(event: &Tourney) -> Option<i32> {
    if event.stop_at_alive <= 0 || event.status != TourneyStatus::Running {
        return None;
    }
    let alive = event.teams.iter().filter(|team| !team.eliminated).count() as i32;
    Some((alive - event.stop_at_alive).max(0))
}

/// The champion panels: one per division for a Swiss in divisions, the top
/// division first, otherwise the event's one champion.
fn champions(event: &Tourney) -> Vec<(i32, String, String)> {
    let divisions = bracket::swiss_divisions(event);
    if divisions > 0 {
        return (1..=divisions)
            .filter_map(|division| {
                let own = bracket::division_event(event, division);
                let champion = own.champion_team_id.as_deref()?;
                Some((
                    division,
                    t_args(
                        "tournaments.overview.divisionChampion",
                        &[("division", &bracket::division_label(division))],
                    ),
                    name_of(&own, Some(champion)),
                ))
            })
            .collect();
    }
    event
        .champion_team_id
        .as_deref()
        .map(|champion| {
            (
                0,
                t("tournaments.overview.champion"),
                name_of(event, Some(champion)),
            )
        })
        .into_iter()
        .collect()
}

/// The matches under way, at most four: the overview says that something is on,
/// the bracket says everything.
fn live_matches(event: &Tourney) -> Vec<&TourneyMatch> {
    if event.status != TourneyStatus::Running {
        return Vec::new();
    }
    let mut rows = event
        .matches
        .iter()
        .filter(|row| row.status == MatchStatus::Live)
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| (std::cmp::Reverse(row.round), row.index));
    rows.truncate(4);
    rows
}

/// The eight latest results, the final first.
fn recent_results(event: &Tourney) -> Vec<&TourneyMatch> {
    let mut rows = event
        .matches
        .iter()
        .filter(|row| row.status == MatchStatus::Done)
        .collect::<Vec<_>>();
    matches::sort_latest_first(event, &mut rows);
    rows.truncate(8);
    rows
}

/// Who won, as the first thing on the page once it is known.
fn champion_panel(division: i32, label: String, champion: String, colors: &Tokens) -> Div {
    let gold = colors.color("league-gold");
    page_panel(colors)
        .flex_row()
        .items_center()
        .gap(colors.space(4))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(48.))
                .rounded(colors.radius("lg"))
                .bg(gold.opacity(0.14))
                .child(icon("trophy").size(px(24.)).text_color(gold)),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(
                    heading(("tourney-overview-champion", division as usize), label)
                        .text_size(px(12.))
                        .text_color(colors.muted),
                )
                .child(
                    div()
                        .text_size(px(20.))
                        .line_height(px(28.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(champion),
                ),
        )
}

/// Matches by round, in the lines the bracket has for them. A free-for-all has
/// no two sides to put around a score and keeps its own.
fn result_rows(
    key: &str,
    event: &Tourney,
    entries: Vec<&TourneyMatch>,
    state: &TourneyState,
    d: &DetailContext<'_>,
) -> Div {
    if entries
        .iter()
        .all(|entry| entry.bracket != BracketSide::FreeForAll)
    {
        let mut rounds: Vec<(String, Vec<&TourneyMatch>)> = Vec::new();
        for entry in entries {
            let mut round = result_round_label(event, entry);
            if event.divisions > 1 && entry.division > 0 {
                round = present::join_facts([round, bracket::division_label(entry.division)]);
            }
            match rounds.iter_mut().find(|(title, _)| *title == round) {
                Some((_, held)) => held.push(entry),
                None => rounds.push((round, vec![entry])),
            }
        }
        return bracket::rounds_list(key.to_owned(), rounds, event, state, d);
    }
    div()
        .flex()
        .flex_col()
        .children(entries.into_iter().enumerate().map(|(index, entry)| {
            result_row(event, entry, d.display, d.narrow_rules, d.colors).when(index > 0, |row| {
                row.border_t_1().border_color(d.colors.border)
            })
        }))
}

/// One match on a line: its round, then the two sides around the score, the
/// winner's in full ink. Maps and Swiss records go on a quiet line under it.
fn result_row(
    event: &Tourney,
    entry: &TourneyMatch,
    display: &TourneyDisplay,
    narrow: bool,
    colors: &Tokens,
) -> Div {
    let maps = round_map_names(event, entry);
    let record = swiss_record(event, entry);
    let maps_line = match maps.as_slice() {
        [] => None,
        [only] => Some(only.clone()),
        many => Some(
            many.iter()
                .enumerate()
                .map(|(i, name)| {
                    t_args(
                        "tournaments.recent.gameMap",
                        &[("game", &(i + 1).to_string()), ("name", name)],
                    )
                })
                .collect::<Vec<_>>()
                .join(" · "),
        ),
    };
    let meta = |id: String, text: String, hint: &'static str| {
        let hint = t(hint);
        div()
            .id(ElementId::Name(id.into()))
            .text_color(colors.muted)
            .child(text)
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
            })
    };
    let mut round = result_round_label(event, entry);
    if event.divisions > 1 && entry.division > 0 {
        round = present::join_facts([round, bracket::division_label(entry.division)]);
    }
    let mine = event.viewer.member_team_id.as_deref();
    let sides = if entry.bracket == BracketSide::FreeForAll {
        div()
            .flex_1()
            .min_w_0()
            .child(matches::matchup(event, entry, display))
    } else {
        let side = |slot: i32, id: Option<&str>| {
            let won = !display.masked(entry) && id.is_some() && entry.winner.as_deref() == id;
            let lost = !display.masked(entry) && entry.winner.is_some() && !won;
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(won || (mine.is_some() && mine == id), |name| {
                    name.font_weight(FontWeight::SEMIBOLD)
                })
                .text_color(if lost { colors.muted } else { colors.text })
                .child(matches::match_slot(event, entry, display, slot, id))
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(colors.space(3))
            .child(side(1, entry.team1.as_deref()).text_right())
            .child(
                div()
                    .flex_none()
                    .min_w(px(52.))
                    .px(px(6.))
                    .rounded(colors.radius("sm"))
                    .bg(colors.bg)
                    .text_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        matches::match_score(entry, display)
                            .unwrap_or_else(|| t("tournaments.swiss.vs")),
                    ),
            )
            .child(side(2, entry.team2.as_deref()))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .py(px(9.))
        .text_size(px(13.))
        .line_height(px(20.))
        .child(
            div()
                .flex()
                .when(narrow, |row| row.flex_col().gap(px(2.)))
                .when(!narrow, |row| row.items_center().gap(colors.space(3)))
                .child(
                    div()
                        .when(!narrow, |label| label.w(px(150.)).flex_none().truncate())
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(round),
                )
                .child(sides),
        )
        .when(maps_line.is_some() || record.is_some(), |row| {
            row.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(colors.space(3))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .children(record.map(|record| {
                        meta(
                            format!("tourney-recent-record-{}", entry.id),
                            t_args("tournaments.swiss.group", &[("record", &record)]),
                            "tournaments.swiss.recordHint",
                        )
                    }))
                    .children(maps_line.map(|line| {
                        meta(
                            format!("tourney-recent-maps-{}", entry.id),
                            line,
                            "tournaments.recent.maps",
                        )
                    })),
            )
        })
}

/// The records both sides of a Swiss match brought into its round, "1-1" or
/// "2-0 vs 1-1"; none in the first round, for a bye or outside Swiss. The web
/// client's `swissMatchRecord`.
fn swiss_record(event: &Tourney, entry: &TourneyMatch) -> Option<String> {
    if entry.bracket != BracketSide::Swiss || entry.round < 2 || bracket::bye(entry) {
        return None;
    }
    let (one, two) = (entry.team1.as_deref()?, entry.team2.as_deref()?);
    let records = bracket::records_before(&event.matches, entry.round);
    let left = bracket::record_of(&records, Some(one)).to_string();
    let right = bracket::record_of(&records, Some(two)).to_string();
    Some(if left == right {
        left
    } else {
        format!("{left} vs {right}")
    })
}

/// A round's name the way the result list says it: "Round 2", "Semis",
/// "Winners bracket Final", "Losers bracket R3". The web client's
/// `resultRoundLabel`; the Matches tab keeps its own short names.
pub(in crate::views::tournaments::event_frame) fn result_round_label(
    event: &Tourney,
    entry: &TourneyMatch,
) -> String {
    let round = |n: i32| t_args("tournaments.recent.round", &[("round", &n.to_string())]);
    match entry.bracket {
        BracketSide::GrandFinal => t(if event.bracket_kind == BracketKind::Swiss {
            "tournaments.recent.final"
        } else {
            "tournaments.recent.grandFinal"
        }),
        BracketSide::ThirdPlace => t("tournaments.recent.thirdPlace"),
        BracketSide::Swiss => round(entry.round),
        BracketSide::FreeForAll => {
            let last = event.matches.iter().map(|m| m.round).max().unwrap_or(0);
            let in_round = event
                .matches
                .iter()
                .filter(|m| m.bracket == BracketSide::FreeForAll && m.round == entry.round)
                .count();
            if in_round == 1 && entry.round == last && entry.round > 1 {
                t("tournaments.recent.final")
            } else {
                round(entry.round)
            }
        }
        BracketSide::Losers => t_args(
            "tournaments.recent.losersRound",
            &[("round", &entry.round.to_string())],
        ),
        _ => {
            let rounds = event
                .matches
                .iter()
                .filter(|m| m.bracket == BracketSide::Winners)
                .map(|m| m.round)
                .max()
                .unwrap_or(1)
                .max(1);
            let name = if entry.round == rounds {
                t("tournaments.recent.final")
            } else if entry.round == rounds - 1 {
                t("tournaments.recent.semis")
            } else if entry.round == rounds - 2 {
                t("tournaments.recent.quarters")
            } else {
                round(entry.round)
            };
            if event.bracket_kind == BracketKind::Double {
                t_args("tournaments.recent.winners", &[("label", &name)])
            } else {
                name
            }
        }
    }
}

/// The maps a round is played on, by name: the round's own list, or for a
/// 3rd place match without one, the semi-finals' maps. A map missing from the
/// database is named by its id. The web client's `roundMapNames`.
fn round_map_names(event: &Tourney, entry: &TourneyMatch) -> Vec<String> {
    let listed = |side: BracketSide, round: i32| {
        let key = format!("{}:{round}", side.as_wire());
        event
            .round_maps
            .iter()
            .find(|held| held.round == key)
            .map(|held| held.map_ids.as_slice())
            .unwrap_or_default()
    };
    let mut ids = listed(entry.bracket, entry.round);
    if entry.bracket == BracketSide::ThirdPlace && ids.is_empty() {
        ids = listed(BracketSide::Winners, entry.round - 1);
    }
    ids.iter()
        .map(|id| {
            event
                .map_db
                .iter()
                .find(|map| &map.id == id)
                .map_or_else(|| id.clone(), |map| map.name.clone())
        })
        .collect()
}

/// How long the matches are: the web client's `planSummary`. None without a
/// plan, which an import is.
fn match_plan(event: &Tourney) -> Vec<(String, String)> {
    let best_of = |n: i32| t_args("tournaments.matches.bestOf", &[("count", &n.to_string())]);
    let length = |key: &str, n: i32| (t(key), best_of(n));
    let note = |text: String| (text, String::new());
    if let (Competition::FreeForAll, Some(ffa)) = (event.competition, &event.ffa) {
        let count = |key, n: i32| note(t_args(key, &[("count", &n.to_string())]));
        if ffa.mode != FfaMode::Points {
            return vec![count("tournaments.overview.ffaAdvance", ffa.advance)];
        }
        let mut rows = vec![count("tournaments.overview.ffaRounds", ffa.rounds)];
        if ffa.cut_to > 0 {
            rows.push(count("tournaments.overview.ffaCut", ffa.cut_to));
        }
        rows.push(if ffa.final_size > 0 {
            count("tournaments.overview.ffaFinal", ffa.final_size)
        } else {
            note(t("tournaments.overview.ffaHighest"))
        });
        return rows;
    }
    let mut rows = match event.plan.as_ref() {
        None => return Vec::new(),
        Some(MatchPlan::Single {
            early,
            semi,
            final_bo,
            ..
        }) => vec![
            length("tournaments.form.planEarly", *early),
            length("tournaments.form.planSemi", *semi),
            length("tournaments.form.planFinal", *final_bo),
        ],
        Some(MatchPlan::Double {
            wb,
            wb_final,
            lb,
            lb_final,
            gf,
            ..
        }) => vec![
            length("tournaments.form.planWb", *wb),
            length("tournaments.form.planWbFinal", *wb_final),
            length("tournaments.form.planLb", *lb),
            length("tournaments.form.planLbFinal", *lb_final),
            length("tournaments.form.planGf", *gf),
        ],
        Some(MatchPlan::Swiss {
            best_of,
            final_match,
            final_best_of,
            ..
        }) => {
            let mut rows = vec![length("tournaments.form.planSwissEach", *best_of)];
            if *final_match {
                rows.push(length("tournaments.swiss.final", *final_best_of));
            }
            rows
        }
    };
    if let Some(playoffs) = event.stage_two_plan {
        rows.push(length("tournaments.swiss.playoffs", playoffs.best_of));
        rows.push(length(
            "tournaments.playoffs.finalLabel",
            playoffs.final_best_of,
        ));
        if playoffs.double {
            rows.push(length("tournaments.form.planGf", playoffs.grand_final));
        }
    }
    match event.plan.as_ref() {
        Some(MatchPlan::Single { .. }) if event.third_place_on() => {
            rows.push(note(t("tournaments.bracket.thirdPlace")));
        }
        Some(MatchPlan::Double {
            lb_handicap: true, ..
        }) => rows.push(note(t("tournaments.overview.planHandicap"))),
        Some(MatchPlan::Swiss {
            best_of,
            final_match,
            fast,
            ..
        }) => {
            if event.deciding_best_of > 0 && event.deciding_best_of != *best_of {
                rows.push(note(t_args(
                    "tournaments.setup.decidingBo",
                    &[("bo", &event.deciding_best_of.to_string())],
                )));
            }
            if !*final_match && event.stage_two_plan.is_none() {
                rows.push(note(t("tournaments.overview.planSwissNoFinal")));
            }
            if *fast {
                rows.push(note(t("tournaments.overview.planSwissFast")));
            }
        }
        _ => {}
    }
    rows
}

/// The event in numbers, in three parts: its size and what has been played as
/// one row of figures, then what was played on, and who brought the most rating.
pub(super) fn stats(event: &Tourney, state: &AppState, d: &DetailContext<'_>, cx: &App) -> Div {
    let colors = d.colors;
    let solo = event.team_size == 1 || event.formation == Formation::Solo;
    let ratings = event
        .players
        .iter()
        .filter_map(|p| p.rating)
        .collect::<Vec<_>>();
    let full_teams = event
        .teams
        .iter()
        .filter(|team| !team.player_ids.is_empty())
        .collect::<Vec<_>>();
    let team_ids = full_teams
        .iter()
        .map(|team| team.id.as_str())
        .collect::<HashSet<_>>();
    let on_teams = event
        .players
        .iter()
        .filter(|p| p.team_id.as_deref().is_some_and(|id| team_ids.contains(id)))
        .count();
    let mut maps = event
        .map_db
        .iter()
        .map(|map| (map.id.as_str(), (map.name.as_str(), 0)))
        .collect::<BTreeMap<_, _>>();
    let mut series = 0;
    let mut games = 0;
    let mut forfeits = 0;
    let mut walkovers = 0;
    let mut vetoes = 0;
    for m in event
        .matches
        .iter()
        .filter(|m| m.status == MatchStatus::Done && m.bracket != BracketSide::FreeForAll)
    {
        series += 1;
        let a = m.score1.unwrap_or_default();
        let b = m.score2.unwrap_or_default();
        let walkover = m.forfeit.is_some() && (a < 0 || b < 0);
        forfeits += usize::from(m.forfeit.is_some());
        walkovers += usize::from(walkover);
        if !walkover {
            games += a.max(0) as usize + b.max(0) as usize;
        }
        if let Some(run) = &m.veto {
            vetoes += usize::from(run.done);
            for map in run
                .picks
                .iter()
                .map(|pick| pick.map.as_str())
                .chain(run.decider.iter().map(|pick| pick.map.as_str()))
            {
                maps.entry(map).or_insert((map, 0)).1 += 1;
            }
        }
    }
    let played = maps.values().filter(|(_, uses)| *uses > 0).count();
    let average = (!ratings.is_empty()).then(|| {
        let sum = ratings.iter().map(|&r| f64::from(r)).sum::<f64>();
        t_args(
            "tournaments.stats.signupsSub",
            &[
                (
                    "rating",
                    &((sum / ratings.len() as f64 + 0.5).floor() as i32).to_string(),
                ),
                ("count", &ratings.len().to_string()),
            ],
        )
    });
    // What an event has none of is left out, so no figure is a bare zero.
    let figures = [
        (
            "tournaments.stats.signups",
            event.players.len(),
            average.unwrap_or_default(),
        ),
        (
            "tournaments.stats.teams",
            if solo { 0 } else { full_teams.len() },
            format!("{on_teams} · {}", t("tournaments.stats.onTeams")),
        ),
        ("tournaments.stats.series", series, String::new()),
        (
            "tournaments.stats.games",
            games,
            t("tournaments.stats.gamesSub"),
        ),
        ("tournaments.stats.vetoes", vetoes, String::new()),
        (
            "tournaments.stats.forfeits",
            forfeits,
            if walkovers > 0 {
                t_count("tournaments.stats.forfeitsSub", walkovers as i64)
            } else {
                String::new()
            },
        ),
    ]
    .into_iter()
    .filter(|(_, value, _)| *value > 0)
    .collect::<Vec<_>>();
    let columns = figures.len().clamp(1, if d.narrow { 3 } else { 6 });
    let mut contents = stack(colors).gap(colors.space(4)).child(
        div()
            .id("tourney-stats-numbers")
            .role(Role::List)
            .aria_label(t("tournaments.stats.numbers"))
            .grid()
            .grid_cols(columns as u16)
            .gap(colors.space(3))
            .children(figures.into_iter().map(|(key, value, note)| {
                page_panel(colors)
                    .gap(px(2.))
                    .px(px(16.))
                    .pt(px(14.))
                    .pb(px(14.))
                    .child(
                        muted(t(key), colors)
                            .text_size(px(12.))
                            .line_height(px(17.)),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .line_height(px(34.))
                            .font_weight(FontWeight::BOLD)
                            .child(value.to_string()),
                    )
                    .when(!note.is_empty(), |cell| {
                        cell.child(muted(note, colors).text_size(px(12.)).line_height(px(17.)))
                    })
            })),
    );
    let maps_panel = (played > 0).then(|| {
        let len = maps.len();
        let mut rows = maps
            .into_iter()
            .map(|(id, (name, count))| {
                let picture = maps::thumbnail(event, id, state, d, cx);
                (Some(picture), name.to_owned(), count)
            })
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
        });
        page_panel(colors)
            .child(
                div()
                    .child(panel_label(
                        "tourney-stats-map-use",
                        t("tournaments.stats.mapUsage"),
                        colors,
                    ))
                    .child(
                        muted(
                            t_plural(
                                "tournaments.stats.mapSummary",
                                len as i64,
                                &[
                                    ("played", &played.to_string()),
                                    ("unused", &(len - played).to_string()),
                                ],
                            ),
                            colors,
                        )
                        .text_size(px(12.)),
                    ),
            )
            .child(bar_rows(
                "tourney-stats-maps",
                rows,
                d.rows(MAP_ROW, 252., 1, cx),
                d,
                cx,
            ))
    });
    let teams_panel = (!solo && !full_teams.is_empty()).then(|| {
        let mut totals = full_teams
            .into_iter()
            .map(|team| {
                (
                    None,
                    team.display_name(&event.players),
                    event.team_rating(team).max(0) as usize,
                )
            })
            .collect::<Vec<_>>();
        totals.sort_by_key(|(_, _, rating)| std::cmp::Reverse(*rating));
        page_panel(colors)
            .child(
                div()
                    .child(panel_label(
                        "tourney-stats-team-ratings",
                        t("tournaments.stats.teamRatings"),
                        colors,
                    ))
                    .child(
                        muted(t("tournaments.stats.teamRatingsNote"), colors).text_size(px(12.)),
                    ),
            )
            .child(bar_rows(
                "tourney-stats-teams",
                totals,
                d.rows(BAR_ROW, 252., 1, cx),
                d,
                cx,
            ))
    });
    contents = contents.child(
        div()
            .flex()
            .items_start()
            .gap(colors.space(4))
            .when(d.narrow, |row| row.flex_col())
            .children(
                [maps_panel, teams_panel]
                    .into_iter()
                    .flatten()
                    .map(|panel| {
                        if d.narrow {
                            panel.w_full()
                        } else {
                            panel.flex_1()
                        }
                    }),
            ),
    );
    contents
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::tourney::RoundMaps;
    use std::prelude::rust_2021::test;

    fn entry(side: BracketSide, round: i32, index: i32) -> TourneyMatch {
        TourneyMatch {
            id: format!("{}-{round}-{index}", side.as_wire()),
            bracket: side,
            round,
            index,
            best_of: 3,
            handicap: 0,
            division: 0,
            team1: Some("a".into()),
            team2: Some("b".into()),
            score1: None,
            score2: None,
            status: MatchStatus::Done,
            winner: Some("a".into()),
            loser: Some("b".into()),
            winner_to: None,
            loser_to: None,
            pending_report: None,
            veto: None,
            faction_veto: None,
            entrants: Vec::new(),
            winners: Vec::new(),
            points: Vec::new(),
            is_final: false,
            replay_ids: Vec::new(),
            draw_replay_ids: Vec::new(),
            forfeit: None,
            games: Vec::new(),
        }
    }

    #[test]
    fn result_rounds_are_named_from_their_depth() {
        crate::i18n::set_language("en");
        let wb = |round, index| entry(BracketSide::Winners, round, index);
        let mut event = Tourney {
            bracket_kind: BracketKind::Single,
            matches: vec![wb(1, 0), wb(1, 1), wb(2, 0), wb(3, 0), wb(4, 0)],
            ..Default::default()
        };
        let names: Vec<_> = event
            .matches
            .iter()
            .map(|m| result_round_label(&event, m))
            .collect();
        assert_eq!(names, ["Round 1", "Round 1", "Quarters", "Semis", "Final"]);
        event.bracket_kind = BracketKind::Double;
        assert_eq!(
            result_round_label(&event, &event.matches[4]),
            "Winners bracket Final"
        );
        let losers = entry(BracketSide::Losers, 3, 0);
        assert_eq!(result_round_label(&event, &losers), "Losers bracket R3");
        let grand = entry(BracketSide::GrandFinal, 5, 0);
        assert_eq!(result_round_label(&event, &grand), "Grand final");
        event.bracket_kind = BracketKind::Swiss;
        assert_eq!(result_round_label(&event, &grand), "Final");
    }

    #[test]
    fn results_start_with_the_final_and_end_with_the_swiss() {
        let event = Tourney {
            matches: vec![
                entry(BracketSide::Swiss, 5, 0),
                entry(BracketSide::Winners, 1, 0),
                entry(BracketSide::Winners, 2, 0),
                entry(BracketSide::ThirdPlace, 2, 0),
                entry(BracketSide::Swiss, 4, 0),
            ],
            ..Default::default()
        };
        let order: Vec<_> = recent_results(&event)
            .iter()
            .map(|m| (m.bracket, m.round))
            .collect();
        assert_eq!(
            order,
            [
                (BracketSide::Winners, 2),
                (BracketSide::ThirdPlace, 2),
                (BracketSide::Winners, 1),
                (BracketSide::Swiss, 5),
                (BracketSide::Swiss, 4),
            ]
        );
    }

    #[test]
    fn recent_results_put_the_newest_round_first() {
        let event = Tourney {
            matches: (1..=5)
                .flat_map(|round| {
                    [
                        entry(BracketSide::Swiss, round, 1),
                        entry(BracketSide::Swiss, round, 0),
                    ]
                })
                .collect(),
            ..Default::default()
        };
        let order: Vec<_> = recent_results(&event)
            .iter()
            .map(|m| (m.round, m.index))
            .collect();
        assert_eq!(
            order,
            [
                (5, 0),
                (5, 1),
                (4, 0),
                (4, 1),
                (3, 0),
                (3, 1),
                (2, 0),
                (2, 1)
            ]
        );
    }

    #[test]
    fn early_stop_counts_the_teams_still_in() {
        let mut event = Tourney {
            stop_at_alive: 2,
            status: TourneyStatus::Signup,
            ..Default::default()
        };
        assert_eq!(stop_at_remaining(&event), None);
        event.status = TourneyStatus::Running;
        assert_eq!(stop_at_remaining(&event), Some(0));
        event.stop_at_alive = 0;
        assert_eq!(stop_at_remaining(&event), None);
    }

    #[test]
    fn a_third_place_match_borrows_the_semi_final_maps() {
        let event = Tourney {
            round_maps: vec![RoundMaps {
                round: format!("{}:2", BracketSide::Winners.as_wire()),
                map_ids: vec!["m1".into(), "m2".into()],
            }],
            ..Default::default()
        };
        let third = entry(BracketSide::ThirdPlace, 3, 0);
        assert_eq!(round_map_names(&event, &third), ["m1", "m2"]);
        let final_match = entry(BracketSide::Winners, 3, 0);
        assert!(round_map_names(&event, &final_match).is_empty());
    }

    #[test]
    fn swiss_records_show_both_sides_when_they_differ() {
        let mut first = entry(BracketSide::Swiss, 1, 0);
        first.team2 = Some("c".into());
        first.loser = Some("c".into());
        let mut other = entry(BracketSide::Swiss, 1, 1);
        other.team1 = Some("b".into());
        other.team2 = Some("d".into());
        other.winner = Some("d".into());
        other.loser = Some("b".into());
        let second = entry(BracketSide::Swiss, 2, 0);
        let event = Tourney {
            matches: vec![first.clone(), other, second.clone()],
            ..Default::default()
        };
        assert_eq!(swiss_record(&event, &first), None);
        assert_eq!(swiss_record(&event, &second).as_deref(), Some("1-0 vs 0-1"));
    }
}
