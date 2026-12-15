//! Role-scoped site console. The service supplies the role and its documents.

use faf_domain::state::tourney::{
    AccessKind, AccessRequest, ConsoleRole, ListedAccount, SiteAdminData,
};
use gpui_kit::component::{Disableable, Selectable};

use super::moderation::{confirmation, grant_button, BanScope};
use super::*;

mod articles;
mod proposals;
pub(in crate::views::tournaments) use proposals::{take_dialog, ProposalTake};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConsoleTab {
    Proposals,
    Requests,
    Admins,
    Directors,
    Bans,
    Logs,
    Archived,
    Articles,
}

impl ConsoleTab {
    fn key(self) -> &'static str {
        match self {
            Self::Proposals => "tournaments.console.tabProposals",
            Self::Requests => "tournaments.console.tabRequests",
            Self::Admins => "tournaments.console.tabSiteAdmins",
            Self::Directors => "tournaments.console.tabDirectors",
            Self::Bans => "tournaments.console.tabBans",
            Self::Logs => "tournaments.console.tabLogs",
            Self::Archived => "tournaments.console.tabArchived",
            Self::Articles => "tournaments.console.tabArticles",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Proposals => "flag",
            Self::Requests => "bell",
            Self::Admins => "shield",
            Self::Directors => "crown",
            Self::Bans => "userX",
            Self::Logs => "activity",
            Self::Archived => "folder",
            Self::Articles => "book",
        }
    }

    fn count(self, data: &SiteAdminData) -> Option<usize> {
        match self {
            Self::Proposals => data.proposals.as_ref().map(|queue| queue.pending.len()),
            Self::Requests => Some(
                [
                    &data.host_requests,
                    &data.editor_requests,
                    &data.importer_requests,
                ]
                .into_iter()
                .flatten()
                .filter(|request| request.status == "pending")
                .count(),
            ),
            Self::Admins => Some(data.site_admins.len()),
            Self::Directors => Some(data.directors.len()),
            Self::Bans => Some(data.bans.iter().filter(|ban| !ban.expired).count()),
            Self::Logs => None,
            Self::Archived => Some(data.archived.len()),
            Self::Articles => Some(
                data.articles
                    .iter()
                    .filter(|article| !article.archived)
                    .count(),
            ),
        }
    }
}

const GROUPS: [(&str, &[ConsoleTab]); 3] = [
    (
        "tournaments.console.groupAccess",
        &[
            ConsoleTab::Proposals,
            ConsoleTab::Requests,
            ConsoleTab::Admins,
            ConsoleTab::Directors,
        ],
    ),
    (
        "tournaments.console.groupModeration",
        &[ConsoleTab::Bans, ConsoleTab::Logs],
    ),
    (
        "tournaments.console.groupContent",
        &[ConsoleTab::Archived, ConsoleTab::Articles],
    ),
];

fn console_tabs(data: &SiteAdminData) -> Vec<ConsoleTab> {
    match data.role {
        ConsoleRole::Editor => vec![ConsoleTab::Articles],
        ConsoleRole::Admin | ConsoleRole::Director => GROUPS
            .iter()
            .flat_map(|(_, tabs)| tabs.iter().copied())
            .filter(|tab| match tab {
                ConsoleTab::Admins => data.role == ConsoleRole::Admin,
                ConsoleTab::Proposals => data.proposals.is_some(),
                _ => true,
            })
            .collect(),
    }
}

struct ConsolePageData {
    counts: Vec<(ConsoleTab, Option<usize>)>,
    selected: ConsoleTab,
    document: SiteAdminData,
    log_count: usize,
}

