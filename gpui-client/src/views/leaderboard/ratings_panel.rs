//! The rating boards, a port of `RatingLeaderboardPanel.tsx`: the player
//! search with "include previous names", which players (this month's or
//! everyone, with an optional date window), the summary line with the page
//! length, the columns and Refresh, the table, the details panel and the
//! pager.

use crate::checkbox::Checkbox;
use crate::menu::AccessibleMenu;
use crate::views::date_input;

use super::table::{Table, TableKind};
use super::*;

/// Where the board's filters are remembered across a restart (#447).
const FILTERS_KEY: &str = "leaderboard.rating";
const PAGE_SIZES: [i32; 4] = [25, 50, 75, 100];

/// The executed query's values for the fields the search form edits. The form
/// follows the executed query only when these change, so a name typed but not
/// searched for survives paging and Refresh.
#[derive(Debug, Clone, PartialEq)]
struct SearchKey {
    player: String,
    active_only: bool,
    updated_after: Option<String>,
    updated_before: Option<String>,
    page_size: i32,
}

impl SearchKey {
    fn of(query: &RatingQuery) -> Self {
        Self {
            player: query.player.clone(),
            active_only: query.active_only,
            updated_after: query.updated_after.clone(),
            updated_before: query.updated_before.clone(),
            page_size: query.page_size,
        }
    }
}

/// The filters of the board as they are remembered: the player, which
/// players, and the date window. The board and the page length are not
/// filters.
#[derive(Debug, Clone, PartialEq)]
struct RatingFilters {
    player: String,
    active_only: bool,
    updated_after: Option<String>,
    updated_before: Option<String>,
}

impl RatingFilters {
    fn of(query: &RatingQuery) -> Self {
        Self {
            player: query.player.clone(),
            active_only: query.active_only,
            updated_after: query.updated_after.clone(),
            updated_before: query.updated_before.clone(),
        }
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "player": self.player,
            "activeOnly": self.active_only,
            "updatedAfter": self.updated_after,
            "updatedBefore": self.updated_before,
        })
    }

    /// A remembered copy, field by field, so a stray key never reaches a query.
    fn from_json(value: &serde_json::Value) -> Option<Self> {
        let object = value.as_object()?;
        let day = |key: &str| object.get(key).and_then(|v| v.as_str()).map(str::to_string);
        Some(Self {
            player: object
                .get("player")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            active_only: object
                .get("activeOnly")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            updated_after: day("updatedAfter"),
            updated_before: day("updatedBefore"),
        })
    }
}

/// The day of a timestamp, `2024-03-05`, or empty.
pub(super) fn day_value(timestamp: Option<&str>) -> String {
    timestamp
        .map(|value| value.get(..10).unwrap_or(value).to_string())
        .unwrap_or_default()
}

/// The first instant of `day`. The web client takes the day in local time;
/// this client has no time zone data, so it is the UTC day.
pub(super) fn day_start(day: &str) -> Option<String> {
    (!day.is_empty()).then(|| format!("{day}T00:00:00.000Z"))
}

/// The last instant of `day` (UTC, see [`day_start`]).
pub(super) fn day_end(day: &str) -> Option<String> {
    (!day.is_empty()).then(|| format!("{day}T23:59:59.999Z"))
}

/// The rating panel's own state: the search form as typed, the selection and
/// the table.
pub struct Ratings {
    player: Entity<InputState>,
    pub(super) include_former_names: bool,
    active_only: bool,
    after: String,
    before: String,
    after_field: Entity<InputState>,
    before_field: Entity<InputState>,
    page_size: i32,
    filters_open: bool,
    columns_open: bool,
    columns_focus: FocusHandle,
    /// The player, not the row, so a refresh shows the new numbers.
    pub(super) selected: Option<i32>,
    synced: Option<SearchKey>,
    /// The first load of the session was asked for.
    started: bool,
    /// The filters last remembered for the next session.
    remembered: Option<RatingFilters>,
    jump: Entity<InputState>,
    pub(super) table: Table,
}

