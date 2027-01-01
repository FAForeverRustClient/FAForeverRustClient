use gpui_kit::component::scroll::ScrollableElement;
use std::cell::OnceCell;
use std::rc::Rc;

use faf_domain::state::tourney::{
    BracketKind, BracketSide, Competition, Formation, MatchStatus, PendingItem, ProposalState,
    SeriesColour, Stream, Tourney, TourneyAdmin, TourneyCategory, TourneyLoadStatus, TourneyRead,
    TourneyState, TourneyStatus, TourneyWrite,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, IconName};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args, t_count};
use crate::theme::{tokens, Tokens};

use super::chrome::{count_chip, error_notice, failure_text, section_tab};
use super::event_list::member_mark;
use super::membership::takes_part;
use super::shared::display::TourneyDisplay;
use super::{banner, empty_state, presentation as present, shared, state_line, TournamentsView};

mod next_step;
#[path = "sections/mod.rs"]
pub(super) mod sections;
mod turn;

use next_step::{NextStep, Tone};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Overview,
    News,
    Players,
    Teams,
    Bracket,
    Matches,
    Stats,
    Vetoes,
    Maps,
    Standings,
    Chat,
    Manage,
    Log,
}

impl Section {
    const ALL: [Self; 13] = [
        Self::Overview,
        Self::News,
        Self::Players,
        Self::Teams,
        Self::Bracket,
        Self::Matches,
        Self::Stats,
        Self::Vetoes,
        Self::Maps,
        Self::Standings,
        Self::Chat,
        Self::Manage,
        Self::Log,
    ];

    fn label(self, rounds: bool) -> &'static str {
        match self {
            Self::Overview => "tournaments.section.overview",
            Self::News => "tournaments.section.news",
            Self::Players => "tournaments.section.players",
            Self::Teams => "tournaments.section.teams",
            Self::Bracket if rounds => "tournaments.section.rounds",
            Self::Bracket => "tournaments.section.bracket",
            Self::Matches => "tournaments.section.matches",
            Self::Stats => "tournaments.section.stats",
            Self::Vetoes => "tournaments.section.vetoes",
            Self::Maps => "tournaments.section.maps",
            Self::Standings => "tournaments.section.standings",
            Self::Chat => "tournaments.section.chat",
            Self::Manage => "tournaments.section.manage",
            Self::Log => "tournaments.section.log",
        }
    }

    pub(super) fn from_pending(item: &PendingItem) -> Self {
        if item.kind == "draft" {
            return Self::Teams;
        }
        match item.tab.as_str() {
            "draft" | "teams" => Self::Teams,
            "players" => Self::Players,
            "bracket" => Self::Bracket,
            "vetoes" => Self::Vetoes,
            _ => Self::Overview,
        }
    }
}

pub(super) struct EventFrame {
    selected: Option<String>,
    jump: Option<(String, Section)>,
    section: Section,
    scroll: ScrollHandle,
    share_copied: bool,
    detail_ui: OnceCell<Entity<sections::DetailUi>>,
    /// One focus per section tab, by `Section as usize`, so the arrow keys
    /// can move between the visible ones.
    section_focus: OnceCell<[FocusHandle; Section::ALL.len()]>,
}

/// The widest a section that is read, not surveyed, gets.
const PAGE_WIDTH: f32 = 1380.;

#[derive(Clone, Copy)]
pub(super) struct FrameLayout {
    pub(super) stacked_catalogue: bool,
    pub(super) catalogue_width: Pixels,
    pub(super) narrow_detail: bool,
    pub(super) narrow_rules: bool,
    pub(super) narrow_hero: bool,
}

impl EventFrame {
    pub(super) fn shows_map_details(&self) -> bool {
        matches!(self.section, Section::Maps | Section::Bracket)
    }

    pub(super) fn new() -> Self {
        Self {
            selected: None,
            jump: None,
            section: Section::Overview,
            scroll: ScrollHandle::new(),
            share_copied: false,
            detail_ui: OnceCell::new(),
            section_focus: OnceCell::new(),
        }
    }

    pub(super) fn select(&mut self, id: &str, jump: Option<Section>) {
        self.jump = jump.map(|section| (id.to_owned(), section));
        if self.selected.as_deref() == Some(id) {
            self.sync(Some(id));
        }
    }

    pub(super) fn sync(&mut self, selected: Option<&str>) {
        if self.selected.as_deref() != selected {
            self.selected = selected.map(str::to_owned);
            self.section = Section::Overview;
            self.scroll = ScrollHandle::new();
            self.share_copied = false;
            self.detail_ui.take();
        }
        if let Some((_, section)) = self.jump.take_if(|(id, _)| Some(id.as_str()) == selected) {
            self.open_section(section);
        }
    }

    fn open_section(&mut self, section: Section) {
        if self.section != section {
            self.section = section;
            self.scroll = ScrollHandle::new();
        }
    }