impl ConsolePageData {
    fn read(data: &SiteAdminData, selected: Option<ConsoleTab>) -> Self {
        let tabs = console_tabs(data);
        let selected = selected.filter(|tab| tabs.contains(tab)).unwrap_or(tabs[0]);
        let counts = tabs.into_iter().map(|tab| (tab, tab.count(data))).collect();
        let mut document = SiteAdminData {
            role: data.role,
            oauth: data.oauth,
            me: data.me,
            ..Default::default()
        };
        match selected {
            ConsoleTab::Proposals => document.proposals.clone_from(&data.proposals),
            ConsoleTab::Requests => {
                document.host_requests.clone_from(&data.host_requests);
                document.host_allowed.clone_from(&data.host_allowed);
                document.editor_requests.clone_from(&data.editor_requests);
                document.editor_allowed.clone_from(&data.editor_allowed);
                document
                    .importer_requests
                    .clone_from(&data.importer_requests);
                document.importer_allowed.clone_from(&data.importer_allowed);
            }
            ConsoleTab::Admins => document.site_admins.clone_from(&data.site_admins),
            ConsoleTab::Directors => document.directors.clone_from(&data.directors),
            ConsoleTab::Bans => document.bans.clone_from(&data.bans),
            ConsoleTab::Archived => document.archived.clone_from(&data.archived),
            ConsoleTab::Articles => document.articles.clone_from(&data.articles),
            ConsoleTab::Logs => {} // The virtual list copies the visible rows.
        }
        Self {
            counts,
            selected,
            document,
            log_count: data.logs.len(),
        }
    }
}