impl Ratings {
    pub fn new(
        core: &Entity<Core>,
        window: &mut Window,
        cx: &mut Context<LeaderboardView>,
    ) -> (Self, Vec<Subscription>) {
        let include_former_names = core
            .read(cx)
            .read(|state| state.settings.browsing.leaderboard_include_former_names);
        let player = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(if include_former_names {
                "leaderboard.ratings.anyPlayerName"
            } else {
                "leaderboard.ratings.playerName"
            }))
        });
        let after_field = date_input::date_state("", window, cx);
        let before_field = date_input::date_state("", window, cx);
        let jump = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("designSystem.pagination.goToPlaceholder"))
        });
        let subscriptions = vec![
            cx.subscribe_in(&player, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_search(cx);
                }
            }),
            cx.subscribe_in(&after_field, window, |this, field, event, _, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                this.ratings.after = date_input::date_value(field, cx);
                if !this.ratings.after.is_empty() {
                    this.ratings.active_only = false;
                }
                cx.notify();
            }),
            cx.subscribe_in(&before_field, window, |this, field, event, _, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                this.ratings.before = date_input::date_value(field, cx);
                if !this.ratings.before.is_empty() {
                    this.ratings.active_only = false;
                }
                cx.notify();
            }),
            cx.subscribe_in(&jump, window, |this, input, event, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. }) {
                    return;
                }
                let typed = input.read(cx).value();
                let digits: String = typed.chars().filter(char::is_ascii_digit).collect();
                input.update(cx, |input, cx| input.set_value("", window, cx));
                let Ok(page) = digits.parse::<i32>() else {
                    return;
                };
                let highest = this.state.rating_page.total_pages.max(1);
                this.change_page(page.clamp(1, highest), cx);
            }),
        ];
        let ratings = Self {
            player,
            include_former_names,
            active_only: true,
            after: String::new(),
            before: String::new(),
            after_field,
            before_field,
            page_size: 100,
            filters_open: false,
            columns_open: false,
            columns_focus: cx.focus_handle(),
            selected: None,
            synced: None,
            started: false,
            remembered: None,
            jump,
            table: Table::default(),
        };
        (ratings, subscriptions)
    }
}

impl LeaderboardView {
    pub(super) fn load_ratings(&mut self, query: RatingQuery, cx: &mut Context<Self>) {
        self.ratings.table.to_top();
        self.send(LeaderboardCommand::LoadRatings { query }, cx);
    }

    /// After the leaderboard or the settings changed: the first load, the
    /// search form, the selection, the order and the remembered filters.
    pub(super) fn ratings_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.state;
        if !self.ratings.started
            && state.mode == LeaderboardMode::Ratings
            && state.catalog_status == LeaderboardStatus::Ready
            && state.ratings_status == LeaderboardStatus::Idle
        {
            let preferred = state
                .rating_leaderboards
                .iter()
                .find(|board| board.technical_name == state.rating_query.leaderboard)
                .or_else(|| state.rating_leaderboards.first())
                .map(|board| board.technical_name.clone());
            if let Some(leaderboard) = preferred {
                self.ratings.started = true;
                let mut query = RatingQuery {
                    leaderboard,
                    page: 1,
                    ..state.rating_query.clone()
                };
                // The first load of a session starts from the filters left
                // before a restart, when the filter setting keeps them.
                if let Some(kept) = self
                    .remembered(FILTERS_KEY, cx)
                    .as_ref()
                    .and_then(RatingFilters::from_json)
                {
                    self.ratings.remembered = Some(kept.clone());
                    query.player = kept.player;
                    query.active_only = kept.active_only;
                    query.updated_after = kept.updated_after;
                    query.updated_before = kept.updated_before;
                }
                self.load_ratings(query, cx);
            }
        }
        if self.state.ratings_status != LeaderboardStatus::Idle {
            self.ratings.started = true;
        }

        let key = SearchKey::of(&self.state.rating_query);
        if self.ratings.synced.as_ref() != Some(&key) {
            self.ratings.synced = Some(key.clone());
            self.ratings.active_only = key.active_only;
            self.ratings.after = day_value(key.updated_after.as_deref());
            self.ratings.before = day_value(key.updated_before.as_deref());
            self.ratings.page_size = key.page_size;
            self.ratings.player.update(cx, |input, cx| {
                input.set_value(key.player.clone(), window, cx)
            });
            for (picker, day) in [
                (self.ratings.after_field.clone(), self.ratings.after.clone()),
                (
                    self.ratings.before_field.clone(),
                    self.ratings.before.clone(),
                ),
            ] {
                date_input::set_date(&picker, &day, window, cx);
            }
        }

        let entries = &self.state.rating_page.entries;
        if let Some(selected) = self.ratings.selected {
            if !entries.iter().any(|entry| entry.player_id == selected) {
                self.ratings.selected = None;
            }
        }
        self.resort(TableKind::Ratings, (0..entries.len()).collect());