    pub(super) fn render(
        &self,
        detail: FrameDetail,
        base: &str,
        layout: FrameLayout,
        core: &Entity<Core>,
        display: &TourneyDisplay,
        cx: &mut Context<TournamentsView>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let back = layout.stacked_catalogue.then(|| {
            crate::controls::button("tourney-back-to-list")
                .h(px(32.))
                .icon(IconName::ChevronLeft)
                .label(t("tournaments.site.events"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.list_visible = true;
                    cx.notify();
                }))
        });
        let error = if let TourneyLoadStatus::Failed { reason, kind } = &detail.status {
            Some(
                error_notice("tourney-detail-error", failure_text(reason, *kind)).when_some(
                    self.selected.clone(),
                    |node, tournament_id| {
                        node.action(
                            crate::controls::button("retry-tourney-detail")
                                .label(t("common.retry"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.dispatch(
                                        TourneyRead::Select {
                                            tournament_id: tournament_id.clone(),
                                        },
                                        cx,
                                    )
                                })),
                        )
                    },
                ),
            )
        } else {
            None
        };

        let frame = detail.frame;
        let loading = matches!(detail.status, TourneyLoadStatus::Loading);
        let empty = (frame.is_none() && error.is_none()).then(|| {
            t(if loading {
                "tournaments.detailLoading"
            } else {
                "tournaments.select"
            })
        });
        let section = frame.as_ref().map_or(Section::Overview, |frame| {
            if frame
                .sections
                .iter()
                .any(|(section, _)| *section == self.section)
            {
                self.section
            } else {
                Section::Overview
            }
        });
        let has_frame = frame.is_some();
        let body = frame.map(|mut frame| {
            let ui = self.detail_ui.get_or_init(|| {
                let owner = cx.weak_entity();
                let id = frame.id.clone();
                let core = core.clone();
                cx.new(|cx| sections::DetailUi::new(core, owner, id, cx))
            });
            let context = sections::DetailContext {
                core,
                display,
                ui,
                narrow: layout.narrow_detail,
                narrow_rules: layout.narrow_rules,
                colors: &colors,
            };
            frame.section_focus = self
                .section_focus
                .get_or_init(|| std::array::from_fn(|_| cx.focus_handle()))
                .to_vec();
            frame.render(
                base,
                section,
                self.share_copied,
                layout.narrow_hero,
                &context,
                cx,
            )
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(colors.space(2))
            .children(back.map(|back| div().child(back)))
            .child(
                div()
                    .id("tourney-detail-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .rounded(colors.radius("md"))
                    .when(has_frame || empty.is_some(), |pane| {
                        pane.border_1()
                            .border_color(colors.border)
                            .bg(colors.surface)
                    })
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(colors.space(3))
                            .children(error)
                            .children(empty.map(|label| {
                                if loading {
                                    state_line(label, &colors)
                                } else {
                                    empty_state("trophy", label, None, &colors)
                                }
                            }))
                            .children(body),
                    ),
            )
    }
}

/// An event can be selected before its full document arrives. The Rust state
/// supplies the matching document, including when a retry leaves it cached.
pub(super) struct FrameDetail {
    pub(super) frame: Option<Frame>,
    pub(super) organiser: bool,
    status: TourneyLoadStatus,
}

impl FrameDetail {
    pub(super) fn read(state: &TourneyState, now: u32, display: &TourneyDisplay) -> Self {
        let event = state.open_event();
        Self {
            frame: event.map(|event| Frame::read(state, event, now, display)),
            organiser: event.is_some_and(|event| event.viewer.organiser),
            status: state.detail_status.clone(),
        }
    }
}

pub(super) struct Frame {
    /// The event frame's section tab focus, by `Section as usize`; set
    /// just before drawing.
    section_focus: Vec<FocusHandle>,
    id: String,
    name: String,
    banner: Option<String>,
    category: TourneyCategory,
    series_colour: SeriesColour,
    series: String,
    status: TourneyStatus,
    abandoned: bool,
    upcoming_signup: bool,
    /// When sign-ups open, for the status badge's hover while they have not.
    opens_hint: Option<String>,
    draft: bool,
    rounds: bool,
    /// Each fact's picture, the name it goes by, and what it says.
    facts: Vec<(&'static str, &'static str, String)>,
    member: bool,
    streams: Vec<Stream>,
    sections: Vec<(Section, Option<(String, bool)>)>,
    chat_ping: bool,
    entry: Vec<Entry>,
    logged_in: bool,
    busy: bool,
    publish: Option<Option<u32>>,
    proposal: Option<String>,
    next: Option<NextStep>,
}

#[derive(Clone, Copy)]
enum Entry {
    SignUp,
    Withdraw,
    CheckIn(bool),
}

