//! Tournament series, their editions, winners and management.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use faf_domain::state::tourney::{
    SeriesColour, SeriesDetail, SeriesDraft, SeriesEdition, TourneyCategory, TourneySeries,
};
use gpui_kit::component::input::Textarea;
use gpui_kit::component::Disableable;

use super::super::shared::ask_confirm;
use super::moderation::BanScope;
use super::*;
use crate::i18n::t_count;

pub(super) struct SeriesFields {
    id: String,
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    colour: SeriesColour,
    category: Option<TourneyCategory>,
}

impl SeriesFields {
    fn draft(&self, cx: &App) -> SeriesDraft {
        SeriesDraft {
            id: self.id.clone(),
            name: self.name.read(cx).value().trim().chars().take(80).collect(),
            description: self
                .description
                .read(cx)
                .value()
                .chars()
                .take(4000)
                .collect(),
            colour: self.colour,
            category: self.category,
        }
    }
}

/// "OFFICIAL" / "COMMUNITY" beside a series, green for the official ones
/// (`.tournament-tag`).
fn category_tag(category: TourneyCategory, colors: &Tokens) -> Div {
    let ink = if category == TourneyCategory::Official {
        colors.ok
    } else {
        colors.muted
    };
    div()
        .flex_none()
        .px(px(6.))
        .py(px(1.))
        .rounded(colors.radius("sm"))
        .bg(if category == TourneyCategory::Official {
            ink.opacity(0.14)
        } else {
            colors.surface_raised
        })
        .text_size(px(11.))
        .font_weight(FontWeight(650.))
        .text_color(ink)
        .child(t(category_key(Some(category))).to_uppercase())
}

