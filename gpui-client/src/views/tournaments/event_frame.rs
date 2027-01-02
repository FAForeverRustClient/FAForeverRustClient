use gpui_kit::component::scroll::ScrollableElement;
use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use faf_domain::state::tourney::{
    BracketKind, BracketSide, Competition, MatchStatus, PendingItem, ProposalState, SeriesColour,
    Stream, Tourney, TourneyAdmin, TourneyCategory, TourneyLoadStatus, TourneyRead, TourneyState,
    TourneyStatus, TourneyWrite,
};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, IconName};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args, t_count};
use crate::theme::{tokens, Tokens};

use super::chrome::{count_chip, error_notice, failure_text, section_tab};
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
    /// How far the page scrolls before a section reaches the top of the pane.
    head: Rc<Cell<Pixels>>,
    share_copied: bool,
    detail_ui: OnceCell<Entity<sections::DetailUi>>,
    /// One focus per section tab, by `Section as usize`, so the arrow keys
    /// can move between the visible ones.
    section_focus: OnceCell<[FocusHandle; Section::ALL.len()]>,
}

/// The widest a section that is read, not surveyed, gets.
const PAGE_WIDTH: f32 = 1380.;

/// The head of an event with a picture of its own.
const HERO_HEIGHT: f32 = 120.;

#[derive(Clone, Copy)]
pub(super) struct FrameLayout {
    pub(super) stacked_catalogue: bool,
    pub(super) catalogue_width: Pixels,
    /// The room a section has from edge to edge.
    pub(super) width: Pixels,
    pub(super) narrow_detail: bool,
    pub(super) narrow_rules: bool,
    pub(super) narrow_hero: bool,
}

impl EventFrame {
    pub(super) fn shows_map_details(&self) -> bool {
        matches!(
            self.section,
            Section::Maps | Section::Bracket | Section::Matches | Section::Vetoes | Section::Stats
        )
    }