impl Frame {
    fn read(state: &TourneyState, event: &Tourney, now: u32, display: &TourneyDisplay) -> Self {
        let organiser = event.viewer.organiser && !display.player_view;
        let rounds = event.competition == Competition::FreeForAll
            || (event.bracket_kind == BracketKind::Swiss
                && !event
                    .playoffs
                    .as_ref()
                    .is_some_and(|playoffs| playoffs.made || playoffs.built));
        let draft =
            event.competition != Competition::FreeForAll && event.formation == Formation::Draft;
        let days = present::event_days(&event.event_days);
        let when = if event.status == TourneyStatus::Finished {
            present::date(event.event_date, true)
        } else {
            present::moment(event.event_date, now)
        };
        let day_count = if days.len() > 1 {
            t_count("tournaments.list.dayCount", days.len() as i64)
        } else {
            String::new()
        };
        let teams = if event.competition != Competition::FreeForAll && event.team_size > 1 {
            t_count("tournaments.hero.teamCount", i64::from(event.team_count))
        } else {
            String::new()
        };
        let players = t_count("tournaments.list.entrants", i64::from(event.player_count));
        let facts = [
            (
                "calendar",
                if event.imported {
                    "tournaments.overview.played"
                } else {
                    "tournaments.overview.eventDate"
                },
                present::join_facts([when, day_count]),
            ),
            (
                "list",
                "tournaments.overview.format",
                if event.imported {
                    String::new()
                } else {
                    present::format_line(event.competition, event.team_size, event.bracket_kind)
                },
            ),
            (
                "users",
                "tournaments.section.players",
                present::join_facts([
                    players,
                    teams,
                    // How many it takes is only a question until it has begun.
                    if event.status == TourneyStatus::Signup {
                        present::field_limits(
                            event.competition == Competition::FreeForAll || event.team_size == 1,
                            event.min_teams,
                            event.max_teams,
                        )
                    } else {
                        String::new()
                    },
                ]),
            ),
            (
                "activity",
                "tournaments.overview.ratingRequirements",
                present::rating_line(&event.rating),
            ),
            (
                "trophy",
                "tournaments.overview.prize",
                event.prize.map(present::prize_text).unwrap_or_default(),
            ),
        ]
        .into_iter()
        .filter(|(_, _, value)| !value.is_empty())
        .collect();

        let entry: Vec<Entry> = [
            event.may_sign_up().then_some(Entry::SignUp),
            event.may_check_in(now).then_some(Entry::CheckIn(true)),
            event.may_undo_check_in().then_some(Entry::CheckIn(false)),
            event.may_withdraw().then_some(Entry::Withdraw),
        ]
        .into_iter()
        .flatten()
        .collect();
        let may_enter = !entry.is_empty();
        let proposal = event.proposal.as_ref();
        let proposal_holds_publish = proposal.is_some_and(|p| {
            matches!(
                p.state,
                Some(ProposalState::Draft | ProposalState::Proposed)
            )
        });
        let proposal = proposal.and_then(|proposal| {
            if !proposal.credit.is_empty() {
                return Some(proposal.credit.clone());
            }
            let key = match proposal.state? {
                ProposalState::Draft => "tournaments.proposal.chip",
                ProposalState::Proposed => "tournaments.proposal.listTitle",
                ProposalState::Taken => "tournaments.proposal.chipTaken",
            };
            Some(t_args(key, &[("name", &proposal.taken_by_name)]))
        });

        Self {
            id: event.id.clone(),
            name: if event.name.trim().is_empty() {
                t("tournaments.untitled")
            } else {
                event.name.clone()
            },
            banner: shared::hero_banner(&event.description, &state.asset_base),
            category: event.category,
            series_colour: event.series_colour,
            series: event.series_name.clone(),
            status: event.status,
            abandoned: event.abandoned,
            upcoming_signup: !event.abandoned
                && event.status == TourneyStatus::Signup
                && event.signup_opens_at.is_some_and(|opens| opens > now),
            opens_hint: event
                .signup_opens_at
                .filter(|opens| {
                    !event.abandoned && event.status == TourneyStatus::Signup && *opens > now
                })
                .map(|opens| {
                    t_args(
                        "tournaments.header.opensAt",
                        &[("when", &present::date(Some(opens), true))],
                    )
                }),
            draft,
            rounds,
            facts,
            member: takes_part(event),
            streams: event.streams.clone(),
            sections: visible_sections(state, event, organiser),
            section_focus: Vec::new(),
            chat_ping: organiser && event.chat_ping_count > 0,
            entry,
            logged_in: event.viewer.logged_in,
            busy: state.pending.is_some(),
            publish: (organiser && event.may_publish() && !proposal_holds_publish)
                .then_some(event.publish_at),
            proposal,
            // A draft has the publish notice below the tabs; its line only
            // gives the entry button a date to stand next to.
            next: if event.published {
                next_step::for_event(event, organiser, display.streamer, now)
            } else {
                may_enter.then(|| next_step::draft(event, now))
            },
        }
    }

