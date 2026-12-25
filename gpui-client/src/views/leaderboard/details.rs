//! The selected player beside the table, a port of `PlayerDetailsPanel.tsx`:
//! who they are and where they stand on every board (or in the league), then
//! what can be done with them, the full profile first among them.

use faf_domain::state::LeaderboardEntry;
use gpui_kit::component::scroll::ScrollableElement;

use super::table::TableKind;
use super::*;

/// One figure in the details strip.
struct Fact {
    label: String,
    value: String,
    unknown: bool,
    emphasis: bool,
}

impl Fact {
    fn new(label: String, value: String) -> Self {
        Self {
            label,
            value,
            unknown: false,
            emphasis: false,
        }
    }
}

/// A rating or a figure as the table writes it: whole, without a thousands
/// separator, or a dash when there is none.
fn whole(value: Option<f64>) -> String {
    value.map_or_else(
        || "-".to_string(),
        |value| format!("{}", value.round() as i64),
    )
}

impl LeaderboardView {
    fn selected_entry(&self, kind: TableKind) -> Option<&LeaderboardEntry> {
        match kind {
            TableKind::Ratings => {
                let id = self.ratings.selected?;
                self.state
                    .rating_page
                    .entries
                    .iter()
                    .find(|entry| entry.player_id == id)
            }
            TableKind::League => {
                let id = self.league.selected?;
                self.state
                    .season_entries
                    .iter()
                    .find(|entry| entry.player_id == id)
            }
        }
    }

    fn message(&self, login: String, cx: &App) {
        self.send(
            ChatCommand::JoinChannel {
                channel: login.clone(),
            },
            cx,
        );
        self.send(ChatCommand::SelectChannel { channel: login }, cx);
        self.send(NavCommand::Select { tab: Tab::Chat }, cx);
    }

    /// The facts strip: the boards first, the ranked one marked, then what the
    /// ranked number is made of; a league entry shows its own numbers.
    fn facts(&self, kind: TableKind, entry: &LeaderboardEntry) -> Vec<Vec<Fact>> {
        let games = Fact::new(
            t("leaderboard.column.games"),
            entry.games_played.to_string(),
        );
        if kind == TableKind::League || self.state.rating_leaderboards.is_empty() {
            let mut facts = Vec::new();
            if let Some(score) = entry.score {
                facts.push(Fact::new(t("leaderboard.column.score"), score.to_string()));
            }
            if let Some(rating) = entry.rating {
                facts.push(Fact::new(
                    t("leaderboard.column.rating"),
                    whole(Some(rating.into())),
                ));
            }
            facts.push(games);
            return vec![facts];
        }
        let ranked = &self.state.rating_query.leaderboard;
        let boards = self
            .state
            .rating_leaderboards
            .iter()
            .map(|board| {
                let name = &board.technical_name;
                let rating = if name == ranked {
                    entry.rating
                } else {
                    self.cross
                        .get(&entry.player_id)
                        .and_then(|boards| boards.get(name))
                        .copied()
                };
                Fact {
                    label: format::leaderboard_label(name),
                    value: whole(rating.map(f64::from)),
                    unknown: rating.is_none(),
                    emphasis: name == ranked,
                }
            })
            .collect();
        vec![
            boards,
            vec![
                games,
                Fact::new(t("leaderboard.column.mean"), whole(entry.mean)),
                Fact::new(t("leaderboard.column.deviation"), whole(entry.deviation)),
            ],
        ]
    }

