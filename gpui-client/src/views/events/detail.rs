//! One occurrence, opened, in the panel beside the calendar: a port of
//! `ui/src/features/events/EventDetail.tsx`. The two things a chip cannot
//! do happen here: the links out, and the reminder.

use faf_domain::state::{ChangelogCommand, NavCommand, TourneyRead};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, IconName, Sizable};

use super::feed::{day_of, has_passed, Entry, Source};
use super::present::{
    category_color, category_label, entry_time, full_date, lead_label, origin_label, DEFAULT_LEAD,
    LEAD_TIMES,
};
use super::*;

/// Open the tab that owns this entry, on this entry.
fn open_source(core: &Entity<Core>, source: &Source, cx: &App) {
    let core = core.read(cx);
    match source {
        Source::Tourney(id) => {
            core.dispatch(NavCommand::Select {
                tab: Tab::Tournaments,
            });
            core.dispatch(TourneyRead::Select {
                tournament_id: id.clone(),
            });
        }
        Source::Patch(id) => {
            core.dispatch(NavCommand::Select {
                tab: Tab::Changelog,
            });
            core.dispatch(ChangelogCommand::Select { id: id.clone() });
        }
        // A catalogue entry's own destinations are its links.
        Source::Catalogue => {}
    }
}

fn remind(core: &Entity<Core>, entry: &Entry, lead_minutes: u32, cx: &App) {
    core.read(cx).dispatch(EventsCommand::Remind {
        occurrence_id: entry.id.clone(),
        title: entry.title.clone(),
        starts_at: u32::try_from(entry.starts_at).unwrap_or(0),
        lead_minutes,
    });
}

impl EventsView {
    pub(super) fn detail(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let panel = div()
            .id("events-detail")
            .role(Role::Complementary)
            .flex()
            .flex_col()
            .gap(colors.space(4))
            .min_w_0()
            .p(colors.space(4))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"));
        let Some(entry) = self.open.clone() else {
            // The panel holds its place with nothing picked, so the calendar
            // beside it does not change width on the first click.
            // The web `EmptyState`: at least 220 px tall, everything centred
            // and quiet but the title.
            return panel
                .aria_label(crate::i18n::label("events.detail.aria"))
                .p(px(8.))
                .child(
                    div()
                        .min_h(px(220.))
                        .p(colors.space(4))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(3.))
                        .text_center()
                        .text_color(colors.subtle)
                        .child(crate::theme::icon("calendar").size(px(20.)))
                        .child(
                            div()
                                .mt(px(7.))
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(colors.text)
                                .child(crate::i18n::label("events.detail.emptyTitle")),
                        )
                        .child(
                            div()
                                .max_w(px(300.))
                                .text_size(px(12.))
                                .child(crate::i18n::label("events.detail.emptyHint")),
                        ),
                )
                .into_any_element();
        };

        let time = entry_time(&entry);
        let over = has_passed(&entry, self.now);
        let lead = self.reminders.get(&entry.id).copied();
        let source_label = match entry.source {
            Source::Tourney(_) => Some(t("events.openTournament")),
            Source::Patch(_) => Some(t("events.openChangelog")),
            Source::Catalogue => None,
        };
        let tag = |content: Div| {
            content
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .py(px(2.))
                .text_size(px(12.))
                .bg(colors.surface_raised)
                .border_1()
                .rounded(colors.radius("pill"))
        };
        let official = entry.origin == EventOrigin::Official;
        let head = div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .id("events-detail-title")
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(entry.title.clone())
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(entry.title.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(
                        tag(div())
                            .text_color(colors.muted)
                            .border_color(colors.border)
                            .child(
                                div()
                                    .size(px(7.))
                                    .rounded_full()
                                    .bg(colors.color(category_color(entry.category))),
                            )
                            .child(t(category_label(entry.category))),
                    )
                    .child(
                        tag(div())
                            .text_color(if official { colors.text } else { colors.muted })
                            .border_color(if official {
                                colors.border_strong
                            } else {
                                colors.border
                            })
                            .child(
                                crate::theme::icon(if official { "shield" } else { "users" })
                                    .size(px(12.)),
                            )
                            .child(t(origin_label(entry.origin))),
                    ),
            );