    fn render(
        self,
        base: &str,
        section: Section,
        share_copied: bool,
        narrow_hero: bool,
        context: &sections::DetailContext<'_>,
        cx: &mut Context<TournamentsView>,
    ) -> impl IntoElement {
        let colors = context.colors;
        let hero = self.hero(narrow_hero, colors);
        let next = self.next_step(section, colors, cx);
        let navigation = self.navigation(section, colors, cx);
        let publish = self
            .publish
            .map(|scheduled| self.publish_banner(base, scheduled, share_copied, colors, cx));
        let pinned = sections::pinned(&self.id, context, cx);
        let section_context = sections::DetailContext {
            narrow: context.narrow || pinned.is_some(),
            ..*context
        };
        let body = self.section_body(section, base, &section_context, cx);
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(hero)
            .children(next)
            .child(navigation)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(4))
                    .p(colors.space(4))
                    .children(self.proposal.map(|text| banner(text, colors.muted, colors)))
                    .children(publish)
                    .children(sections::pin_notice(context, cx))
                    .child(
                        div()
                            .flex()
                            .gap(colors.space(4))
                            .when(context.narrow, |layout| layout.flex_col())
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    // Reading and looking up need a page, not
                                    // the whole of a wide screen. A bracket and
                                    // the consoles use all there is.
                                    .when(
                                        matches!(
                                            section,
                                            Section::Overview
                                                | Section::News
                                                | Section::Players
                                                | Section::Teams
                                                | Section::Maps
                                                | Section::Chat
                                        ),
                                        |page| page.max_w(px(PAGE_WIDTH)),
                                    )
                                    .child(body),
                            )
                            .children(pinned),
                    ),
            )
    }

    /// What the event is: where it stands, its name, and the facts a player
    /// decides by. What the reader does about it is the line below.
    fn hero(&self, narrow_hero: bool, colors: &Tokens) -> Div {
        let (status, tone) =
            present::status(self.status, self.abandoned, self.upcoming_signup, colors);
        let tone_for_series = self.series_tone(colors);
        let status_dot = present::status_dot(
            t(status),
            tone,
            self.status == TourneyStatus::Running && !self.abandoned,
        );
        let gutter = colors.space(2) * 3.;
        let quiet = || {
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.muted)
        };
        div()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .justify_end()
            // Room for a banner's artwork to be seen at all.
            .when(self.banner.is_some(), |hero| hero.min_h(px(168.)))
            .px(gutter)
            .pt(px(16.))
            .pb(px(14.))
            // The series colour glows from the top right corner.
            .bg(linear_gradient(
                50.,
                linear_color_stop(colors.surface, 0.4),
                linear_color_stop(colors.surface.blend(tone_for_series.opacity(0.13)), 1.),
            ))
            // Whole rather than cropped: a banner is drawn for the website, at
            // anything from 2:1 to more than 4:1, with artwork over all of it.
            // Dimmed, so the title in front reads whatever the artwork is.
            .children(
                self.banner
                    .as_ref()
                    .map(|src| crate::http::pictures::banner(src.clone(), 0.78, 0.28)),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(colors.space(3))
                    .gap_y(px(4.))
                    .min_h(px(20.))
                    .child(match self.opens_hint.clone() {
                        Some(hint) => status_dot
                            .id("tournament-status")
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(hint.clone())
                                    .build(window, cx)
                            })
                            .into_any_element(),
                        None => status_dot.into_any_element(),
                    })
                    .child(quiet().child(t(present::category_key(self.category))))
                    .when(!self.series.is_empty(), |node| {
                        let tone = match self.series_colour {
                            SeriesColour::Green => colors.color("ok-text"),
                            SeriesColour::Red => colors.color("error-text"),
                            _ => present::series_tone(self.series_colour, colors.muted, colors),
                        };
                        node.child(quiet().text_color(tone).child(self.series.clone()))
                    })
                    .when(self.member, |node| {
                        node.child(member_mark(
                            t(if self.status == TourneyStatus::Finished {
                                "tournaments.list.played"
                            } else {
                                "tournaments.next.in"
                            }),
                            colors,
                        ))
                    }),
            )
            .child(
                div()
                    .id("tournament-name")
                    .relative()
                    .role(Role::Heading)
                    .aria_level(2)
                    .aria_label(self.name.clone())
                    .mt(px(6.))
                    .text_size(if narrow_hero { px(20.) } else { px(26.) })
                    .line_height(if narrow_hero { px(26.) } else { px(32.) })
                    .font_weight(FontWeight::BOLD)
                    .child(self.name.clone()),
            )
            .child(self.facts(colors).mt(px(8.)))
            .child(self.stage(narrow_hero, colors).mt(px(12.)))
    }

    /// The reader's own line: the button that takes the next step first, where
    /// the eye starts, then whether they are in and what comes next.
    fn next_step(
        &self,
        section: Section,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> Option<Stateful<Div>> {
        if self.next.is_none() && self.entry.is_empty() {
            return None;
        }
        let tone = self.next.as_ref().map_or(Tone::Info, |next| next.tone);
        let act = tone == Tone::Act;
        let tint = match tone {
            Tone::Act => colors.color("warn-text"),
            Tone::In => colors.color("ok-text"),
            Tone::Go => colors.text,
            Tone::Info => colors.muted,
        };
        // A button to where the reader already is would do nothing; the
        // sentence stays, so the page below it does not move.
        let jump = self
            .next
            .as_ref()
            .and_then(|next| next.jump)
            .filter(|(_, target)| {
                *target != section && self.sections.iter().any(|(shown, _)| shown == target)
            })
            .map(|(label, target)| {
                crate::controls::button("tourney-turn-go")
                    .h(px(34.))
                    .px(px(14.))
                    .label(t(label))
                    .when(matches!(tone, Tone::Act | Tone::Go), |button| {
                        button.primary()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.open_section(target, cx)))
            });
        let spoken = self
            .next
            .as_ref()
            .map(|next| present::join_facts([next.title.clone(), next.detail.clone()]));
        Some(
            div()
                .id("tourney-turn")
                .role(Role::Status)
                .when_some(spoken, |line, spoken| line.aria_label(spoken))
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(colors.space(4))
                .gap_y(colors.space(2))
                .px(colors.space(2) * 3.)
                .py(px(8.))
                .border_t_1()
                .border_b_1()
                .border_color(if act {
                    colors.warn.opacity(0.35)
                } else {
                    colors.border
                })
                .bg(if act {
                    colors.surface.blend(colors.warn.opacity(0.1))
                } else {
                    colors.surface_raised
                })
                .when(
                    !self.entry.is_empty() || jump.is_some() || !self.logged_in,
                    |line| line.child(self.entry_buttons(colors, cx).children(jump)),
                )
                .children(self.next.as_ref().map(|next| {
                    div()
                        .flex_1()
                        .min_w(px(200.))
                        .flex()
                        .items_center()
                        .gap(colors.space(2))
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .child(
                            crate::theme::icon(next.icon)
                                .size(px(16.))
                                .flex_none()
                                .text_color(tint),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_wrap()
                                .gap_x(colors.space(2))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.text)
                                        .child(next.title.clone()),
                                )
                                .when(!next.detail.is_empty(), |text| {
                                    text.child(
                                        div().text_color(colors.muted).child(next.detail.clone()),
                                    )
                                }),
                        )
                })),
        )
    }

    fn series_tone(&self, colors: &Tokens) -> Hsla {
        let plain = if self.category == TourneyCategory::Official {
            colors.ok
        } else {
            colors.accent
        };
        present::series_tone(self.series_colour, plain, colors)
    }

    fn entry_buttons(&self, colors: &Tokens, cx: &mut Context<TournamentsView>) -> Div {
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(colors.space(2))
            .when(!self.logged_in, |node| {
                node.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t("tournaments.action.signInFirst")),
                )
            })
            // The way forward is the first button.
            .children(self.entry.iter().map(|&action| {
                let tournament_id = self.id.clone();
                let key = match action {
                    Entry::SignUp => "tournaments.action.enter",
                    Entry::CheckIn(true) => "tournaments.action.checkIn",
                    Entry::CheckIn(false) => "tournaments.teams.undoCheckIn",
                    Entry::Withdraw => "tournaments.action.withdraw",
                };
                let forward = match action {
                    Entry::SignUp => Some(IconName::Plus),
                    Entry::CheckIn(true) => Some(IconName::Check),
                    Entry::CheckIn(false) | Entry::Withdraw => None,
                };
                crate::controls::button(key)
                    .h(px(34.))
                    .px(px(14.))
                    .disabled(self.busy)
                    .label(t(key))
                    .map(|button| match forward {
                        Some(icon) => button
                            .primary()
                            .h(px(40.))
                            .min_w(px(180.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .icon(icon),
                        // Leaving is a real button too, in the colour of
                        // what it does.
                        None if matches!(action, Entry::Withdraw) => {
                            button.text_color(colors.color("error-text"))
                        }
                        None => button,
                    })
                    .on_click(cx.listener(move |this, _, window, cx| match action {
                        Entry::SignUp => this.launch_signup(&tournament_id, window, cx),
                        Entry::Withdraw => this.dispatch(
                            TourneyWrite::Withdraw {
                                tournament_id: tournament_id.clone(),
                            },
                            cx,
                        ),
                        Entry::CheckIn(checked_in) => this.dispatch(
                            TourneyWrite::CheckIn {
                                tournament_id: tournament_id.clone(),
                                checked_in,
                            },
                            cx,
                        ),
                    }))
            }))
    }

    /// How far the event has come. In a narrow pane only the stage it is at
    /// has room for its name; the others say theirs on hover.
    fn stage(&self, narrow: bool, colors: &Tokens) -> Stateful<Div> {
        let active = match self.status {
            TourneyStatus::Signup | TourneyStatus::Unknown => 0,
            TourneyStatus::Draft | TourneyStatus::Drafted => 1,
            TourneyStatus::Running => 2,
            TourneyStatus::Finished => 3,
        };
        let labels = [
            "tournaments.stage.signups",
            if self.draft {
                "tournaments.stage.draft"
            } else {
                "tournaments.stage.teams"
            },
            Section::Bracket.label(self.rounds),
            "tournaments.stage.results",
        ];
        div()
            .id("tourney-stage")
            .relative()
            .role(Role::List)
            .aria_label(t("tournaments.stage.label"))
            .flex()
            .items_center()
            .gap(colors.space(2))
            .children(labels.into_iter().enumerate().map(|(index, key)| {
                let foreground = if index == active {
                    colors.text
                } else if index < active {
                    colors.muted
                } else {
                    colors.subtle
                };
                let done = colors.muted.blend(self.series_tone(colors).opacity(0.6));
                let ahead = colors.text.opacity(0.28);
                let dot = match index.cmp(&active) {
                    std::cmp::Ordering::Less => done,
                    std::cmp::Ordering::Equal => colors.accent,
                    std::cmp::Ordering::Greater => ahead,
                };
                div()
                    .id(key)
                    .role(Role::ListItem)
                    .aria_label(t(key))
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(colors.space(2))
                    .when(index > 0, |step| {
                        step.child(
                            div()
                                .w(px(28.))
                                .min_w(px(8.))
                                .h(px(1.))
                                .bg(if index <= active { done } else { ahead }),
                        )
                    })
                    .child(
                        div()
                            .size(px(8.))
                            .flex_none()
                            .rounded_full()
                            .border_1()
                            .border_color(dot)
                            .when(index <= active, |marker| marker.bg(dot))
                            .when(index == active, |marker| {
                                marker.shadow(vec![BoxShadow {
                                    color: dot.opacity(0.22),
                                    offset: point(px(0.), px(0.)),
                                    blur_radius: px(0.),
                                    spread_radius: px(3.),
                                    inset: false,
                                }])
                            }),
                    )
                    .when(!narrow || index == active, |step| {
                        step.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .min_w_0()
                                .truncate()
                                .text_color(foreground)
                                .when(index == active, |label| {
                                    label.font_weight(FontWeight::SEMIBOLD)
                                })
                                .child(t(key)),
                        )
                    })
                    .when(narrow && index != active, |step| {
                        step.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(t(key)).build(window, cx)
                        })
                    })
            }))
    }

    /// The facts in one line: a picture each, and its name on hover.
    fn facts(&self, colors: &Tokens) -> Div {
        let fact = |id: &'static str, picture: &'static str| {
            let name = t(id);
            div()
                .id(id)
                .aria_label(name.clone())
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(6.))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(window, cx)
                })
                .child(
                    crate::theme::icon(picture)
                        .size(px(14.))
                        .flex_none()
                        .text_color(colors.muted),
                )
        };
        div()
            .relative()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(18.))
            .gap_y(px(4.))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(colors.text)
            .children(
                self.facts
                    .iter()
                    .map(|&(picture, name, ref value)| fact(name, picture).child(value.clone())),
            )
            .when(!self.streams.is_empty(), |facts| {
                facts.child(
                    fact("tournaments.overview.streams", "eye")
                        .flex_wrap()
                        .children(
                            self.streams
                                .iter()
                                .enumerate()
                                .filter_map(|(index, stream)| {
                                    let url = shared::https_url(&stream.url)?;
                                    let label = stream_label(&url);
                                    let title = if stream.info.is_empty() {
                                        url.clone()
                                    } else {
                                        format!("{}\n{url}", stream.info)
                                    };
                                    Some(
                                        crate::controls::button(("tourney-stream", index))
                                            .link()
                                            .h(px(20.))
                                            .px(px(0.))
                                            .label(label)
                                            .tooltip(title)
                                            .on_click(move |_, _, cx| cx.open_url(&url)),
                                    )
                                }),
                        ),
                )
            })
    }

    fn navigation(
        &self,
        active: Section,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> Stateful<Div> {
        div()
            .id("tourney-sections")
            .role(Role::TabList)
            .aria_label(t("tournaments.section.label"))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(colors.space(1))
            .px(px(11.))
            .border_b_1()
            .border_color(colors.border)
            .children(
                self.sections
                    .iter()
                    .enumerate()
                    .map(|(index, (section, badge))| {
                        let section = *section;
                        let visible: Vec<Section> = self.sections.iter().map(|(s, _)| *s).collect();
                        let handles = self.section_focus.clone();
                        let key = section.label(self.rounds);
                        let label = t(key);
                        let ping = section == Section::Chat && self.chat_ping;
                        let selected = section == active;
                        let weak = cx.weak_entity();
                        section_tab(key, selected, colors)
                            .px(px(13.))
                            .role(Role::Tab)
                            .aria_selected(selected)
                            .track_focus(
                                &self.section_focus[section as usize]
                                    .clone()
                                    .tab_stop(selected),
                            )
                            .when(ping, |tab| {
                                tab.tooltip(|window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(t(
                                        "tournaments.chat.pingsTitle",
                                    ))
                                    .build(window, cx)
                                })
                            })
                            .aria_label(badge.as_ref().map_or(label.clone(), |(count, _)| {
                                if ping {
                                    format!("{label}, {} {count}", t("tournaments.chat.pingsTitle"))
                                } else {
                                    format!("{label} {count}")
                                }
                            }))
                            .child(label)
                            .children(badge.as_ref().map(|(count, attention)| {
                                count_chip(count.clone(), *attention, colors)
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_section(section, cx);
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &KeyDownEvent, window, cx| {
                                    let Some(next) = crate::tab_keys::tab_key_target(
                                        event,
                                        index,
                                        visible.len(),
                                    ) else {
                                        return;
                                    };
                                    handles[visible[next] as usize].focus(window, cx);
                                    this.open_section(visible[next], cx);
                                    cx.stop_propagation();
                                },
                            ))
                            .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
                                let _ = weak.update(cx, |this, cx| this.open_section(section, cx));
                            })
                    }),
            )
    }

    fn publish_banner(
        &self,
        base: &str,
        scheduled: Option<u32>,
        copied: bool,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> Div {
        let publish_id = self.id.clone();
        let schedule_id = self.id.clone();
        let cancel_id = self.id.clone();
        let link = event_link(base, &self.id);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .p(colors.space(3))
            .rounded(colors.radius("md"))
            .border_1()
            .border_color(colors.warn)
            .bg(colors.surface)
            .child(
                div()
                    .text_color(colors.color("warn-text"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("tournaments.publish.notPublic")),
            )
            .child(
                div()
                    .text_color(colors.muted)
                    .child(t("tournaments.publish.hint")),
            )
            .children(scheduled.map(|timestamp| {
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .items_center()
                    .child(t_args(
                        "tournaments.publish.scheduled",
                        &[("when", &present::date(Some(timestamp), true))],
                    ))
                    .child(
                        crate::controls::button("tourney-cancel-publication")
                            .h(px(32.))
                            .label(t("tournaments.publish.cancelSchedule"))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.dispatch(
                                    TourneyWrite::Administer {
                                        tournament_id: cancel_id.clone(),
                                        change: TourneyAdmin::SchedulePublish { at: None },
                                    },
                                    cx,
                                )
                            })),
                    )
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .children(link.map(|url| {
                        crate::controls::button("tourney-copy-share")
                            .h(px(32.))
                            .label(t(if copied {
                                "tournaments.publish.copied"
                            } else {
                                "tournaments.publish.copy"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                this.frame.share_copied = true;
                                cx.notify();
                            }))
                    }))
                    .child(
                        crate::controls::button("tourney-publish")
                            .h(px(32.))
                            .primary()
                            .disabled(self.busy)
                            .label(t("tournaments.publish.now"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let core = this.core.clone();
                                let tournament_id = publish_id.clone();
                                shared::ask_confirm(
                                    t("tournaments.publish.confirm"),
                                    false,
                                    window,
                                    cx,
                                    move |_, cx| {
                                        core.read(cx).dispatch(TourneyWrite::Publish {
                                            tournament_id: tournament_id.clone(),
                                        });
                                    },
                                );
                            })),
                    )
                    .child(
                        crate::controls::button("tourney-schedule-publication")
                            .h(px(32.))
                            .disabled(self.busy)
                            .label(t("tournaments.publish.schedule"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let core = this.core.clone();
                                let tournament_id = schedule_id.clone();
                                shared::ask_text(
                                    "YYYY-MM-DD HH:MM (UTC)",
                                    "",
                                    shared::TextOptions {
                                        title: Some(t("tournaments.publish.orSchedule")),
                                        max_length: Some(16),
                                        validator: Some(Rc::new(|value| {
                                            present::parse_utc_minute(value)
                                                .is_some_and(|at| at > super::unix_now())
                                        })),
                                        ..Default::default()
                                    },
                                    window,
                                    cx,
                                    move |value, _, cx| {
                                        if let Some(at) = present::parse_utc_minute(&value)
                                            .filter(|at| *at > super::unix_now())
                                        {
                                            core.read(cx).dispatch(TourneyWrite::Administer {
                                                tournament_id: tournament_id.clone(),
                                                change: TourneyAdmin::SchedulePublish {
                                                    at: Some(at),
                                                },
                                            });
                                        }
                                    },
                                );
                            })),
                    ),
            )
    }

    /// The section slot is shared by the later detail, bracket and organiser ports.
    fn section_body(
        &self,
        section: Section,
        base: &str,
        context: &sections::DetailContext<'_>,
        cx: &mut Context<TournamentsView>,
    ) -> AnyElement {
        if let Some(body) = sections::render(section, &self.id, context, cx) {
            return body.into_any_element();
        }
        let colors = context.colors;
        let key = section.label(self.rounds);
        let title = t(key);
        let url = event_link(base, &self.id);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(colors.space(2))
            .p(colors.space(3))
            .rounded(colors.radius("md"))
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .child(
                div()
                    .id("tourney-section-body")
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(title.clone())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(url.map(|url| {
                crate::controls::button("tourney-section-website")
                    .h(px(32.))
                    .icon(IconName::ExternalLink)
                    .label(t("tournaments.viewOnline"))
                    .on_click(move |_, _, cx| cx.open_url(&url))
            }))
            .into_any_element()
    }
}

