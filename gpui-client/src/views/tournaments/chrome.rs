use faf_domain::state::tourney::{
    PendingItem, PendingSummary, SiteWrite, TourneyLoadStatus, TourneyRead,
};
use faf_domain::state::RequestFailureKind;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::IconName;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args, t_count};
use crate::theme::{tokens, Tokens};

use super::{banner, event_frame::Section, Chrome, SitePage, TournamentsView};

pub(super) fn section_tab(
    id: impl Into<ElementId>,
    active: bool,
    colors: &Tokens,
) -> Stateful<Div> {
    let text = colors.text;
    let hover = colors.surface_hover;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(colors.space(2))
        .h(px(42.))
        .px(px(14.))
        .mb(px(-1.))
        .border_b_2()
        .border_color(if active { text } else { text.opacity(0.) })
        .text_size(px(13.))
        .font_weight(FontWeight(550.))
        .text_color(if active { text } else { colors.muted })
        .hover(move |style| style.text_color(text))
        .focus_visible(move |style| style.bg(hover))
        .cursor_pointer()
}

pub(super) fn count_chip(label: String, attention: bool, colors: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(20.))
        .h(px(18.))
        .px(px(5.))
        .rounded(colors.radius("sm") - px(2.))
        .bg(if attention {
            colors.accent
        } else {
            colors.surface_raised
        })
        .text_color(if attention { colors.bg } else { colors.muted })
        .text_size(px(11.))
        .font_weight(FontWeight(550.))
        .child(label)
}

impl TournamentsView {
    pub(super) fn status_banners(
        &self,
        chrome: &Chrome,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut notices = Vec::new();
        if let TourneyLoadStatus::Failed { reason, kind } = &chrome.status {
            notices.push(
                error_notice(
                    "tourney-list-error",
                    t_args(
                        "tournaments.loadFailed",
                        &[("reason", &failure_text(reason, *kind))],
                    ),
                )
                .action(
                    crate::controls::button("retry-tournament-list")
                        .label(t("common.retry"))
                        .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                )
                .into_any_element(),
            );
        }
        if let Some((reason, kind)) = &chrome.action_error {
            notices.push(
                error_notice("tourney-action-error", failure_text(reason, *kind))
                    .action(
                        crate::controls::button("dismiss-tourney-error")
                            .label(t("common.close"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dispatch(TourneyRead::DismissActionError, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        notices
    }

    pub(super) fn pending_banners(
        &self,
        pending: &PendingSummary,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let colors = tokens(cx).clone();
        let open_id = if self.page == SitePage::Events {
            self.selected.as_deref()
        } else {
            None
        };
        // The catalogue's own cards say what waits in them. This is for where
        // they are out of sight: another page, or an event in a narrow window.
        let catalogue = self.page == SitePage::Events
            && (self.stacked != Some(true) || self.list_visible || self.selected.is_none());
        let mut items = pending.items.iter().filter(|item| {
            let id = item.tournament_id.as_str();
            Some(id) != open_id && !(catalogue && self.events.shows(id))
        });
        let first = items.next();
        let mut notices = Vec::new();
        if let Some(first) = first {
            let section = Section::from_pending(first);
            let tournament_id = first.tournament_id.clone();
            let more = items.count();
            notices.push(
                banner(
                    format!("{} · {}", pending_text(first), first.tournament_name),
                    colors.text,
                    &colors,
                )
                .child(
                    crate::controls::button("tourney-pending-go")
                        .h(px(32.))
                        .primary()
                        .label(t("tournaments.pending.go"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_event(tournament_id.clone(), Some(section), window, cx)
                        })),
                )
                .when(more > 0, |notice| {
                    notice.child(div().text_color(colors.muted).child(t_args(
                        "tournaments.pending.more",
                        &[("count", &more.to_string())],
                    )))
                })
                .into_any_element(),
            );
        }
        if self.page != SitePage::Console {
            for (key, count, new, write, dismiss_title) in [
                (
                    "tournaments.pending.accessRequests",
                    pending.requests,
                    pending.new_requests,
                    SiteWrite::DismissRequests,
                    "tournaments.pending.dismissTitle",
                ),
                (
                    "tournaments.pending.proposals",
                    pending.proposals,
                    pending.new_proposals,
                    SiteWrite::DismissProposals,
                    "tournaments.pending.dismissProposalsTitle",
                ),
            ] {
                let Some(count) = count else { continue };
                let mut message = t_count(key, i64::from(count));
                if let Some(new) = new.filter(|new| *new < count) {
                    message.push(' ');
                    message.push_str(&t_count("tournaments.pending.newRequests", i64::from(new)));
                }
                notices.push(
                    banner(message, colors.warn, &colors)
                        .child(
                            crate::controls::button(key)
                                .h(px(32.))
                                .label(t("tournaments.pending.review"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_page(SitePage::Console, cx)
                                })),
                        )
                        .child(
                            crate::controls::button(dismiss_title)
                                .size(px(32.))
                                .icon(IconName::Close)
                                .accessibility_label(t("tournaments.pending.dismiss"))
                                .tooltip(t(dismiss_title))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.write_site(write.clone(), cx)
                                })),
                        )
                        .into_any_element(),
                );
            }
        }
        notices
    }
}

pub(super) fn failure_text(reason: &str, kind: RequestFailureKind) -> String {
    match kind {
        RequestFailureKind::Unauthorized => t("errors.cause.signIn"),
        RequestFailureKind::Offline if reason.to_ascii_lowercase().contains("timed out") => {
            t("errors.cause.timeout")
        }
        RequestFailureKind::Offline => t("errors.cause.offline"),
        RequestFailureKind::NotFound => t("errors.cause.notFound"),
        _ if reason.trim().is_empty() => t("errors.cause.unknown"),
        _ => reason.to_string(),
    }
}

pub(super) fn error_notice(id: &'static str, label: String) -> crate::notice::StatusNotice {
    crate::notice::StatusNotice::new(id, crate::notice::Tone::Error, label)
}

pub(super) fn pending_text(item: &PendingItem) -> String {
    let count = i64::from(item.count.unwrap_or(1));
    match item.kind.as_str() {
        "invite" => t("tournaments.pending.invite"),
        "requests" => t_count("tournaments.pending.requests", count),
        "confirm" => t("tournaments.pending.confirm"),
        "join" => t_count("tournaments.pending.join", count),
        "draft" => t("tournaments.pending.draft"),
        "veto" if item.text.to_ascii_lowercase().contains("ban") => {
            t("tournaments.pending.vetoBan")
        }
        "veto" => t("tournaments.pending.vetoPick"),
        "fveto" => t_count("tournaments.pending.fveto", count),
        "checkin" => t("tournaments.pending.checkin"),
        "prop" => {
            let text = item
                .text
                .split(':')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let word = |needle| {
                text.split(|ch: char| !ch.is_ascii_alphanumeric())
                    .any(|word| word == needle)
            };
            t(if word("took") {
                "tournaments.pending.propTaken"
            } else if word("declined") {
                "tournaments.pending.propDeclined"
            } else if word("gave") {
                "tournaments.pending.propGivenBack"
            } else {
                "tournaments.pending.propCameBack"
            })
        }
        _ => item.text.clone(),
    }
}