    pub(super) fn new() -> Self {
        Self {
            selected: None,
            jump: None,
            section: Section::Overview,
            scroll: ScrollHandle::new(),
            head: Rc::default(),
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
                width: layout.width,
                narrow: layout.narrow_detail,
                narrow_rules: layout.narrow_rules,
                colors: &colors,
            };
            frame.head = self.head.clone();
            frame.scroll = self.scroll.clone();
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
                // The handle has to be the scrolling element's own: the chats
                // measure by it how much of the window is left for them.
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .rounded(colors.radius("md"))
                    .when(has_frame || empty.is_some(), |pane| {
                        pane.border_1()
                            .border_color(colors.border)
                            .bg(colors.surface)
                    })
                    .child(
                        div()
                            .id("tourney-detail-scroll")
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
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
                    .vertical_scrollbar(&self.scroll),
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
    status: TourneyStatus,
    rounds: bool,
    /// Each fact's picture, the name it goes by, and what it says.
    facts: Vec<(&'static str, &'static str, String)>,
    streams: Vec<Stream>,
    sections: Vec<(Section, Option<(String, bool)>)>,
    chat_ping: bool,
    entry: Vec<Entry>,
    logged_in: bool,
    busy: bool,
    publish: Option<Option<u32>>,
    proposal: Option<String>,
    head: Rc<Cell<Pixels>>,
    scroll: ScrollHandle,
    next: Option<NextStep>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
            ("users", "tournaments.section.players", players),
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
            status: event.status,
            rounds,
            facts,
            streams: event.streams.clone(),
            sections: visible_sections(event, organiser),
            section_focus: Vec::new(),
            head: Rc::default(),
            scroll: ScrollHandle::new(),
            chat_ping: organiser && event.chat_ping_count > 0,
            entry,
            logged_in: event.viewer.logged_in,
            busy: state.pending.is_some(),
            publish: (organiser && event.may_publish() && !proposal_holds_publish)
                .then_some(event.publish_at),
            proposal,
            // A draft has the publish notice below the tabs; its line only
            // gives the entry button a date to stand next to.
            // The date stands beside it and the list counts down to it.
            next: if event.published {
                next_step::for_event(event, organiser, display.streamer, now)
                    .map(|next| next.without_start(event, now))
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
        let hero = self
            .hero(narrow_hero, context.width, colors, cx)
            .into_any_element();
        let navigation = self.navigation(section, colors, cx);
        let publish = self
            .publish
            .map(|scheduled| self.publish_banner(base, scheduled, share_copied, colors, cx));
        // Reading and looking up need a page, not the whole of a wide screen.
        // A bracket and the consoles use all there is.
        let widest = matches!(
            section,
            Section::Overview
                | Section::News
                | Section::Players
                | Section::Teams
                | Section::Maps
                | Section::Chat
        )
        .then_some(PAGE_WIDTH);
        let pinned_width = sections::pinned_width(context.width - colors.space(4) * 2., widest);
        let pinned = sections::pinned(&self.id, context, pinned_width, cx);
        // It stays in view while the page beside it is scrolled.
        let scrolled = -self.scroll.offset().y;
        let follow = (scrolled - self.head.get()).max(px(0.));
        let pinned = pinned
            .map(|pinned| pinned.when(!context.narrow, |pinned| pinned.relative().top(follow)));
        let ruler = {
            let (scroll, head, ui) = (self.scroll.clone(), self.head.clone(), context.ui.clone());
            let gap = colors.space(4);
            canvas(
                move |bounds, window, cx| {
                    let pane = scroll.bounds();
                    let top = bounds.top() - scroll.offset().y - pane.top();
                    if pane.size.height <= px(0.) {
                        return;
                    }
                    let foot = pane.size.height - gap - px(2.);
                    head.set((top - gap).max(px(0.)));
                    let full = (foot - top).max(px(260.));
                    let shown = (foot - (top + scroll.offset().y).max(gap)).max(px(260.));
                    sections::measure(&ui, full, shown, window, cx);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(0.))
        };
        let section_context = sections::DetailContext {
            narrow: context.narrow || pinned.is_some(),
            width: if pinned.is_some() && !context.narrow {
                context.width - pinned_width - colors.space(4)
            } else {
                context.width
            },
            ..*context
        };
        let body = self.section_body(section, base, &section_context, cx);
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(hero)
            .child(navigation)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(4))
                    .p(colors.space(4))
                    // The cards end before the page's scrollbar.
                    .pr(crate::scrollbars::GUTTER + colors.space(2))
                    .children(self.proposal.map(|text| banner(text, colors.muted, colors)))
                    .children(publish)
                    .children(sections::pin_notice(context, cx))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .gap(colors.space(4))
                            .child(ruler)
                            // Each as tall as it is: a pinned chat ends under
                            // its composer, not at the foot of the page.
                            .when(context.narrow, |layout| layout.flex_col())
                            .when(!context.narrow, |layout| layout.items_start())
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .when_some(widest, |page, widest| page.max_w(px(widest)))
                                    .child(body),
                            )
                            .children(pinned),
                    ),
            )
    }

    /// The head of the page: the event's picture, its name, and one line with
    /// where it stands and what a player decides by. The rest has its own place
    /// on the overview. What the reader can do about it stands at the right.
    fn hero(
        &self,
        narrow: bool,
        width: Pixels,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> impl IntoElement {
        let glow = self.series_tone(colors);
        // The whole picture, uncut, leads the head like the cover of the event,
        // and the name stands beside it: organisers draw banners with lettering
        // of their own, which no text can share the place with. Behind it all
        // lies a blur of the same picture, so the head takes on its colours.
        let pictured = self.banner.is_some() && !narrow;
        let cover = self.banner.as_ref().filter(|_| !narrow).map(|src| {
            // A wide banner gets smaller before the name runs out of room.
            crate::http::pictures::poster(src.clone(), px(HERO_HEIGHT), px(520.).min(width * 0.4))
                .flex_none()
                .rounded(colors.radius("md"))
                .object_fit(ObjectFit::Contain)
        });
        let glow_of_cover = self.banner.as_ref().filter(|_| !narrow).map(|src| {
            let corner = colors.radius("md");
            div()
                .absolute()
                .inset_0()
                .child(crate::http::pictures::backdrop(src.clone()).rounded_t(corner))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_t(corner)
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(colors.surface.opacity(0.72), 0.),
                            linear_color_stop(colors.surface.opacity(0.94), 1.),
                        )),
                )
        });
        let has_actions = !self.entry.is_empty() || !self.logged_in;
        div()
            .relative()
            .flex()
            .items_center()
            .px(colors.space(3) * 2.)
            .py(px(18.))
            .map(|head| {
                if pictured {
                    return head.overflow_hidden();
                }
                // The series colour glows from the top right corner.
                head.bg(linear_gradient(
                    50.,
                    linear_color_stop(colors.surface, 0.4),
                    linear_color_stop(colors.surface.blend(glow.opacity(0.1)), 1.),
                ))
            })
            .children(glow_of_cover)
            .children(cover.map(|cover| div().relative().flex_none().mr(px(24.)).child(cover)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(colors.space(3) * 2.)
                    .gap_y(colors.space(3))
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(260.))
                            .child(
                                div()
                                    .id("tournament-name")
                                    .role(Role::Heading)
                                    .aria_level(2)
                                    .aria_label(self.name.clone())
                                    .text_size(if narrow { px(22.) } else { px(28.) })
                                    .line_height(if narrow { px(28.) } else { px(34.) })
                                    .when(pictured, |title| title.line_clamp(2))
                                    .font_weight(FontWeight::BOLD)
                                    .child(self.name.clone()),
                            )
                            .child(self.facts(colors, cx).mt(px(8.))),
                    )
                    .when(has_actions, |row| row.child(self.entry_buttons(colors, cx))),
            )
    }

    /// Where the event and the reader stand, in a few words.
    fn standing(
        &self,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> Option<Stateful<Div>> {
        // Being in it is what the button to leave says already.
        let entered = t("tournaments.next.in");
        let Some(next) = self
            .next
            .as_ref()
            .filter(|next| next.title != entered || !next.detail.is_empty())
        else {
            // Nothing to add, and still the reader should see how far it is.
            let (status, tone) = present::status(self.status, false, false, colors);
            return Some(
                present::status_dot(t(status), tone, self.status == TourneyStatus::Running)
                    .id("tournament-status"),
            );
        };
        let titled = next.title != entered;
        let tint = match next.tone {
            _ if !titled => colors.muted,
            Tone::Act => colors.color("warn-text"),
            Tone::In | Tone::Go => colors.color("ok-text"),
            Tone::Info => colors.text,
        };
        // Only what waits on the reader leads to where it is done: where to
        // look is what the tabs are for.
        let jump = Some(next)
            .filter(|next| next.tone == Tone::Act)
            .and_then(|next| next.jump)
            .filter(|(_, target)| self.sections.iter().any(|(shown, _)| shown == target));
        Some(
            div()
                .id("tourney-turn")
                .role(Role::Status)
                .aria_label(present::join_facts([
                    next.title.clone(),
                    next.detail.clone(),
                ]))
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(7.))
                .child(
                    crate::theme::icon(if titled { next.icon } else { "clock" })
                        .size(px(14.))
                        .flex_none()
                        .text_color(tint),
                )
                .when(titled, |line| {
                    line.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tint)
                            .child(next.title.clone()),
                    )
                })
                .when(!next.detail.is_empty(), |line| {
                    line.child(div().text_color(colors.text).child(next.detail.clone()))
                })
                .children(jump.map(|(label, target)| {
                    crate::controls::button("tourney-turn-go")
                        .link()
                        .h(px(20.))
                        .px(px(2.))
                        .label(t(label))
                        .on_click(cx.listener(move |this, _, _, cx| this.open_section(target, cx)))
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

    /// What the reader can do with the event now.
    fn entry_buttons(&self, colors: &Tokens, cx: &mut Context<TournamentsView>) -> Div {
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .justify_end()
            .gap(colors.space(2))
            .children(self.entry.iter().map(|&action| {
                let tournament_id = self.id.clone();
                let key = match action {
                    Entry::SignUp => "tournaments.action.enter",
                    Entry::CheckIn(true) => "tournaments.action.checkIn",
                    Entry::CheckIn(false) => "tournaments.teams.undoCheckIn",
                    Entry::Withdraw => "tournaments.action.withdraw",
                };
                // Leaving is as much of a button as entering, only quieter. It
                // may stand on the picture, which must not show through.
                let button = crate::controls::button(key)
                    .min_w(px(200.))
                    .h(px(48.))
                    .text_size(px(15.))
                    .disabled(self.busy)
                    .label(t(key))
                    .when(matches!(action, Entry::SignUp), |button| {
                        button.primary().icon(IconName::Plus)
                    })
                    .when(matches!(action, Entry::CheckIn(true)), |button| {
                        button.primary().icon(IconName::Check)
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
                    }));
                div()
                    .rounded(colors.radius("md"))
                    .bg(colors.surface_raised)
                    .child(button)
            }))
            .when(!self.logged_in, |node| {
                node.child(
                    div()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(colors.radius("md"))
                        .bg(colors.surface)
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(t("tournaments.action.signInFirst")),
                )
            })
    }

    /// The facts in one line: a picture each, and its name on hover.
    fn facts(&self, colors: &Tokens, cx: &mut Context<TournamentsView>) -> Div {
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
            .text_color(colors.muted)
            .children(self.standing(colors, cx))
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
        // A band of its own: the way around the event is what a reader comes
        // back to, so it weighs more than the facts above it.
        div()
            .id("tourney-sections")
            .bg(colors.surface_raised)
            .border_t_1()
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
                            .h(px(46.))
                            .px(px(14.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(selected, |tab| tab.border_color(colors.accent))
                            .when(!selected, |tab| {
                                tab.text_color(colors.muted.blend(colors.text.opacity(0.45)))
                            })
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

fn visible_sections(event: &Tourney, organiser: bool) -> Vec<(Section, Option<(String, bool)>)> {
    let has_teams = event.teams_are_self_organised()
        || !event.teams.is_empty()
        || sections::shows_draft(event, organiser);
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
                // Never how many: only that somebody in there asks for the reader.
                Section::Chat if organiser && event.chat_ping_count > 0 => {
                    Some(("!".to_owned(), true))
                }
                Section::Chat if event.my_mention_count > 0 => Some(("@".to_owned(), true)),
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