impl TournamentsView {
    pub(super) fn open_manage_group(&mut self, cx: &mut Context<Self>) {
        self.frame.scroll = ScrollHandle::new();
        self.open_section(Section::Manage, cx);
    }

    fn open_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.frame.open_section(section);
        if self.frame.shows_map_details() {
            let reads = self.core.read(cx).read(|state| {
                state.tourney.open_event().map_or_else(Vec::new, |event| {
                    sections::map_lookup(
                        event,
                        state,
                        event.viewer.organiser && !self.display.player_view,
                    )
                })
            });
            for read in reads {
                self.dispatch(read, cx);
            }
        }
        let read: Option<faf_domain::AppCommand> = self.core.read(cx).read(|state| {
            let tourney = &state.tourney;
            let event = tourney.open_event()?;
            match section {
                Section::Chat
                    if tourney.chat_rooms.is_empty()
                        && matches!(
                            tourney.chat_status,
                            TourneyLoadStatus::Idle | TourneyLoadStatus::Failed { .. }
                        ) =>
                {
                    Some(
                        TourneyRead::LoadChat {
                            tournament_id: event.id.clone(),
                        }
                        .into(),
                    )
                }
                Section::News if event.viewer.logged_in && event.unread_news() > 0 => Some(
                    TourneyRead::MarkNewsRead {
                        tournament_id: event.id.clone(),
                    }
                    .into(),
                ),
                Section::Manage
                    if tourney.series.is_empty()
                        && matches!(
                            tourney.series_status,
                            TourneyLoadStatus::Idle | TourneyLoadStatus::Failed { .. }
                        ) =>
                {
                    Some(TourneyRead::LoadSeries.into())
                }
                _ => None,
            }
        });
        if let Some(read) = read {
            self.dispatch(read, cx);
        }
        cx.notify();
    }
}