    pub(super) fn details(&self, kind: TableKind, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let heading = t(match kind {
            TableKind::Ratings => "leaderboard.player.heading",
            TableKind::League => "leaderboard.leagues.leaguePlayer",
        });
        let shell = panel(cx)
            .id(("leaderboard-details", kind as usize))
            .role(Role::Complementary)
            .aria_label(heading.clone())
            .flex()
            .flex_col()
            .max_h_full()
            .overflow_y_scrollbar();
        let Some(entry) = self.selected_entry(kind).cloned() else {
            return shell
                .gap(colors.space(4))
                .p(colors.space(4))
                .child(eyebrow(heading, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(colors.space(2))
                        .py(px(20.))
                        .px(colors.space(2))
                        .text_color(colors.muted)
                        .child(Icon::new(IconName::User).size(px(22.)))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_center()
                                .child(t("leaderboard.player.selectRow")),
                        ),
                )
                .into_any_element();
        };

        let player_id = entry.player_id;
        let login = entry.player_name.clone();
        let is_me = self.me.as_ref().is_some_and(|(id, _)| *id == player_id);
        let is_friend = self
            .friends
            .iter()
            .any(|friend| friend.eq_ignore_ascii_case(&login));
        let copied = self.copied == Some(player_id);
        let copy_label = t(if copied {
            "leaderboard.player.copied"
        } else {
            "leaderboard.player.copyName"
        });
        let name_row = div()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .min_w_0()
            .when_some(entry.avatar_url.clone(), |this, url| {
                this.child(
                    div()
                        .id("leaderboard-details-avatar")
                        .flex_none()
                        .child(crate::avatar::avatar(url, 40., 20.))
                        .when_some(
                            entry.avatar_tooltip.clone().filter(|text| !text.is_empty()),
                            |this, text| this.tooltip(tip(text)),
                        ),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(relative(1.35))
                    .child(if login.is_empty() {
                        t("common.unknown")
                    } else {
                        login.clone()
                    }),
            )
            .child(
                crate::controls::button("leaderboard-copy-name")
                    .ghost()
                    .xsmall()
                    .icon(if copied {
                        IconName::Check
                    } else {
                        IconName::Copy
                    })
                    .accessibility_label(copy_label.clone())
                    .tooltip(copy_label)
                    .on_click(cx.listener({
                        let login = login.clone();
                        move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(login.clone()));
                            this.copied_name(player_id, cx);
                        }
                    })),
            );
        let division_image = entry
            .division_medium_image_url
            .clone()
            .or_else(|| entry.division_image_url.clone())
            .filter(|url| !url.is_empty());
        let standing = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .text_size(px(12.))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("#{}", entry.rank)),
            )
            .when(kind == TableKind::Ratings, |this| {
                this.child(
                    div()
                        .text_color(colors.muted)
                        .child(format::leaderboard_label(
                            &self.state.rating_query.leaderboard,
                        )),
                )
            })
            .when_some(entry.division.clone(), |this, division| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .children(division_image.map(|url| {
                            crate::http::pictures::img(url)
                                .w(px(36.))
                                .h(px(18.))
                                .object_fit(ObjectFit::Contain)
                        }))
                        .child(names::tier_label(
                            &division,
                            entry.subdivision.as_deref().unwrap_or_default(),
                        )),
                )
            });
        let facts = self.facts(kind, &entry);
        // The figures as the web strip: side by side over hairlines, each
        // with its label in small capitals.
        let strips = facts.into_iter().map(|group| {
            div()
                .flex()
                .border_b_1()
                .border_color(colors.border)
                .children(group.into_iter().enumerate().map(|(index, fact)| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .px(colors.space(4))
                        .py(px(12.))
                        .when(index > 0, |cell| {
                            cell.border_l_1().border_color(colors.border)
                        })
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if fact.emphasis {
                                    colors.text
                                } else {
                                    colors.subtle
                                })
                                .truncate()
                                .child(fact.label.to_uppercase()),
                        )
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(if fact.emphasis {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::SEMIBOLD
                                })
                                .text_color(if fact.unknown {
                                    colors.subtle
                                } else {
                                    colors.text
                                })
                                .child(fact.value),
                        )
                }))
        });

        // The actions one to a line, icon first, as the web panel lists them.
        let action = |id: &'static str, icon: &str, key: &str| {
            let label = t(key);
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .tab_index(0)
                .h(px(34.))
                .px(colors.space(3))
                .flex()
                .items_center()
                .gap(colors.space(2))
                .rounded(colors.radius("md"))
                .cursor_pointer()
                .hover(|style| style.bg(colors.surface_hover))
                .focus_visible(|style| style.bg(colors.surface_hover))
                .child(
                    crate::theme::icon(icon)
                        .size(px(15.))
                        .text_color(colors.muted),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight(550.))
                        .child(label),
                )
        };
        type Handler =
            std::rc::Rc<dyn Fn(&mut LeaderboardView, &mut Window, &mut Context<LeaderboardView>)>;
        let wire = |row: Stateful<Div>, handler: Handler, cx: &mut Context<Self>| {
            let click = handler.clone();
            let key = handler.clone();
            let view = cx.weak_entity();
            row.on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| click(this, window, cx)),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    key(this, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                let _ = view.update(cx, |this, cx| handler(this, window, cx));
            })
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        if !is_me {
            let login = login.clone();
            rows.push(
                wire(
                    action("leaderboard-message", "chat", "leaderboard.player.message"),
                    std::rc::Rc::new(move |this: &mut Self, _, cx| this.message(login.clone(), cx)),
                    cx,
                )
                .into_any_element(),
            );
        }
        let searched = login.clone();
        rows.push(
            wire(
                action(
                    "leaderboard-replays",
                    "replays",
                    "leaderboard.player.browseReplays",
                ),
                std::rc::Rc::new(move |this: &mut Self, _, cx| {
                    crate::views::replays::search_vault(
                        &this.core,
                        ReplayQuery {
                            player: searched.clone(),
                            exact_player: true,
                            ..Default::default()
                        },
                        cx,
                    )
                }),
                cx,
            )
            .into_any_element(),
        );
        if !is_me && player_id > 0 {
            let login = login.clone();
            rows.push(
                wire(
                    action(
                        "leaderboard-friend",
                        if is_friend { "close" } else { "plus" },
                        if is_friend {
                            "leaderboard.player.removeFriend"
                        } else {
                            "leaderboard.player.addFriend"
                        },
                    ),
                    std::rc::Rc::new(move |this: &mut Self, _, cx| {
                        this.send(
                            SocialCommand::SetRelation {
                                player_id,
                                login: login.clone(),
                                relation: Relation::Friend,
                                member: !is_friend,
                            },
                            cx,
                        )
                    }),
                    cx,
                )
                .into_any_element(),
            );
        }
        let actions = div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .p(colors.space(3))
            .child(div().flex().flex_col().gap(px(2.)).children(rows))
            .child(
                crate::controls::button("leaderboard-full-profile")
                    .primary()
                    .w_full()
                    .h(px(32.))
                    .icon(crate::theme::icon("users").size(px(15.)))
                    .label(t("leaderboard.player.fullProfile"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        player_card::open(
                            &this.core,
                            Some(player_id),
                            login.clone(),
                            None,
                            window,
                            cx,
                        )
                    })),
            );

        shell
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(colors.space(4))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(eyebrow(heading, cx))
                    .child(name_row)
                    .child(standing),
            )
            .children(strips)
            .child(actions)
            .into_any_element()
    }
}
