//! Account lookup, access lists and bans shared by the series and console.

use gpui_kit::component::scroll::ScrollableElement;
use std::time::Duration;

use faf_domain::state::tourney::{AccountSearch, TourneyBan};
use faf_domain::state::PlayerSummary;
use gpui_kit::component::calendar::{Date, Matcher};
use gpui_kit::component::date_picker::{DatePicker, DatePickerState, DateTime};
use gpui_kit::component::Disableable;

use super::super::shared::{ask_confirm, player_chip};
use super::*;

#[derive(Clone)]
pub(super) enum BanScope {
    Global,
    Series(String),
}

impl BanScope {
    fn heading(&self) -> &'static str {
        match self {
            Self::Global => "tournaments.console.bansTitle",
            Self::Series(_) => "tournaments.seriesPage.bansTitle",
        }
    }

    fn hint(&self) -> &'static str {
        match self {
            Self::Global => "tournaments.console.bansHint",
            Self::Series(_) => "tournaments.seriesPage.bansHint",
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Global => "tournaments.console.ban",
            Self::Series(_) => "tournaments.seriesPage.banAdd",
        }
    }

    fn set(&self, faf_id: i32, name: String, reason: String, expires: Option<u32>) -> SiteWrite {
        match self {
            Self::Global => SiteWrite::GlobalBan {
                faf_id,
                name,
                reason,
                expires,
            },
            Self::Series(series_id) => SiteWrite::SeriesBan {
                series_id: series_id.clone(),
                faf_id,
                name,
                reason,
                expires,
            },
        }
    }

    fn lift(&self, faf_id: i32) -> SiteWrite {
        match self {
            Self::Global => SiteWrite::GlobalUnban { faf_id },
            Self::Series(series_id) => SiteWrite::SeriesUnban {
                series_id: series_id.clone(),
                faf_id,
            },
        }
    }
}

enum AccountAction {
    Grant(Rc<dyn Fn(&PlayerSummary) -> SiteWrite>),
    Ban(BanScope),
}

impl SitePages {
    pub(super) fn ban_panel(
        &self,
        scope: BanScope,
        bans: &[TourneyBan],
        busy: bool,
        cx: &App,
    ) -> Div {
        let colors = tokens(cx);
        let active = bans.iter().filter(|ban| !ban.expired).count();
        let panel_heading = scope.heading();
        let hint = scope.hint();
        let label = scope.label();
        let open_scope = scope.clone();
        let core = self.core.clone();
        panel(colors)
            .child(
                actions(colors)
                    .child(heading(t(panel_heading)))
                    .child(badge(
                        t_args(
                            "tournaments.bans.countExpired",
                            &[
                                ("active", &active.to_string()),
                                ("expired", &(bans.len() - active).to_string()),
                            ],
                        ),
                        colors,
                    ))
                    .child(div().flex_1())
                    .child(
                        button("tournament-ban-open", t(label))
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                open_account(
                                    core.clone(),
                                    label,
                                    AccountAction::Ban(open_scope.clone()),
                                    window,
                                    cx,
                                );
                            }),
                    ),
            )
            .child(muted(t(hint), colors))
            .when(bans.is_empty(), |panel| {
                panel.child(muted(t("tournaments.bans.none"), colors))
            })
            .children(bans.iter().map(|ban| {
                let id = ban.faf_id;
                let edit_scope = scope.clone();
                let core = self.core.clone();
                let selected = ban.clone();
                row(colors)
                    .child(
                        column(colors)
                            .gap(colors.space(1))
                            .min_w(px(160.))
                            .flex_1()
                            .child(
                                actions(colors)
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(ban.name.clone()),
                                    )
                                    .when(ban.expired, |line| {
                                        line.child(badge(t("tournaments.bans.expired"), colors))
                                    }),
                            )
                            .child(muted(ban.reason.clone(), colors))
                            .child(muted(
                                format!("{} · {}", t("tournaments.bans.byColumn"), ban.by),
                                colors,
                            )),
                    )
                    .child(muted(
                        if ban.expires.is_none() {
                            t("tournaments.bans.noExpiry")
                        } else {
                            t_args(
                                "tournaments.bans.until",
                                &[("day", &date(ban.expires, false))],
                            )
                        },
                        colors,
                    ))
                    .child(
                        button(
                            ("tournament-edit-ban", id as usize),
                            t("tournaments.bans.expires"),
                        )
                        .disabled(busy)
                        .on_click(move |_, window, cx| {
                            open_ban_edit(
                                core.clone(),
                                edit_scope.clone(),
                                selected.clone(),
                                window,
                                cx,
                            )
                        }),
                    )
                    .child(confirmation(
                        ("tournament-lift-ban", id as usize),
                        "tournaments.bans.lift",
                        t("tournaments.bans.liftConfirm"),
                        scope.lift(id),
                        busy,
                        &self.core,
                    ))
            }))
    }
}