fn visible_sections(
    state: &TourneyState,
    event: &Tourney,
    organiser: bool,
) -> Vec<(Section, Option<(String, bool)>)> {
    let has_teams = event.teams_are_self_organised()
        || !event.teams.is_empty()
        || sections::shows_draft(event, organiser);
    let unread = if state.chat_rooms.is_empty() {
        event.my_unread_count
    } else {
        state.unread_total()
    };
    let mut total_vetoes = 0;
    let mut open_vetoes = 0;
    let mut owed = 0;
    for entry in &event.matches {
        let map = entry.veto.as_ref().filter(|_| event.veto.enabled);
        let faction = entry
            .faction_veto
            .as_ref()
            .filter(|_| event.faction_veto_on());
        if map.is_none() && faction.is_none() {
            continue;
        }
        total_vetoes += 1;
        if entry.status != MatchStatus::Done {
            if map.is_some_and(|map| !map.done)
                || faction.is_some_and(|faction| !faction.is_settled())
            {
                open_vetoes += 1;
            }
            owed += faction.map_or(0, |faction| faction.games_owed());
            owed += i32::from(turn::map_turn(event, entry).is_some());
        }
    }

    Section::ALL
        .into_iter()
        .filter_map(|section| {
            let badge = match section {
                Section::Players => Some((event.player_count.to_string(), false)),
                Section::News if event.news.is_empty() && !organiser => return None,
                Section::News if !event.news.is_empty() => {
                    Some((event.news.len().to_string(), event.unread_news() > 0))
                }
                Section::Chat if organiser && event.chat_ping_count > 0 => {
                    Some((event.chat_ping_count.to_string(), true))
                }
                Section::Chat if event.my_mention_count > 0 => {
                    Some((event.my_mention_count.to_string(), true))
                }
                Section::Chat if unread > 0 => Some((
                    if unread > 9 {
                        "9+".into()
                    } else {
                        unread.to_string()
                    },
                    false,
                )),
                Section::Vetoes if !event.status.has_bracket() || total_vetoes == 0 => return None,
                Section::Vetoes if owed > 0 => Some((format!("{open_vetoes} · {owed}"), true)),
                Section::Vetoes if open_vetoes > 0 => Some((open_vetoes.to_string(), false)),
                Section::Teams if !has_teams => return None,
                Section::Stats if event.status != TourneyStatus::Finished => return None,
                Section::Matches
                    if !event.matches.iter().any(|entry| {
                        entry.bracket != BracketSide::FreeForAll && entry.status != MatchStatus::Bye
                    }) =>
                {
                    return None
                }
                Section::Manage if !organiser => return None,
                Section::Log if !organiser || event.audit_log.is_empty() => return None,
                _ => None,
            };
            Some((section, badge))
        })
        .collect()
}

