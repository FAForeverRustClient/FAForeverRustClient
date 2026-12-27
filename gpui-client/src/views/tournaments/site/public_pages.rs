//! Hall of Fame and FAQ / Rules.

use std::ops::Range;

use faf_domain::state::tourney::{Article, HallOfFame, HallPlayer};
use gpui_kit::component::{Disableable, Sizable};

use super::super::shared::entrant_name;
use super::*;

impl SitePages {
    pub(super) fn hall(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let query = self.hall_search.read(cx).value().trim().to_lowercase();
        let (hall, status) = self.core.read(cx).read(|state| {
            (
                state
                    .tourney
                    .site
                    .hall
                    .as_ref()
                    .map(|hall| (hall.players.is_empty(), hall_indices(hall, &query))),
                state.tourney.site.hall_status.clone(),
            )
        });
        // Nothing to head while there is no board: the web shows the failure alone.
        if matches!(status, TourneyLoadStatus::Failed { .. }) {
            return self.load_message(&status, cx);
        }
        let names = actions(&colors)
            .child(
                actions(&colors)
                    .flex_1()
                    .child(heading(t("tournaments.hall.players")))
                    .child(muted(t("tournaments.hall.byTitles"), &colors)),
            )
            .when(hall.as_ref().is_some_and(|(empty, _)| !empty), |row| {
                row.child(
                    div().w(px(220.)).max_w_full().child(
                        Input::new(&self.hall_search)
                            .small()
                            .min_h(px(34.))
                            .px(px(10.))
                            .gap(px(8.))
                            .text_size(px(13.))
                            .bg(colors.surface)
                            .prefix(
                                crate::theme::icon("search")
                                    .size(px(13.))
                                    .text_color(colors.muted),
                            )
                            .aria_label(t("tournaments.hall.search")),
                    ),
                )
            });
        let board = match (hall, &status) {
            (None, _) => self.load_message(&status, cx),
            (Some((true, _)), _) => {
                muted(t("tournaments.hall.noPlayers"), &colors).into_any_element()
            }
            (Some((_, indices)), _) if indices.is_empty() => {
                muted(t("tournaments.hall.noMatch"), &colors).into_any_element()
            }
            (Some((_, indices)), _) => {
                let count = indices.len();
                let header = hall_cells(
                    &colors,
                    "#".into(),
                    muted(t("tournaments.hall.player"), &colors),
                    t("tournaments.rating.global"),
                    t("tournaments.hall.wins"),
                    t("tournaments.hall.entered"),
                )
                .id("tournament-hall-header")
                .role(Role::Row)
                .h(px(32.))
                // The rows end before the scrollbar (#912).
                .pr(colors.space(2) + crate::scrollbars::GUTTER)
                .bg(colors.surface_raised)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.));
                let list = crate::scrollbars::uniform(
                    uniform_list(
                        "tournament-hall-list",
                        count,
                        cx.processor(move |this, range: Range<usize>, _, cx| {
                            let rows: Vec<(usize, HallPlayer)> = this.core.read(cx).read(|state| {
                                let Some(hall) = &state.tourney.site.hall else {
                                    return Vec::new();
                                };
                                range
                                    .filter_map(|row| {
                                        let index = *indices.get(row)?;
                                        Some((index + 1, hall.players.get(index)?.clone()))
                                    })
                                    .collect()
                            });
                            rows.into_iter()
                                .map(|(rank, player)| this.hall_row(rank, &player, cx))
                                .collect()
                        }),
                    )
                    .track_scroll(&self.hall_scroll)
                    .flex_1()
                    .min_h_0(),
                    Some(&self.hall_scroll),
                )
                .with_gutter();
                column(&colors)
                    .id("tournament-hall-table")
                    .role(Role::Table)
                    .gap_0()
                    .flex_1()
                    .min_h_0()
                    .child(header)
                    .child(list)
                    .into_any_element()
            }
        };
        column(&colors)
            .size_full()
            .min_h_0()
            .child(title(t("tournaments.site.hall")))
            .child(panel(&colors).flex_1().min_h_0().child(names).child(board))
            .into_any_element()
    }

    fn hall_row(&self, rank: usize, player: &HallPlayer, cx: &App) -> AnyElement {
        let colors = tokens(cx);
        let profile = player.profile.as_ref();
        let player_id = player.faf_id;
        let recorded = &player.name;
        let login = profile
            .map(|profile| profile.login.as_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(recorded);
        // The dedicated Global column already carries this rating.
        let profile_without_rating = profile.cloned().map(|mut profile| {
            profile.global_rating = None;
            profile.ladder_rating = None;
            profile
        });
        let name = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .child(entrant_name(
                ("hall-player", rank),
                login,
                Some(player_id),
                profile_without_rating.as_ref(),
                &self.core,
                cx,
            ))
            .when(login != recorded, |row| {
                row.child(
                    muted(
                        t_args("tournaments.hall.playedAs", &[("name", recorded)]),
                        colors,
                    )
                    .truncate(),
                )
            });
        let rating = profile
            .map(|profile| {
                profile
                    .global_rating
                    .map(|rating| rating.to_string())
                    .unwrap_or_else(|| t("common.notAvailable"))
            })
            .unwrap_or_default();
        let podium = player.wins > 0 && rank <= 3;
        hall_cells(
            colors,
            rank.to_string(),
            name,
            rating,
            player.wins.to_string(),
            player.entered.to_string(),
        )
        .id(("hall-row", rank))
        .role(Role::Row)
        .border_l_2()
        .border_color(colors.border)
        .when(podium, |row| {
            row.border_color(colors.color(match rank {
                1 => "league-gold",
                2 => "league-silver",
                _ => "league-bronze",
            }))
        })
        .hover(|row| row.bg(colors.surface_hover))
        .into_any_element()
    }

    pub(super) fn faq(&self, id: Option<&str>, cx: &App) -> AnyElement {
        let colors = tokens(cx);
        let (articles, base, admin) = self.core.read(cx).read(|state| {
            let tourney = &state.tourney;
            (
                tourney.articles.clone(),
                tourney.asset_base.clone(),
                tourney.site.account.site_admin,
            )
        });
        if let Some(article) = id.and_then(|id| articles.iter().find(|article| article.id == id)) {
            let links = self.faq_links(&articles, &article.id, colors);
            return column(colors)
                .child(
                    actions(colors).child(
                        self.page_button(
                            "tournament-faq-back",
                            t("tournaments.faq.back"),
                            SitePage::Faq(None),
                        )
                        .link()
                        .icon(crate::theme::icon("arrowLeft")),
                    ),
                )
                .child(
                    panel(colors)
                        .child(title(article.title.clone()))
                        .child(rich_document(
                            scoped_id("tournament-faq-article", &article.id),
                            &article.body,
                            &base,
                        )),
                )
                .when_some(links, |page, links| {
                    page.child(
                        panel(colors)
                            .child(heading(t("tournaments.faq.subPages")))
                            .child(links),
                    )
                })
                .into_any_element();
        }
        let mut tops = articles
            .iter()
            .filter(|article| article.parent_id.is_none())
            .peekable();
        let empty = tops.peek().is_none();
        column(colors)
            .child(title(t("tournaments.site.faq")))
            .when(empty, |page| {
                page.child(muted(t("tournaments.faq.empty"), colors))
                    .when(admin, |page| {
                        page.child(muted(t("tournaments.faq.emptyAdmin"), colors))
                    })
            })
            .children(tops.map(|article| {
                panel(colors)
                    .child(heading(article.title.clone()))
                    .child(rich_document(
                        scoped_id("tournament-faq-home-article", &article.id),
                        &article.body,
                        &base,
                    ))
                    .children(self.faq_links(&articles, &article.id, colors))
            }))
            .into_any_element()
    }

    fn faq_links(&self, articles: &[Article], parent: &str, colors: &Tokens) -> Option<Div> {
        let mut matches = articles
            .iter()
            .filter(|article| article.parent_id.as_deref() == Some(parent))
            .peekable();
        matches.peek()?;
        Some(
            column(colors)
                .gap(colors.space(1))
                .children(matches.map(|article| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .pl(px(3.))
                        .child(
                            div()
                                .flex_none()
                                .size(px(4.))
                                .rounded_full()
                                .bg(colors.text),
                        )
                        .child(
                            self.page_button(
                                scoped_id("tournament-faq-open", &article.id),
                                format!("{} →", article.title),
                                SitePage::Faq(Some(article.id.clone())),
                            )
                            .accessibility_label(article.title.clone())
                            .link()
                            .h(px(20.))
                            .px_0()
                            .font_weight(FontWeight::NORMAL),
                        )
                })),
        )
    }

    pub(super) fn page_button(
        &self,
        id: impl Into<ElementId>,
        label: String,
        page: SitePage,
    ) -> Button {
        let open = self.open_page.clone();
        crate::controls::button(id)
            .h(px(32.))
            .when(!label.is_empty(), |button| button.label(label))
            .disabled(open.is_none())
            .on_click(move |_, window, cx| {
                if let Some(open) = &open {
                    open(page.clone(), window, cx);
                }
            })
    }

    pub(super) fn event_button(
        &self,
        id: impl Into<ElementId>,
        label: String,
        event: String,
    ) -> Button {
        let open = self.open_event.clone();
        button(id, label)
            .disabled(open.is_none())
            .on_click(move |_, window, cx| {
                if let Some(open) = &open {
                    open(event.clone(), window, cx);
                }
            })
    }
}

fn hall_indices(hall: &HallOfFame, query: &str) -> Vec<usize> {
    hall.players
        .iter()
        .enumerate()
        .filter(|(_, player)| {
            query.is_empty()
                || player.name.to_lowercase().contains(query)
                || player
                    .profile
                    .as_ref()
                    .is_some_and(|profile| profile.login.to_lowercase().contains(query))
        })
        .map(|(index, _)| index)
        .collect()
}

fn hall_cells(
    colors: &Tokens,
    rank: String,
    name: impl IntoElement,
    rating: String,
    wins: String,
    entered: String,
) -> Div {
    let number = |value: String| {
        div()
            .flex_none()
            .w(px(68.))
            .text_right()
            .text_color(colors.muted)
            .child(value)
    };
    div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .px(colors.space(2))
        .h(px(40.))
        .w_full()
        .border_b_1()
        .border_color(colors.border)
        .child(muted(rank, colors).flex_none().w(px(28.)))
        .child(div().min_w_0().flex_1().child(name))
        .child(number(rating))
        .child(number(wins))
        .child(number(entered))
}