pub(super) fn grant_button(
    id: impl Into<ElementId>,
    label: &'static str,
    busy: bool,
    core: &Entity<Core>,
    grant: impl Fn(&PlayerSummary) -> SiteWrite + 'static,
) -> Button {
    let core = core.clone();
    let grant = Rc::new(grant);
    button(id, t(label))
        .disabled(busy)
        .on_click(move |_, window, cx| {
            open_account(
                core.clone(),
                label,
                AccountAction::Grant(grant.clone()),
                window,
                cx,
            );
        })
}

pub(super) fn confirmation(
    id: impl Into<ElementId>,
    label: &str,
    question: String,
    write: SiteWrite,
    disabled: bool,
    core: &Entity<Core>,
) -> Button {
    let core = core.clone();
    button(id, t(label))
        .disabled(disabled)
        .on_click(move |_, window, cx| {
            let (core, write) = (core.clone(), write.clone());
            ask_confirm(question.clone(), true, window, cx, move |_, cx| {
                if !busy(&core, cx) {
                    site_write(&core, write.clone(), cx);
                }
            });
        })
}

fn open_account(
    core: Entity<Core>,
    label: &'static str,
    action: AccountAction,
    window: &mut Window,
    cx: &mut App,
) {
    core.read(cx).dispatch(TourneyRead::ClearAccountSearch);
    let picker = cx.new(|cx| AccountForm::new(core.clone(), label, action, window, cx));
    let focus = picker.read(cx).query.focus_handle(cx);
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            focus.focus(window, cx);
        }
        crate::controls::dialog_frame(dialog, cx)
            .title(t(label))
            .width(window.viewport_size().width.min(px(540.)) - px(32.))
            .child(picker.clone())
    });
}

struct AccountForm {
    core: Entity<Core>,
    query: Entity<InputState>,
    selection: Option<PlayerSummary>,
    reason: Entity<InputState>,
    expires: Entity<DatePickerState>,
    label: &'static str,
    action: AccountAction,
    search: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl AccountForm {
    fn new(
        core: Entity<Core>,
        label: &'static str,
        action: AccountAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = line(
            "",
            Some(t("tournaments.organisers.fafNamePlaceholder")),
            window,
            cx,
        );
        let reason = line(
            "",
            Some(t("tournaments.bans.reasonPlaceholder")),
            window,
            cx,
        );
        let expires = expiry_picker(None, window, cx);
        let query_changed = cx.subscribe_in(&query, window, |this, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.schedule_search(cx);
                cx.notify();
            }
        });
        let state = cx.subscribe_in(&core, window, |_, _, event: &StateChanged, _, cx| {
            if event.touches(Slice::Tourney) {
                cx.notify();
            }
        });
        Self {
            core,
            query,
            selection: None,
            reason,
            expires,
            label,
            action,
            search: Task::ready(()),
            _subscriptions: [query_changed, state],
        }
    }

    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        self.search = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = this.update(cx, |this, cx| this.send_search(cx));
        });
    }

    fn send_search(&self, cx: &App) {
        let query = self
            .query
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(40)
            .collect::<String>();
        self.core
            .read(cx)
            .dispatch(TourneyRead::SearchAccounts { query });
    }

    fn choose(&mut self, account: PlayerSummary, window: &mut Window, cx: &mut Context<Self>) {
        if busy(&self.core, cx) {
            return;
        }
        self.search = Task::ready(());
        self.core.read(cx).dispatch(TourneyRead::ClearAccountSearch);
        match &self.action {
            AccountAction::Grant(grant) => {
                site_write(&self.core, grant(&account), cx);
                window.close_dialog(cx);
            }
            AccountAction::Ban(_) => {
                self.selection = Some(account);
                cx.notify();
            }
        }
    }

    fn results(&self, search: &AccountSearch, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        if query.is_empty() || !search.is_current(query) {
            return div().into_any_element();
        }
        match &search.status {
            TourneyLoadStatus::Loading => {
                return muted(t("tournaments.admin.searching"), &colors).into_any_element()
            }
            TourneyLoadStatus::Failed { reason, .. } => {
                return panel(&colors)
                    .child(
                        div()
                            .text_color(colors.color("error-text"))
                            .child(reason.clone()),
                    )
                    .child(
                        button("tournament-account-retry", t("common.retry"))
                            .on_click(cx.listener(|this, _, _, cx| this.send_search(cx))),
                    )
                    .into_any_element();
            }
            TourneyLoadStatus::Ready if search.matches.is_empty() => {
                return muted(t("tournaments.admin.noAccountFound"), &colors).into_any_element();
            }
            _ => {}
        }
        let disabled = busy(&self.core, cx);
        div()
            .id("tournament-account-results")
            .pr(crate::scrollbars::GUTTER)
            .max_h(px(260.))
            .overflow_y_scrollbar()
            .child(
                column(&colors)
                    .gap_0()
                    .children(search.matches.iter().map(|account| {
                        let picked = account.clone();
                        row(&colors)
                            .child(
                                div()
                                    .flex_1()
                                    .child(player_chip(account, None, true, &colors))
                                    .child(muted(
                                        t_args(
                                            "tournaments.bans.banning",
                                            &[("name", &account.login)],
                                        ),
                                        &colors,
                                    )),
                            )
                            .child(
                                button(
                                    ("tournament-account-select", account.id as usize),
                                    t("tournaments.bans.choose"),
                                )
                                .disabled(disabled)
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.choose(picked.clone(), window, cx)
                                    },
                                )),
                            )
                    })),
            )
            .into_any_element()
    }
}