pub(super) fn event_link(base: &str, id: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(&shared::https_url(base)?).ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(["t", id]);
    Some(url.to_string())
}

fn stream_label(url: &str) -> String {
    let bare = url
        .trim_start_matches("https://")
        .trim_start_matches("www.")
        .trim_start_matches("m.")
        .trim_end_matches('/');
    for host in ["twitch.tv/", "youtube.com/@"] {
        if let Some(user) = bare
            .strip_prefix(host)
            .and_then(|rest| rest.split(['/', '?', '#']).next())
        {
            if !user.is_empty() {
                return if host.ends_with('@') {
                    format!("@{user}")
                } else {
                    user.into()
                };
            }
        }
    }
    bare.to_owned()
}

#[cfg(test)]
mod tests {
    use faf_domain::state::tourney::{Tourney, TourneyLoadStatus, TourneyState};

    use super::{EventFrame, FrameDetail, Section, TourneyDisplay};

    #[test]
    fn tournament_frame_waits_for_the_selected_event_and_keeps_its_section_jump() {
        let mut frame = EventFrame::new();
        frame.sync(Some("old"));
        frame.select("new", Some(Section::Teams));
        frame.sync(Some("old"));
        assert_eq!(frame.section, Section::Overview);
        frame.sync(Some("new"));
        assert_eq!(frame.section, Section::Teams);

        let mut state = TourneyState {
            selected_id: Some("new".into()),
            detail: Some(Tourney {
                id: "old".into(),
                ..Default::default()
            }),
            detail_status: TourneyLoadStatus::Loading,
            ..Default::default()
        };
        let display = TourneyDisplay::default();
        assert!(FrameDetail::read(&state, 0, &display).frame.is_none());

        state.detail = Some(Tourney {
            id: "new".into(),
            ..Default::default()
        });
        let detail = FrameDetail::read(&state, 0, &display);
        assert_eq!(detail.frame.unwrap().id, "new");
        assert_eq!(frame.section, Section::Teams);

        frame.open_section(Section::Overview);
        frame.select("new", Some(Section::Teams));
        assert_eq!(frame.section, Section::Teams);
    }
}