        if self.state.ratings_status != LeaderboardStatus::Idle {
            let executed = RatingFilters::of(&self.state.rating_query);
            if self.ratings.remembered.as_ref() != Some(&executed) {
                self.remember(FILTERS_KEY, executed.to_json(), cx);
                self.ratings.remembered = Some(executed);
            }
        }
    }

    pub(super) fn update_player_placeholder(&self, window: &mut Window, cx: &mut Context<Self>) {
        let key = if self.ratings.include_former_names {
            "leaderboard.ratings.anyPlayerName"
        } else {
            "leaderboard.ratings.playerName"
        };
        self.ratings
            .player
            .update(cx, |input, cx| input.set_placeholder(t(key), window, cx));
    }

    /// The query the search form describes, on the board on screen.
    fn drafted_query(&self, active_only: bool, cx: &App) -> RatingQuery {
        let ratings = &self.ratings;
        RatingQuery {
            leaderboard: self.state.rating_query.leaderboard.clone(),
            page: 1,
            page_size: ratings.page_size,
            active_only,
            updated_after: if active_only {
                None
            } else {
                day_start(&ratings.after)
            },
            updated_before: if active_only {
                None
            } else {
                day_end(&ratings.before)
            },
            player: ratings.player.read(cx).value().trim().to_string(),
            include_former_names: ratings.include_former_names,
        }
    }

    fn submit_search(&mut self, cx: &mut Context<Self>) {
        let query = self.drafted_query(self.ratings.active_only, cx);
        self.load_ratings(query, cx);
    }

    fn change_activity(&mut self, active_only: bool, cx: &mut Context<Self>) {
        self.ratings.active_only = active_only;
        let query = self.drafted_query(active_only, cx);
        self.load_ratings(query, cx);
    }

    fn change_page(&mut self, page: i32, cx: &mut Context<Self>) {
        let query = RatingQuery {
            page,
            ..self.state.rating_query.clone()
        };
        self.load_ratings(query, cx);
    }

    fn change_page_size(&mut self, page_size: i32, cx: &mut Context<Self>) {
        self.ratings.page_size = page_size;
        let query = RatingQuery {
            page_size,
            page: 1,
            ..self.state.rating_query.clone()
        };
        self.load_ratings(query, cx);
    }

    /// Back to every player this month, the full page; the remembered
    /// "include previous names" choice stays.
    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ratings = &mut self.ratings;
        ratings.active_only = true;
        ratings.after.clear();
        ratings.before.clear();
        ratings.page_size = 100;
        ratings
            .player
            .update(cx, |input, cx| input.set_value("", window, cx));
        for picker in [ratings.after_field.clone(), ratings.before_field.clone()] {
            date_input::set_date(&picker, "", window, cx);
        }
        let query = RatingQuery {
            page: 1,
            page_size: 100,
            active_only: true,
            updated_after: None,
            updated_before: None,
            player: String::new(),
            include_former_names: self.ratings.include_former_names,
            ..self.state.rating_query.clone()
        };
        self.load_ratings(query, cx);
    }

    fn toggle_former_names(&mut self, value: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.ratings.include_former_names = value;
        self.update_player_placeholder(window, cx);
        self.patch(
            BrowsingPreferencesPatch {
                leaderboard_include_former_names: Some(value),
                ..Default::default()
            },
            cx,
        );
        cx.notify();
    }

    /// Show or hide one optional column. The last visible one stays.
    fn toggle_column(&self, field: Field, cx: &App) {
        let visible = self.columns.contains(&field);
        if visible && self.columns.len() == 1 {
            return;
        }
        let Some(key) = field.key() else {
            return;
        };
        self.send(
            SettingsCommand::SetListMember {
                list: PreferenceList::LeaderboardRatingColumns,
                value: key.into(),
                member: !visible,
            },
            cx,
        );
    }

    fn search_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let ratings = &self.ratings;
        let loading = self.state.ratings_status == LeaderboardStatus::Loading;
        let date_count =
            usize::from(!ratings.after.is_empty()) + usize::from(!ratings.before.is_empty());
        let toggle_label = if ratings.filters_open {
            t("designSystem.searchPanel.fewer")
        } else if date_count > 0 {
            t_args(
                "designSystem.searchPanel.moreCount",
                &[("count", &date_count.to_string())],
            )
        } else {
            t("designSystem.searchPanel.more")
        };
        let player_label = t(if ratings.include_former_names {
            "leaderboard.ratings.anyPlayerName"
        } else {
            "leaderboard.ratings.exactPlayer"
        });
        let question = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(2))
            .child(
                div().flex_1().min_w(px(180.)).max_w(px(320.)).child(
                    Input::new(&ratings.player)
                        .small()
                        .min_h(px(34.))
                        // The search panel's fields sit on the page colour.
                        .bg(tokens(cx).bg)
                        // The web search panel field: 34 px, 13 px text.
                        .text_size(px(13.))
                        .aria_label(player_label),
                ),
            )
            .child({
                crate::controls::button("leaderboard-search")
                    .primary()
                    .min_h(px(34.))
                    .px(px(12.))
                    .icon(crate::theme::icon("search").size(px(15.)))
                    .label(crate::i18n::label("designSystem.searchPanel.search"))
                    .disabled(loading)
                    .on_click(cx.listener(|this, _, _, cx| this.submit_search(cx)))
            })
            .child(
                Checkbox::new("leaderboard-former-names")
                    .text_label(cx, t("leaderboard.ratings.includeFormerNames"))
                    .tooltip(crate::i18n::label(
                        "leaderboard.ratings.includeFormerNamesHint",
                    ))
                    .checked(ratings.include_former_names)
                    .on_click(cx.listener(|this, value: &bool, window, cx| {
                        this.toggle_former_names(*value, window, cx)
                    })),
            );
        let activity = div()
            .id("leaderboard-activity")
            .role(Role::Group)
            .aria_label(crate::i18n::label("leaderboard.ratings.whichPlayers"))
            .flex()
            .flex_wrap()
            .gap(colors.space(2))
            .children([true, false].into_iter().map(|only| {
                crate::controls::button(("leaderboard-activity", usize::from(only)))
                    .h(px(32.))
                    .px(px(12.))
                    .label(t(if only {
                        "leaderboard.ratings.activeThisMonth"
                    } else {
                        "leaderboard.ratings.allPlayers"
                    }))
                    .selected(ratings.active_only == only)
                    .when(ratings.active_only == only, |button| button.primary())
                    .on_click(cx.listener(move |this, _, _, cx| this.change_activity(only, cx)))
            }));
        let secondary = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(colors.space(2))
            .child(activity)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .child({
                        crate::controls::button("leaderboard-more-filters")
                            .h(px(32.))
                            .px(px(12.))
                            .icon(crate::theme::icon("filter").size(px(15.)))
                            .label(toggle_label)
                            .selected(ratings.filters_open)
                            .when(ratings.filters_open, |button| {
                                button.border_color(colors.border_strong)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ratings.filters_open = !this.ratings.filters_open;
                                cx.notify();
                            }))
                    })
                    .child({
                        crate::controls::button("leaderboard-clear")
                            .h(px(32.))
                            .px(px(12.))
                            .label(crate::i18n::label("leaderboard.ratings.clear"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.clear_filters(window, cx)),
                            )
                    }),
            );
        panel(cx)
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .p(colors.space(3))
            .child(question)
            .child(secondary)
            .when(ratings.filters_open, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(colors.space(3))
                        .pt(colors.space(3))
                        .border_t_1()
                        .border_color(colors.border)
                        .child(div().w(px(200.)).child(field(
                            t("leaderboard.ratings.updatedAfter"),
                            date_field(
                                "leaderboard-after",
                                &ratings.after_field,
                                "leaderboard.ratings.updatedAfter",
                                cx,
                            ),
                            cx,
                        )))
                        .child(div().w(px(200.)).child(field(
                            t("leaderboard.ratings.updatedBefore"),
                            date_field(
                                "leaderboard-before",
                                &ratings.before_field,
                                "leaderboard.ratings.updatedBefore",
                                cx,
                            ),
                            cx,
                        ))),
                )
            })
    }

    fn summary(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let page = &self.state.rating_page;
        let count = match page.total_results {
            None => page.entries.len().to_string(),
            Some(total) => {
                let formatted = format::number(total.into());
                t_plural(
                    "leaderboard.rating.playerCount",
                    total.into(),
                    &[("formatted", &formatted)],
                )
            }
        };
        let page_size = self.ratings.page_size;
        let rows_view = cx.weak_entity();
        let rows = crate::controls::button("leaderboard-rows")
            .bg(colors.bg)
            .h(px(34.))
            .w(px(84.))
            .px(px(8.))
            .text_size(px(13.))
            .label(page_size.to_string())
            .tooltip(crate::i18n::label("leaderboard.ratings.rows"))
            .dropdown_caret(true)
            .font_weight(FontWeight::NORMAL)
            .accessible_menu(move |menu, _, _| {
                PAGE_SIZES.iter().fold(menu, |menu, &size| {
                    let view = rows_view.clone();
                    menu.item(
                        PopupMenuItem::new(size.to_string())
                            .checked(size == page_size)
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| this.change_page_size(size, cx));
                            }),
                    )
                })
            });
        let visible = self.columns.clone();
        let columns_view = cx.weak_entity();
        let columns =
            gpui_kit::component::popover::Popover::new("leaderboard-columns-popover")
                .open(self.ratings.columns_open)
                .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                    view.ratings.columns_open = *open;
                    cx.notify();
                }))
                .trigger(
                    crate::controls::button("leaderboard-columns")
                        .track_focus(&self.ratings.columns_focus)
                        .h(px(32.))
                        // The web toolbar's ghost button: the filter icon and the
                        // label, with no caret.
                        .icon(crate::theme::icon("filter").size(px(15.)))
                        .label(crate::i18n::label("leaderboard.ratings.columns"))
                        .tooltip(crate::i18n::label(
                            "leaderboard.ratings.visibleLeaderboardColumns",
                        )),
                )
                .content(move |_, _, cx| {
                    use crate::checkbox::Checkbox;
                    let colors = tokens(cx).clone();
                    let close = columns_view.clone();
                    let close_label = t("leaderboard.ratings.closeColumnsMenu");
                    div()
                        .id("leaderboard-columns-menu")
                        .role(Role::Dialog)
                        .aria_label(crate::i18n::label(
                            "leaderboard.ratings.visibleLeaderboardColumns",
                        ))
                        .flex()
                        .flex_col()
                        .gap(colors.space(2))
                        .min_w(px(210.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(colors.space(2))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(
                                    crate::i18n::label("leaderboard.ratings.visibleColumns"),
                                ))
                                .child(
                                    crate::controls::button("leaderboard-columns-close")
                                        .ghost()
                                        .small()
                                        .size(px(26.))
                                        .icon(crate::theme::icon("close").size(px(14.)))
                                        .accessibility_label(close_label.clone())
                                        .tooltip(close_label)
                                        .on_click(move |_, window, cx| {
                                            let _ = close.update(cx, |view, cx| {
                                                view.ratings.columns_open = false;
                                                view.ratings.columns_focus.focus(window, cx);
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .children(Field::OPTIONAL.into_iter().map(|(field, id, key)| {
                            let view = columns_view.clone();
                            let shown = visible.contains(&field);
                            Checkbox::new(id)
                                .checked(shown)
                                .disabled(shown && visible.len() == 1)
                                .text_label(cx, t(key))
                                .on_click(move |_, _, cx| {
                                    let _ =
                                        view.update(cx, |view, cx| view.toggle_column(field, cx));
                                })
                        }))
                });
        let core_for_dist = self.core.clone();
        let distribution_btn = crate::controls::button("leaderboard-distribution-btn")
            .h(px(32.))
            .icon(crate::theme::icon("activity").size(px(15.)))
            .label(crate::i18n::label("leaderboard.distribution.button"))
            .tooltip(crate::i18n::label("leaderboard.distribution.title"))
            .on_click(move |_, window, cx| {
                super::distribution::open(core_for_dist.clone(), window, cx);
            });
        let refresh = crate::controls::button("leaderboard-refresh")
            .w(px(41.))
            .h(px(32.))
            .icon(crate::theme::icon("refresh").size(px(15.)))
            .accessibility_label(crate::i18n::label("leaderboard.ratings.refreshRankings"))
            .tooltip(crate::i18n::label("leaderboard.ratings.refreshRankings"))
            .on_click(cx.listener(|this, _, _, cx| {
                let query = this.state.rating_query.clone();
                this.load_ratings(query, cx);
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
                    .items_center()
                    .gap(colors.space(2))
                    .child(
                        crate::theme::icon("users")
                            .size(px(16.))
                            .text_color(colors.muted),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(count),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(crate::i18n::label("leaderboard.ratings.rows")),
                    )
                    .child(rows)
                    .child(columns)
                    .child(distribution_btn)
                    .child(refresh),
            )
    }

    pub(super) fn ratings_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let status = self.state.ratings_status.clone();
        let loading = status == LeaderboardStatus::Loading;
        let results = match &status {
            LeaderboardStatus::Failed { reason } => {
                state_error("leaderboard-ratings-failed", reason, cx).into_any_element()
            }
            LeaderboardStatus::Loading if self.state.rating_page.entries.is_empty() => {
                empty(t("leaderboard.ratings.loadingRankings"), cx).into_any_element()
            }
            _ => self.table(TableKind::Ratings, "leaderboard.ratings.empty", cx),
        };
        let with_details = !super::one_column(window);
        let page = &self.state.rating_page;
        let pager = pagination::pager(
            "leaderboard-pages",
            page.page,
            page.total_pages,
            &self.ratings.jump,
            t("leaderboard.ratings.leaderboardPages"),
            cx.weak_entity(),
            |this: &mut Self, page, cx| this.change_page(page, cx),
            cx,
        );
        // Stacked, every level takes its content's height and the view
        // scrolls; the table gets a fixed height instead of the rest.
        let stacked = !with_details;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .when(stacked, |this| this.flex_none())
            .gap(colors.space(3))
            .child(self.search_panel(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(stacked, |this| this.flex_none())
                    .gap(colors.space(3))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .when(stacked, |this| this.flex_none())
                            .gap(colors.space(2))
                            .child(self.summary(cx))
                            .child(
                                panel(cx)
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h_0()
                                    .when(stacked, |this| {
                                        this.flex_none().h(px(super::STACKED_TABLE_HEIGHT))
                                    })
                                    .overflow_hidden()
                                    .when(loading, |this| this.opacity(0.6))
                                    .child(results),
                            ),
                    )
                    .when(with_details, |this| {
                        this.child(
                            div()
                                .w(px(DETAIL_WIDTH))
                                .flex_none()
                                .flex()
                                .flex_col()
                                .min_h_0()
                                // Level with the table, not with the summary line.
                                .pt(px(40.))
                                .child(self.details(TableKind::Ratings, cx)),
                        )
                    })
                    // One column at 900 px and below: the player panel goes
                    // under the table (`.leaderboard-main-grid.has-summary`).
                    .when(!with_details, |this| {
                        this.flex_col().child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_col()
                                .child(self.details(TableKind::Ratings, cx)),
                        )
                    }),
            )
            .child(
                div()
                    .min_h(px(38.))
                    // Trim the surrounding gap and page padding without shrinking the buttons.
                    .when(pager.is_some(), |row| row.my(px(-4.)))
                    .flex()
                    .justify_center()
                    .children(pager),
            )
    }
}

/// An "Updated after" or "before" field: the shared regional date field with
/// its calendar button.
fn date_field(
    id: &'static str,
    state: &Entity<InputState>,
    label: &str,
    cx: &App,
) -> gpui_kit::component::input::Input {
    let input = gpui_kit::component::input::Input::new(state)
        .small()
        .min_h(px(34.))
        .bg(tokens(cx).bg)
        // The web search panel field: 34 px, 13 px text.
        .text_size(px(13.))
        .aria_label(t(label));
    date_input::date_input(id, state, input, false, cx)
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn days_become_instants_and_back() {
        assert_eq!(
            day_start("2024-03-05").as_deref(),
            Some("2024-03-05T00:00:00.000Z")
        );
        assert_eq!(
            day_end("2024-03-05").as_deref(),
            Some("2024-03-05T23:59:59.999Z")
        );
        assert_eq!(day_start(""), None);
        assert_eq!(day_value(Some("2024-03-05T23:59:59.999Z")), "2024-03-05");
        assert_eq!(day_value(None), "");
    }

    #[test]
    fn remembered_filters_are_read_field_by_field() {
        let kept = RatingFilters::from_json(&serde_json::json!({
            "player": "Alpha",
            "activeOnly": false,
            "updatedAfter": "2024-01-01T00:00:00.000Z",
            "stray": 4,
        }))
        .unwrap();
        assert_eq!(kept.player, "Alpha");
        assert!(!kept.active_only);
        assert_eq!(kept.updated_before, None);
        assert_eq!(RatingFilters::from_json(&kept.to_json()), Some(kept));
        assert_eq!(RatingFilters::from_json(&serde_json::json!("x")), None);
    }
}