impl SitePages {
    pub(super) fn series(
        &mut self,
        id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        if let Some(id) = id {
            let (series, base, status) = self.core.read(cx).read(|state| {
                (
                    state
                        .tourney
                        .open_series
                        .as_ref()
                        .filter(|series| series.id == id)
                        .cloned(),
                    state.tourney.asset_base.clone(),
                    state.tourney.series_status.clone(),
                )
            });
            let Some(series) = series else {
                return column(&colors)
                    .child(actions(&colors).child(self.series_back()))
                    .child(self.load_message(&status, cx))
                    .into_any_element();
            };
            return self.series_detail(&series, &base, window, cx);
        }
        let (status, series, may_create, busy) = self.core.read(cx).read(|state| {
            let tourney = &state.tourney;
            let account = &tourney.site.account;
            (
                tourney.series_status.clone(),
                tourney.series.clone(),
                account.allowed || account.site_admin || account.director,
                tourney.pending.is_some(),
            )
        });
        let results = self.series_index(&status, &series, &colors, cx);
        let name: String = self
            .series_name
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(80)
            .collect();
        let create = SeriesDraft {
            name,
            ..Default::default()
        };
        column(&colors)
            .child(title(t("tournaments.seriesPage.title")))
            .when(may_create, |page| {
                page.child(
                    panel(&colors)
                        .child(heading(t("tournaments.series.create")))
                        .child(
                            actions(&colors)
                                .child(
                                    div().flex_1().min_w(px(150.)).child(
                                        Input::new(&self.series_name)
                                            .bg(colors.bg)
                                            .aria_label(t("tournaments.series.name")),
                                    ),
                                )
                                .child(
                                    button(
                                        "tournament-series-create",
                                        t("tournaments.seriesPage.create"),
                                    )
                                    .primary()
                                    .disabled(busy || !create.is_submittable())
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            let draft = SeriesDraft {
                                                name: this
                                                    .series_name
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .chars()
                                                    .take(80)
                                                    .collect(),
                                                ..Default::default()
                                            };
                                            if draft.is_submittable()
                                                && !super::busy(&this.core, cx)
                                            {
                                                this.core
                                                    .read(cx)
                                                    .dispatch(TourneyWrite::SaveSeries { draft });
                                                this.series_name.update(cx, |field, cx| {
                                                    field.set_value("", window, cx)
                                                });
                                            }
                                        },
                                    )),
                                ),
                        )
                        .child(muted(t("tournaments.seriesPage.createHint"), &colors)),
                )
            })
            .child(results)
            .into_any_element()
    }

    fn series_index(
        &self,
        status: &TourneyLoadStatus,
        series: &[TourneySeries],
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if matches!(status, TourneyLoadStatus::Failed { .. })
            || (series.is_empty()
                && matches!(status, TourneyLoadStatus::Idle | TourneyLoadStatus::Loading))
        {
            return self.load_message(status, cx);
        }
        let shown: Vec<_> = series
            .iter()
            .filter(|series| {
                !self.series_official || series.category == Some(TourneyCategory::Official)
            })
            .collect();
        let count = if shown.len() == series.len() {
            shown.len().to_string()
        } else {
            format!("{} / {}", shown.len(), series.len())
        };
        let lists = [
            (true, "tournaments.seriesPage.runningNow"),
            (false, "tournaments.seriesPage.quiet"),
        ];
        panel(colors)
            .child(
                actions(colors)
                    .gap(px(5.))
                    .child(heading(t("tournaments.seriesPage.heading")))
                    .child(heading(format!("({count})")).text_color(colors.muted)),
            )
            .child(
                actions(colors).min_h(px(22.)).child(
                    crate::checkbox::Checkbox::new("tournament-series-official")
                        .accessibility_label(t("tournaments.seriesPage.officialOnly"))
                        .gap(px(11.))
                        .pl(px(4.))
                        .child(t("tournaments.seriesPage.officialOnly"))
                        .checked(self.series_official)
                        .on_click(cx.listener(|this, value: &bool, _, cx| {
                            this.series_official = *value;
                            this.remember(
                                "tournaments.series.official",
                                serde_json::json!(value),
                                cx,
                            );
                            cx.notify();
                        })),
                ),
            )
            .when(shown.is_empty(), |page| {
                page.child(muted(
                    t(if self.series_official {
                        "tournaments.seriesPage.noneOfficial"
                    } else {
                        "tournaments.seriesPage.none"
                    }),
                    colors,
                ))
            })
            .children(lists.into_iter().filter_map(|(running, key)| {
                let mut rows = shown
                    .iter()
                    .filter(|series| (series.active > 0) == running)
                    .peekable();
                rows.peek()?;
                Some(
                    column(colors)
                        .gap(colors.space(2))
                        .child(heading(t(key)).text_size(px(14.)).line_height(px(18.)))
                        .children(rows.map(|series| self.series_row(series, colors))),
                )
            }))
            .into_any_element()
    }

    fn series_row(&self, series: &TourneySeries, colors: &Tokens) -> Button {
        let edition_count = t_count("tournaments.series.editions", i64::from(series.editions));
        let activity = if series.active > 0 {
            format!(
                "{} · {edition_count}",
                t_args(
                    "tournaments.seriesPage.running",
                    &[("count", &series.active.to_string())],
                )
            )
        } else {
            edition_count
        };
        self.page_button(
            scoped_id("tournament-open-series", &series.id),
            String::new(),
            SitePage::Series(Some(series.id.clone())),
        )
        .accessibility_label(series.name.clone())
        .w_full()
        .h_auto()
        .px(colors.space(3))
        .py(colors.space(2))
        .bg(colors.surface)
        .rounded(colors.radius("md"))
        .child(
            column(colors)
                .gap(colors.space(1))
                .w_full()
                .items_start()
                .text_size(colors.font_size)
                .line_height(relative(1.45))
                .font_weight(FontWeight::NORMAL)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(series_color(series.colour, colors))
                        .child(series.name.clone()),
                )
                .children(
                    series
                        .category
                        .map(|category| category_tag(category, colors)),
                )
                .when(!series.description.trim().is_empty(), |line| {
                    line.child(
                        muted(series.description.clone(), colors)
                            .max_w_full()
                            .truncate(),
                    )
                })
                .when(!series.latest_name.is_empty(), |line| {
                    line.child(muted(
                        t_args(
                            "tournaments.seriesPage.latest",
                            &[
                                ("name", &series.latest_name),
                                ("date", &date(series.latest_date, false)),
                            ],
                        ),
                        colors,
                    ))
                })
                .child(muted(activity, colors)),
        )
    }

    fn series_back(&self) -> Button {
        self.page_button(
            "tournament-series-back",
            t("tournaments.seriesPage.all"),
            SitePage::Series(None),
        )
        .link()
        .icon(crate::theme::icon("arrowLeft"))
    }

    fn series_detail(
        &mut self,
        series: &SeriesDetail,
        base: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let busy = busy(&self.core, cx);
        let winners = series_winners(&series.editions);
        let editions = panel(&colors)
            .child(
                actions(&colors)
                    .child(heading(t("tournaments.seriesPage.editionsHeading")))
                    .child(badge(series.editions.len().to_string(), &colors)),
            )
            .when(series.editions.is_empty(), |panel| {
                panel.child(muted(t("tournaments.seriesPage.noEditions"), &colors))
            })
            .children(
                series
                    .editions
                    .iter()
                    .map(|edition| self.series_edition(edition, &colors)),
            );
        let mut page = column(&colors)
            .child(actions(&colors).child(self.series_back()))
            .child(
                actions(&colors)
                    .child(
                        title(series.name.clone()).text_color(series_color(series.colour, &colors)),
                    )
                    .children(
                        series
                            .category
                            .map(|category| category_tag(category, &colors)),
                    ),
            )
            .child(rich_document(
                "tournament-series-description",
                &series.description,
                base,
            ))
            .child(editions)
            .when(!winners.is_empty(), |page| {
                page.child(
                    panel(&colors)
                        .child(heading(t("tournaments.seriesPage.winners")))
                        .children(winners.into_iter().map(|(name, count)| {
                            row(&colors)
                                .child(div().flex_1().child(name))
                                .child(badge(count.to_string(), &colors))
                        })),
                )
            });
        if series.can_edit {
            page = page
                .child(self.ban_panel(BanScope::Series(series.id.clone()), &series.bans, busy, cx))
                .child(self.series_manage(series, window, cx));
        }
        page.into_any_element()
    }

    fn series_edition(&self, edition: &SeriesEdition, colors: &Tokens) -> Div {
        let upcoming = edition.status == TourneyStatus::Signup
            && edition
                .signup_opens_at
                .is_some_and(|opens| u64::from(opens) > unix_now());
        let (status, _) = status(edition.status, edition.abandoned, upcoming, colors);
        let mut facts = vec![competition_label(
            edition.competition,
            edition.team_size,
            edition.bracket_kind,
        )];
        if edition.event_date.is_some() {
            facts.push(date(edition.event_date, false));
        }
        let days = edition.event_days.len();
        if days > 1 {
            facts.push(t_count("tournaments.list.dayCount", days as i64));
        }
        if !edition.champion.is_empty() {
            facts.push(t_args(
                "tournaments.seriesPage.winner",
                &[("name", &edition.champion)],
            ));
        }
        row(colors)
            .child(
                column(colors)
                    .gap(colors.space(1))
                    .flex_1()
                    .min_w(px(200.))
                    .child(
                        actions(colors)
                            .child(
                                self.event_button(
                                    scoped_id("tournament-series-edition", &edition.id),
                                    edition.name.clone(),
                                    edition.id.clone(),
                                )
                                .ghost(),
                            )
                            .when(!edition.published, |row| {
                                row.child(badge(
                                    t(if edition.can_manage {
                                        "tournaments.list.draftBadge"
                                    } else {
                                        "tournaments.list.viewOnly"
                                    }),
                                    colors,
                                ))
                            }),
                    )
                    .child(muted(facts.join(" · "), colors)),
            )
            .child(badge(t(status), colors))
    }

    fn series_manage(
        &mut self,
        series: &SeriesDetail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = tokens(cx).clone();
        let busy = busy(&self.core, cx);
        if self
            .series_fields
            .as_ref()
            .is_none_or(|fields| fields.id != series.id)
        {
            self.series_fields = Some(SeriesFields {
                id: series.id.clone(),
                name: line(&series.name, None, window, cx),
                description: area(&series.description, 6, window, cx),
                colour: series.colour,
                category: series.category,
            });
        }
        let Some(fields) = &self.series_fields else {
            return div();
        };
        let active_category = fields.category;
        let active_colour = fields.colour;
        let categories = [
            None,
            Some(TourneyCategory::Official),
            Some(TourneyCategory::Community),
        ];
        let core = self.core.clone();
        let series_id = series.id.clone();
        let delete_question = t_args(
            "tournaments.seriesPage.deleteConfirm",
            &[("name", &series.name)],
        );
        let open_page = self.open_page.clone();
        panel(&colors)
            .child(heading(t("tournaments.seriesPage.manage")))
            .child(field(
                t("tournaments.series.name"),
                Input::new(&fields.name)
                    .bg(colors.bg)
                    .aria_label(t("tournaments.series.name")),
                &colors,
            ))
            .child(field(
                t("tournaments.seriesPage.type"),
                actions(&colors).child(crate::views::settings::segmented_control(
                    "tournament-series-category",
                    t("tournaments.seriesPage.type"),
                    categories
                        .into_iter()
                        .map(|category| (category, t(category_key(category))))
                        .collect(),
                    active_category,
                    {
                        let this = cx.weak_entity();
                        move |category, _, cx: &mut App| {
                            let _ = this.update(cx, |this, cx| {
                                if let Some(fields) = &mut this.series_fields {
                                    fields.category = category;
                                }
                                cx.notify();
                            });
                        }
                    },
                    &colors,
                )),
                &colors,
            ))
            .child(field(
                t("tournaments.seriesPage.nameColour"),
                actions(&colors).children(SeriesColour::ALL.into_iter().enumerate().map(
                    |(index, colour)| {
                        button(
                            ("tournament-series-colour", index),
                            t(&format!("tournaments.series.colour.{}", colour.as_wire())),
                        )
                        .text_color(series_color(colour, &colors))
                        .when(active_colour == colour, |button| button.primary())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(fields) = &mut this.series_fields {
                                fields.colour = colour;
                            }
                            cx.notify();
                        }))
                    },
                )),
                &colors,
            ))
            .child(field(
                t("tournaments.series.description"),
                Textarea::new(&fields.description)
                    .bg(colors.bg)
                    .aria_label(t("tournaments.series.description")),
                &colors,
            ))
            .child(
                actions(&colors)
                    .child(
                        button("tournament-series-save", t("tournaments.series.save"))
                            .primary()
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let Some(fields) = &this.series_fields else {
                                    return;
                                };
                                let draft = fields.draft(cx);
                                if draft.is_submittable() && !super::busy(&this.core, cx) {
                                    this.core
                                        .read(cx)
                                        .dispatch(TourneyWrite::SaveSeries { draft });
                                }
                            })),
                    )
                    .child(
                        button(
                            "tournament-series-delete",
                            t("tournaments.seriesPage.delete"),
                        )
                        .danger()
                        .disabled(busy)
                        .on_click(move |_, window, cx| {
                            let (core, series_id, open_page) =
                                (core.clone(), series_id.clone(), open_page.clone());
                            ask_confirm(
                                delete_question.clone(),
                                true,
                                window,
                                cx,
                                move |window, cx| {
                                    core.read(cx).dispatch(TourneyWrite::DeleteSeries {
                                        series_id: series_id.clone(),
                                    });
                                    if let Some(open) = &open_page {
                                        open(SitePage::Series(None), window, cx);
                                    }
                                },
                            );
                        }),
                    ),
            )
            .child(muted(t("tournaments.seriesPage.deleteNote"), &colors))
    }
}

fn category_key(category: Option<TourneyCategory>) -> &'static str {
    match category {
        None => "tournaments.seriesPage.typeUnset",
        Some(TourneyCategory::Official) => "tournaments.list.official",
        Some(TourneyCategory::Community) => "tournaments.list.community",
    }
}

fn series_color(colour: SeriesColour, colors: &Tokens) -> Hsla {
    let token = match colour {
        SeriesColour::Plain => return colors.text,
        SeriesColour::Amber => "series-amber",
        SeriesColour::Blue => "faction-uef",
        SeriesColour::Green => "ok-text",
        SeriesColour::Red => "error-text",
        SeriesColour::Purple => "league-diamond",
    };
    colors.color(token)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn series_winners(editions: &[SeriesEdition]) -> Vec<(String, usize)> {
    let mut tally = BTreeMap::new();
    for edition in editions {
        if edition.status == TourneyStatus::Finished
            && !edition.abandoned
            && !edition.champion.is_empty()
        {
            *tally.entry(edition.champion.clone()).or_default() += 1;
        }
    }
    let mut winners: Vec<(String, usize)> = tally.into_iter().collect();
    winners.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    winners
}