impl SitePages {
    pub(super) fn console(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let (stand_down, busy, status, data, base) = self.core.read(cx).read(|state| {
            let tourney = &state.tourney;
            let site = &tourney.site;
            (
                site.account.site_admin_account && site.account.admin_stand_down,
                tourney.pending.is_some(),
                site.console_status.clone(),
                site.console
                    .as_deref()
                    .map(|data| ConsolePageData::read(data, self.console_tab)),
                tourney.asset_base.clone(),
            )
        });
        if stand_down {
            return panel(&colors)
                .child(title(t("tournaments.console.offTitle")))
                .child(muted(t("tournaments.console.offHint"), &colors))
                .child(
                    actions(&colors).child(
                        button(
                            "tournament-console-switch-on",
                            t("tournaments.console.switchOn"),
                        )
                        .primary()
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.write(SiteWrite::StandDown { on: false }, cx)
                        })),
                    ),
                )
                .into_any_element();
        }
        let Some(ConsolePageData {
            counts,
            selected,
            document: data,
            log_count,
        }) = data.filter(|_| !matches!(status, TourneyLoadStatus::Failed { .. }))
        else {
            return self.load_message(&status, cx);
        };
        let narrow = window.viewport_size().width < px(900.);
        let side = (counts.len() > 1).then(|| {
            let groups = GROUPS.into_iter().filter_map(|(key, group)| {
                let available: Vec<_> = counts
                    .iter()
                    .filter(|(tab, _)| group.contains(tab))
                    .copied()
                    .collect();
                if available.is_empty() {
                    return None;
                }
                let buttons = available.into_iter().map(|(tab, count)| {
                    let label = t(tab.key());
                    let active = tab == selected;
                    let urgent = matches!(tab, ConsoleTab::Proposals | ConsoleTab::Requests)
                        && count.is_some_and(|count| count > 0);
                    crate::controls::button(("tournament-console-tab", tab as usize))
                        .ghost()
                        .selected(active)
                        .h(px(34.))
                        .px(px(10.))
                        .w_full()
                        .rounded(colors.radius("sm"))
                        .text_color(if active { colors.text } else { colors.muted })
                        .when(active, |button| button.bg(colors.surface_hover))
                        .accessibility_label(match count {
                            Some(count) => format!("{label} ({count})"),
                            None => label.clone(),
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .w_full()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .flex_none()
                                        .child(crate::theme::icon(tab.icon()).size(px(16.))),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(13.))
                                        .when(active, |label| {
                                            label.font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .child(label),
                                )
                                .children(count.map(|count| {
                                    badge(count.to_string(), &colors)
                                        .py(px(0.))
                                        .text_size(px(11.))
                                        .when(urgent, |badge| {
                                            badge
                                                .bg(colors.warn.opacity(0.16))
                                                .text_color(colors.color("warn-text"))
                                        })
                                })),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.console_tab = Some(tab);
                            this.scroll.set_offset(Point::default());
                            cx.notify();
                        }))
                });
                Some(
                    column(&colors)
                        .gap(px(2.))
                        .child(
                            muted(t(key).to_uppercase(), &colors)
                                .px(px(10.))
                                .py(colors.space(1))
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .children(buttons),
                )
            });
            panel(&colors)
                .flex_none()
                .p(colors.space(2))
                .rounded(colors.radius("lg"))
                .bg(colors.surface_raised)
                .when(narrow, |panel| panel.w_full())
                .when(!narrow, |panel| panel.w(px(220.)))
                .children(groups)
        });
        let body = match selected {
            ConsoleTab::Proposals => data
                .proposals
                .as_ref()
                .map(|queue| self.proposals(queue, busy, cx))
                .unwrap_or_else(div)
                .into_any_element(),
            ConsoleTab::Requests => self.requests(&data, &base, busy, cx).into_any_element(),
            ConsoleTab::Admins | ConsoleTab::Directors => self
                .role_list(&data, selected == ConsoleTab::Admins, busy, cx)
                .into_any_element(),
            ConsoleTab::Bans => self
                .ban_panel(BanScope::Global, &data.bans, busy, cx)
                .into_any_element(),
            ConsoleTab::Logs => self.logs(log_count, cx).into_any_element(),
            ConsoleTab::Archived => self.archived(&data, busy, cx).into_any_element(),
            ConsoleTab::Articles => self
                .console_articles(&data, &base, busy, cx)
                .into_any_element(),
        };
        let role_key = match data.role {
            ConsoleRole::Admin => "tournaments.site.siteAdmin",
            ConsoleRole::Director => "tournaments.site.director",
            ConsoleRole::Editor => "tournaments.site.editor",
        };
        column(&colors)
            .gap(colors.space(4))
            .child(
                column(&colors)
                    .items_start()
                    .gap(px(6.))
                    .child(badge(t(role_key), &colors))
                    .child(title(t("tournaments.console.title"))),
            )
            .when(data.role == ConsoleRole::Director, |page| {
                page.child(
                    panel(&colors)
                        .flex_row()
                        .gap(colors.space(2))
                        .bg(colors.surface_raised)
                        .child(crate::theme::icon("info").size(px(16.)))
                        .child(muted(t("tournaments.console.directorNote"), &colors)),
                )
            })
            .child(
                div()
                    .flex()
                    .when(narrow, |body| body.flex_col())
                    .items_start()
                    .w_full()
                    .gap(colors.space(4))
                    .children(side)
                    .child(div().w_full().flex_1().min_w_0().child(body)),
            )
            .into_any_element()
    }

    fn requests(&self, data: &SiteAdminData, base: &str, busy: bool, cx: &App) -> Div {
        let colors = tokens(cx);
        let items = [
            RequestGroup {
                kind: AccessKind::Host,
                requests: &data.host_requests,
                allowed: &data.host_allowed,
                heading: "tournaments.console.hostingHeading",
                allowed_label: "tournaments.console.allowedHost",
                grant_label: "tournaments.console.allowHost",
                link: None,
            },
            RequestGroup {
                kind: AccessKind::Editor,
                requests: &data.editor_requests,
                allowed: &data.editor_allowed,
                heading: "tournaments.console.editorsHeading",
                allowed_label: "tournaments.console.allowedEditor",
                grant_label: "tournaments.console.makeEditor",
                link: Some(("tournaments.console.editorsIntro", "/editor")),
            },
            RequestGroup {
                kind: AccessKind::Importer,
                requests: &data.importer_requests,
                allowed: &data.importer_allowed,
                heading: "tournaments.console.importersHeading",
                allowed_label: "tournaments.console.allowedImporter",
                grant_label: "tournaments.console.makeImporter",
                link: Some(("tournaments.console.importersIntro", "/importer")),
            },
        ];
        column(colors)
            .when(!data.oauth, |page| {
                page.child(muted(t("tournaments.console.noOauth"), colors))
            })
            .children(
                items
                    .into_iter()
                    .map(|group| self.request_group(group, base, busy, colors)),
            )
    }

    fn request_group(
        &self,
        group: RequestGroup<'_>,
        base: &str,
        busy: bool,
        colors: &Tokens,
    ) -> Div {
        let kind = group.kind;
        let (waiting, past): (Vec<_>, Vec<_>) = group
            .requests
            .iter()
            .partition(|request| request.status == "pending");
        panel(colors)
            .child(
                actions(colors)
                    .child(heading(t(group.heading)))
                    .child(badge(waiting.len().to_string(), colors)),
            )
            .when_some(group.link, |section, (intro, path)| {
                section.child(muted(t(intro), colors)).when_some(
                    asset_url(base, path),
                    |section, link| {
                        let destination = link.clone();
                        section.child(
                            actions(colors)
                                .child(
                                    button(
                                        ("tournament-permission-link", kind as usize),
                                        link.clone(),
                                    )
                                    .ghost()
                                    .on_click(move |_, _, cx| cx.open_url(&destination)),
                                )
                                .child(
                                    button(
                                        ("tournament-permission-copy", kind as usize),
                                        t("tournaments.publish.copy"),
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                link.clone(),
                                            ))
                                        },
                                    ),
                                ),
                        )
                    },
                )
            })
            .child(heading(t("tournaments.console.pendingRequests")))
            .when(waiting.is_empty(), |section| {
                section.child(muted(t("tournaments.console.nothingWaiting"), colors))
            })
            .children(
                waiting
                    .into_iter()
                    .map(|request| self.request_row(kind, request, busy, colors)),
            )
            .child(
                actions(colors)
                    .child(heading(t(group.allowed_label)))
                    .child(div().flex_1())
                    .child(grant_button(
                        ("tournament-console-grant", kind as usize),
                        group.grant_label,
                        busy,
                        &self.core,
                        move |player| SiteWrite::Grant {
                            kind,
                            faf_id: player.id,
                            name: player.login.clone(),
                        },
                    )),
            )
            .when(group.allowed.is_empty(), |section| {
                section.child(muted(t("tournaments.console.nobodyYet"), colors))
            })
            .children(group.allowed.iter().map(|account| {
                account_row(account, false, colors).child(confirmation(
                    (
                        SharedString::from(format!("tournament-revoke-{}", kind as usize)),
                        account.faf_id as usize,
                    ),
                    "tournaments.console.revoke",
                    t("tournaments.console.revokeConfirm"),
                    SiteWrite::Revoke {
                        kind,
                        faf_id: account.faf_id,
                    },
                    busy,
                    &self.core,
                ))
            }))
            .when(!past.is_empty(), |section| {
                section
                    .child(heading(t("tournaments.console.pastDecisions")))
                    .child(console_header(&DECISION_COLUMNS, colors))
            })
            .children(past.into_iter().map(|request| {
                let decision = match request.status.as_str() {
                    "approved" => t("tournaments.console.approved"),
                    "denied" => t("tournaments.console.denied"),
                    other => other.to_owned(),
                };
                console_cells(
                    [
                        column(colors)
                            .gap_0()
                            .child(request.faf_name.clone())
                            .child(muted(
                                t_args(
                                    "tournaments.console.fafId",
                                    &[("id", &request.faf_id.to_string())],
                                ),
                                colors,
                            ))
                            .when(!request.message.is_empty(), |cell| {
                                cell.child(muted(request.message.clone(), colors))
                            })
                            .into_any_element(),
                        badge(decision, colors).into_any_element(),
                        column(colors)
                            .gap_0()
                            .child(date(request.decided_at, true))
                            .when(!request.decided_by.is_empty(), |cell| {
                                cell.child(muted(request.decided_by.clone(), colors))
                            })
                            .into_any_element(),
                    ],
                    colors,
                )
            }))
    }

    fn request_row(
        &self,
        kind: AccessKind,
        request: &AccessRequest,
        busy: bool,
        colors: &Tokens,
    ) -> Div {
        let index = request.faf_id as usize;
        row(colors)
            .child(
                column(colors)
                    .gap(colors.space(1))
                    .flex_1()
                    .min_w(px(180.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(request.faf_name.clone()),
                    )
                    .child(muted(
                        t_args(
                            "tournaments.console.fafId",
                            &[("id", &request.faf_id.to_string())],
                        ),
                        colors,
                    ))
                    .when(!request.message.is_empty(), |row| {
                        row.child(div().child(request.message.clone()))
                    }),
            )
            .child(muted(date(request.at, true), colors))
            .children([true, false].into_iter().map(|approve| {
                let id = request.id.clone();
                let core = self.core.clone();
                button(
                    (
                        SharedString::from(format!(
                            "tournament-request-{}-{approve}-{id}",
                            kind as usize
                        )),
                        index,
                    ),
                    t(if approve {
                        "tournaments.console.approve"
                    } else {
                        "tournaments.console.deny"
                    }),
                )
                .disabled(busy)
                .when(approve, |button| button.primary())
                .on_click(move |_, _, cx| {
                    site_write(
                        &core,
                        SiteWrite::Decide {
                            kind,
                            id: id.clone(),
                            approve,
                        },
                        cx,
                    )
                })
            }))
    }

    fn role_list(&self, data: &SiteAdminData, admins: bool, busy: bool, cx: &App) -> Div {
        let colors = tokens(cx);
        let (list, title, hint, empty, add) = if admins {
            (
                &data.site_admins,
                "tournaments.console.tabSiteAdmins",
                t("tournaments.console.siteAdminsHint"),
                "tournaments.console.siteAdminsNone",
                "tournaments.console.makeSiteAdmin",
            )
        } else {
            (
                &data.directors,
                "tournaments.console.directorsTitle",
                format!(
                    "{} {}",
                    t("tournaments.console.directorsHint"),
                    t("tournaments.console.directorsHint2")
                ),
                "tournaments.console.directorsNone",
                "tournaments.console.makeDirector",
            )
        };
        panel(colors)
            .child(
                actions(colors)
                    .child(heading(t(title)))
                    .child(badge(list.len().to_string(), colors))
                    .child(div().flex_1())
                    .child(grant_button(
                        "tournament-console-role-add",
                        add,
                        busy,
                        &self.core,
                        move |player| {
                            let (faf_id, name) = (player.id, player.login.clone());
                            if admins {
                                SiteWrite::SiteAdminGrant { faf_id, name }
                            } else {
                                SiteWrite::DirectorGrant { faf_id, name }
                            }
                        },
                    )),
            )
            .child(muted(hint, colors))
            .when(list.is_empty(), |section| {
                section.child(muted(t(empty), colors))
            })
            .children(list.iter().map(|entry| {
                let faf_id = entry.faf_id;
                let mine = data.me == Some(faf_id);
                let (question, write) = match (admins, mine) {
                    (true, true) => (
                        "tournaments.console.removeSelfAdmin",
                        SiteWrite::SiteAdminRevoke { faf_id },
                    ),
                    (true, false) => (
                        "tournaments.console.removeAdmin",
                        SiteWrite::SiteAdminRevoke { faf_id },
                    ),
                    (false, true) => (
                        "tournaments.console.removeSelfDirector",
                        SiteWrite::DirectorRevoke { faf_id },
                    ),
                    (false, false) => (
                        "tournaments.console.removeDirector",
                        SiteWrite::DirectorRevoke { faf_id },
                    ),
                };
                account_row(entry, mine, colors).child(confirmation(
                    ("tournament-console-role-remove", faf_id as usize),
                    "tournaments.console.remove",
                    t(question),
                    write,
                    busy,
                    &self.core,
                ))
            }))
    }

    fn logs(&self, count: usize, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let rows = crate::scrollbars::uniform(
            uniform_list(
                "tournament-console-log-rows",
                count,
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    let colors = tokens(cx);
                    let entries = this.core.read(cx).read(|state| {
                        state
                            .tourney
                            .site
                            .console
                            .as_ref()
                            .map(|console| {
                                range
                                    .filter_map(|index| console.logs.get(index).cloned())
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    });
                    entries
                        .into_iter()
                        .map(|entry| {
                            console_row(
                                [
                                    date(entry.at, true),
                                    [log_action(&entry.action), entry.detail]
                                        .into_iter()
                                        .filter(|value| !value.is_empty())
                                        .collect::<Vec<_>>()
                                        .join(" · "),
                                    entry.tournament_name,
                                    entry.actor_name,
                                    entry.ip,
                                ],
                                colors,
                            )
                            .id(SharedString::from(entry.id))
                            .role(Role::Row)
                            .h(px(42.))
                            .into_any_element()
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .h(px(420.))
            .w_full(),
            None,
        );
        panel(&colors)
            .child(heading(t("tournaments.console.logTitle")))
            .child(muted(t("tournaments.console.logHint"), &colors))
            .when(count == 0, |panel| {
                panel.child(muted(t("tournaments.console.logNone"), &colors))
            })
            .when(count > 0, |panel| {
                panel
                    .child(console_header(&LOG_COLUMNS, &colors))
                    .child(rows)
            })
    }

    fn archived(&self, data: &SiteAdminData, busy: bool, cx: &App) -> Div {
        let colors = tokens(cx);
        panel(colors)
            .child(heading(t("tournaments.console.archivedTitle")))
            .child(muted(t("tournaments.console.archivedHint"), colors))
            .when(data.archived.is_empty(), |page| {
                page.child(muted(t("tournaments.console.archivedNone"), colors))
            })
            .when(!data.archived.is_empty(), |page| {
                page.child(console_header(&ARCHIVE_COLUMNS, colors))
            })
            .children(data.archived.iter().map(|event| {
                let core = self.core.clone();
                let event_id = event.id.clone();
                let buttons = actions(colors).when(data.role == ConsoleRole::Admin, |row| {
                    row.child(
                        button(
                            scoped_id("tournament-console-restore", &event.id),
                            t("tournaments.console.restore"),
                        )
                        .disabled(busy)
                        .on_click(move |_, _, cx| {
                            site_write(
                                &core,
                                SiteWrite::Restore {
                                    tournament_id: event_id.clone(),
                                },
                                cx,
                            )
                        }),
                    )
                    .child(
                        confirmation(
                            scoped_id("tournament-console-delete", &event.id),
                            "tournaments.console.delete",
                            t("tournaments.console.deleteConfirm"),
                            SiteWrite::DeleteTournament {
                                tournament_id: event.id.clone(),
                            },
                            busy,
                            &self.core,
                        )
                        .danger(),
                    )
                });
                console_cells(
                    [
                        event.name.clone().into_any_element(),
                        t(status(event.status, false, false, colors).0).into_any_element(),
                        event.players.to_string().into_any_element(),
                        date(event.at, true).into_any_element(),
                        buttons.into_any_element(),
                    ],
                    colors,
                )
            }))
    }
}

const LOG_COLUMNS: [&str; 5] = [
    "tournaments.console.when",
    "tournaments.console.action",
    "tournaments.console.tournament",
    "tournaments.console.who",
    "tournaments.console.ipColumn",
];

const DECISION_COLUMNS: [&str; 3] = [
    "tournaments.console.colAccount",
    "tournaments.console.colDecision",
    "tournaments.console.colDecided",
];

const ARCHIVE_COLUMNS: [&str; 5] = [
    "tournaments.console.tournament",
    "tournaments.console.colStatus",
    "tournaments.console.colPlayers",
    "tournaments.console.colArchivedAt",
    "",
];

fn console_header<const N: usize>(keys: &[&str; N], colors: &Tokens) -> Div {
    console_row(
        keys.map(|key| {
            if key.is_empty() {
                String::new()
            } else {
                t(key)
            }
        }),
        colors,
    )
    .bg(colors.surface_raised)
    .text_color(colors.muted)
    .text_size(px(11.))
    .font_weight(FontWeight::SEMIBOLD)
}

fn console_row<const N: usize>(values: [String; N], colors: &Tokens) -> Div {
    console_cells(values.map(IntoElement::into_any_element), colors)
}

fn console_cells<const N: usize>(cells: [AnyElement; N], colors: &Tokens) -> Div {
    div()
        .flex()
        .w_full()
        .items_center()
        .gap(colors.space(2))
        .px(colors.space(2))
        .py(colors.space(2))
        .border_b_1()
        .border_color(colors.border)
        .children(cells.map(|cell| div().flex_1().min_w_0().child(cell)))
}

struct RequestGroup<'a> {
    kind: AccessKind,
    requests: &'a [AccessRequest],
    allowed: &'a [ListedAccount],
    heading: &'static str,
    allowed_label: &'static str,
    grant_label: &'static str,
    link: Option<(&'static str, &'static str)>,
}

fn account_row(account: &ListedAccount, mine: bool, colors: &Tokens) -> Div {
    row(colors).child(
        column(colors)
            .gap(colors.space(1))
            .flex_1()
            .min_w(px(160.))
            .child(
                actions(colors)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(account.name.clone()),
                    )
                    .when(mine, |line| {
                        line.child(badge(t("tournaments.console.you"), colors))
                    })
                    .when(account.stand_down, |line| {
                        line.child(badge(t("tournaments.site.powersOff"), colors))
                    }),
            )
            .child(muted(
                t_args(
                    "tournaments.console.fafId",
                    &[("id", &account.faf_id.to_string())],
                ),
                colors,
            ))
            .child(muted(
                t_args(
                    "tournaments.console.added",
                    &[("when", &date(account.at, true)), ("by", &account.by)],
                ),
                colors,
            )),
    )
}

fn log_action(action: &str) -> String {
    let key = match action {
        "tournament_created" => "tournaments.console.logCreated",
        "tournament_deleted" => "tournaments.console.logDeleted",
        "tournament_archived" => "tournaments.console.logArchived",
        "tournament_restored" => "tournaments.console.logRestored",
        "tournament_published" => "tournaments.console.logPublished",
        "host_access_requested" => "tournaments.console.logRequested",
        "host_access_granted" => "tournaments.console.logGranted",
        "host_access_denied" => "tournaments.console.logDenied",
        "host_access_revoked" => "tournaments.console.logRevoked",
        "proposal_submitted" => "tournaments.console.logProposalSubmitted",
        "proposal_withdrawn" => "tournaments.console.logProposalWithdrawn",
        "proposal_taken" => "tournaments.console.logProposalTaken",
        "proposal_declined" => "tournaments.console.logProposalDeclined",
        "proposal_timeout" => "tournaments.console.logProposalTimeout",
        "proposal_released" => "tournaments.console.logProposalReleased",
        "proposal_unlocked" => "tournaments.console.logProposalUnlocked",
        "proposal_dropped" => "tournaments.console.logProposalDropped",
        "proposal_days_changed" => "tournaments.console.logProposalDays",
        _ => return action.to_owned(),
    };
    t(key)
}