impl Render for AccountForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let cancel = || {
            button("tournament-account-cancel", t("common.cancel"))
                .on_click(|_, window, cx| window.close_dialog(cx))
        };
        if let Some(account) = &self.selection {
            return column(&colors)
                .child(player_chip(account, None, true, &colors))
                .child(field(
                    t("tournaments.bans.reason"),
                    Input::new(&self.reason)
                        .bg(colors.bg)
                        .aria_label(t("tournaments.bans.reason")),
                    &colors,
                ))
                .child(field(
                    t("tournaments.bans.expires"),
                    DatePicker::new(&self.expires)
                        .placeholder(t("tournaments.bans.noExpiry"))
                        .cleanable(true),
                    &colors,
                ))
                .child(muted(t("tournaments.bans.expiresHint"), &colors))
                .child(
                    actions(&colors).justify_end().child(cancel()).child(
                        button("tournament-ban-save", t(self.label))
                            .danger()
                            .disabled(busy(&self.core, cx))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let (Some(account), AccountAction::Ban(scope)) =
                                    (&this.selection, &this.action)
                                else {
                                    return;
                                };
                                if !busy(&this.core, cx) {
                                    let write = scope.set(
                                        account.id,
                                        account.login.clone(),
                                        this.reason.read(cx).value().chars().take(300).collect(),
                                        expiry(this.expires.read(cx).date_time()),
                                    );
                                    site_write(&this.core, write, cx);
                                    window.close_dialog(cx);
                                }
                            })),
                    ),
                );
        }
        let query = self.query.read(cx).value().to_string();
        let search = self
            .core
            .read(cx)
            .read(|state| state.tourney.account_search.clone());
        column(&colors)
            .child(field(
                t("tournaments.organisers.fafName"),
                Input::new(&self.query)
                    .bg(colors.bg)
                    .aria_label(t("tournaments.organisers.fafName")),
                &colors,
            ))
            .child(self.results(&search, query.trim(), cx))
            .child(actions(&colors).justify_end().child(cancel()))
    }
}

fn expiry(value: DateTime) -> Option<u32> {
    let DateTime::Single(Some(value)) = value else {
        return None;
    };
    let timestamp = value.in_tz("UTC").ok()?.timestamp().as_second();
    u32::try_from(timestamp).ok()
}

fn expiry_picker(saved: Option<u32>, window: &mut Window, cx: &mut App) -> Entity<DatePickerState> {
    cx.new(|cx| {
        let mut state = DatePickerState::new(window, cx)
            .date_format("%Y-%m-%d")
            .disabled_matcher(Matcher::interval(
                "1970-01-01".parse().ok(),
                iso_day(u32::MAX).parse().ok(),
            ));
        if let Some(seconds) = saved {
            let day = iso_day(seconds);
            state.set_date(Date::Single(day.parse().ok()), window, cx);
        }
        state
    })
}

fn open_ban_edit(
    core: Entity<Core>,
    scope: BanScope,
    ban: TourneyBan,
    window: &mut Window,
    cx: &mut App,
) {
    let expires = expiry_picker(ban.expires, window, cx);
    window.open_dialog(cx, move |dialog, _, cx| {
        let colors = tokens(cx).clone();
        let (core, expires, scope, ban) =
            (core.clone(), expires.clone(), scope.clone(), ban.clone());
        crate::controls::dialog_frame(dialog, cx)
            .title(t("tournaments.bans.expires"))
            .width(px(360.))
            .child(
                column(&colors)
                    .child(heading(ban.name.clone()))
                    .child(
                        DatePicker::new(&expires)
                            .placeholder(t("tournaments.bans.noExpiry"))
                            .cleanable(true),
                    )
                    .child(
                        actions(&colors)
                            .justify_end()
                            .child(
                                button("tournament-ban-edit-cancel", t("common.cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                button("tournament-ban-edit-save", t("tournaments.ffa.save"))
                                    .primary()
                                    .disabled(busy(&core, cx))
                                    .on_click(move |_, window, cx| {
                                        if !busy(&core, cx) {
                                            let write = scope.set(
                                                ban.faf_id,
                                                ban.name.clone(),
                                                String::new(),
                                                expiry(expires.read(cx).date_time()),
                                            );
                                            site_write(&core, write, cx);
                                            window.close_dialog(cx);
                                        }
                                    }),
                            ),
                    ),
            )
    });
}