        let fact = |icon: &str, content: Div| {
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .child(
                    div()
                        .flex_none()
                        .w(px(15.))
                        .pt(px(1.))
                        .text_color(colors.muted)
                        .child(crate::theme::icon(icon).size(px(15.))),
                )
                .child(content.flex_1().min_w_0())
        };
        let facts = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            // The time first, then the day, as the web panel lists them.
            .child(fact(
                "clock",
                if time.is_empty() {
                    div().child(crate::i18n::label("events.detail.allDay"))
                } else {
                    div().child(time.clone())
                },
            ))
            .child(fact("calendar", div().child(full_date(day_of(&entry)))))
            .when(!entry.host.is_empty(), |node| {
                node.child(fact(
                    "user",
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_color(colors.muted)
                                .child(crate::i18n::label("events.detail.host")),
                        )
                        .child(entry.host.clone()),
                ))
            });

        let summary = (!entry.summary.is_empty()).then(|| {
            div()
                .pt(colors.space(4))
                .border_t_1()
                .border_color(colors.border)
                .text_color(colors.muted)
                .child(entry.summary.clone())
        });

        // Nothing to remind about once it is over.
        let reminder = if over {
            div()
                .pt(colors.space(4))
                .border_t_1()
                .border_color(colors.border)
                .text_color(colors.muted)
                .child(crate::i18n::label("events.detail.over"))
                .into_any_element()
        } else {
            let (core, switch_entry) = (self.core.clone(), entry.clone());
            let (lead_core, lead_entry) = (self.core.clone(), entry.clone());
            let lead_menu = choice_menu(
                "events-lead",
                t(lead_label(lead.unwrap_or(DEFAULT_LEAD))),
                t("events.reminder.lead"),
                LEAD_TIMES
                    .iter()
                    .map(|&(minutes, key)| (minutes, t(key)))
                    .collect(),
                lead.unwrap_or(DEFAULT_LEAD),
                lead.is_none(),
                move |minutes, _, cx| remind(&lead_core, &lead_entry, minutes, cx),
            );
            div()
                .id("events-reminder")
                .role(Role::Group)
                .aria_label(crate::i18n::label("events.reminder.title"))
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .pt(colors.space(4))
                .border_t_1()
                .border_color(colors.border)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_none()
                                .pt(px(2.))
                                .text_color(colors.muted)
                                .child(Icon::new(IconName::Bell).with_size(px(15.))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(crate::i18n::label("events.reminder.title")),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(colors.muted)
                                        .child(crate::i18n::label("events.reminder.hint")),
                                ),
                        )
                        .child(
                            Switch::new("events-reminder-switch")
                                .checked(lead.is_some())
                                .cursor_pointer()
                                .accessibility_label(crate::i18n::label("events.reminder.title"))
                                .on_click(move |on: &bool, _, cx| {
                                    if *on {
                                        remind(&core, &switch_entry, DEFAULT_LEAD, cx);
                                    } else {
                                        core.read(cx).dispatch(EventsCommand::Forget {
                                            occurrence_id: switch_entry.id.clone(),
                                        });
                                    }
                                }),
                        ),
                )
                .child(div().w_full().child(lead_menu))
                .into_any_element()
        };

        let links: Vec<_> = entry
            .links
            .iter()
            .enumerate()
            .filter(|(_, link)| link.url.starts_with("https://"))
            .map(|(index, link)| {
                let url = link.url.clone();
                crate::controls::button(("events-link", index))
                    .w_full()
                    .h(px(32.))
                    .icon(IconName::ExternalLink)
                    .label(link.label.clone())
                    .tooltip(link.url.clone())
                    .on_click(move |_, _, cx| cx.open_url(&url))
            })
            .collect();
        let core = self.core.clone();
        let source = entry.source.clone();
        let actions = (source_label.is_some() || !links.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .children(source_label.map(|label| {
                    crate::controls::button("events-open-source")
                        .w_full()
                        .h(px(32.))
                        .primary()
                        .label(label)
                        .on_click(move |_, _, cx| open_source(&core, &source, cx))
                }))
                .children(links)
        });

        panel
            .aria_label(entry.title.clone())
            .child(head)
            .child(facts)
            .children(summary)
            .child(reminder)
            .children(actions)
            .into_any_element()
    }
}
