use std::cmp::Reverse;
use std::collections::BTreeMap;

use faf_domain::state::tourney::{
    BracketKind, Competition, Prize, ProposalState, RatingGate, SeriesColour, Tourney,
    TourneyStatus,
};
use faf_domain::state::SettingsCommand;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::Core;
use crate::i18n::{t, t_args, t_count};
use crate::theme::{icon, tokens, Tokens};

use super::chrome::pending_text;
use super::event_frame::Section;
use super::membership::Membership;
use super::{presentation as present, TournamentsView};

const ARCHIVE_PAGE: usize = 50;
const FOLDED_KEY: &str = "tournaments.foldedGroups";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Proposals,
    /// What this account plays in, or has something to do in.
    Mine,
    Ongoing,
    Upcoming,
    MyDrafts,
    Drafts,
    Past,
}

impl Group {
    const ALL: [Self; 7] = [
        Self::Proposals,
        Self::Mine,
        Self::Ongoing,
        Self::Upcoming,
        Self::MyDrafts,
        Self::Drafts,
        Self::Past,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Proposals => "tournaments.proposal.listTitle",
            Self::Mine => "tournaments.list.mine",
            Self::MyDrafts => "tournaments.list.drafts",
            Self::Drafts => "tournaments.list.otherDrafts",
            Self::Ongoing => "tournaments.list.ongoing",
            Self::Upcoming => "tournaments.list.upcoming",
            Self::Past => "tournaments.list.past",
        }
    }

    fn of(event: &Tourney, mine: bool) -> Self {
        if !event.published {
            let proposal = event.proposal.as_ref();
            if proposal.is_some_and(|p| p.state == Some(ProposalState::Proposed) && p.can_decide) {
                Self::Proposals
            } else if event.can_manage || proposal.is_some_and(|p| p.mine) {
                Self::MyDrafts
            } else {
                Self::Drafts
            }
        } else if event.abandoned || event.status == TourneyStatus::Finished {
            Self::Past
        } else if mine {
            Self::Mine
        } else if event.status == TourneyStatus::Signup {
            Self::Upcoming
        } else {
            Self::Ongoing
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ProposalChip {
    key: &'static str,
    deadline: Option<u32>,
    director: String,
}

impl ProposalChip {
    fn of(event: &Tourney) -> Option<Self> {
        let proposal = event.proposal.as_ref().filter(|_| !event.published)?;
        let key = match proposal.state? {
            ProposalState::Proposed => "tournaments.proposal.chipProposed",
            ProposalState::Taken => "tournaments.proposal.chipTaken",
            ProposalState::Draft => match proposal.last.as_ref().map(|step| step.act.as_str()) {
                Some("declined") => "tournaments.proposal.chipDeclined",
                Some("timeout") => "tournaments.proposal.chipCameBack",
                Some("released") => "tournaments.proposal.chipGivenBack",
                _ => "tournaments.proposal.chip",
            },
        };
        Some(Self {
            key,
            deadline: proposal.until,
            director: proposal.taken_by_name.clone(),
        })
    }

    fn text(&self, now: u32) -> String {
        let left = self.deadline.map_or_else(String::new, |deadline| {
            let days = deadline.saturating_sub(now).div_ceil(86_400);
            if days == 0 {
                t("tournaments.proposal.lessThanADay")
            } else {
                t_count("tournaments.proposal.daysLeft", i64::from(days))
            }
        });
        t_args(self.key, &[("left", &left), ("name", &self.director)])
    }
}

/// Something in an event that waits on this account.
#[derive(Clone, PartialEq, Eq)]
struct Todo {
    text: String,
    section: Section,
}

/// The list service supplies counts and summary metadata. Keep only the card's facts.
#[derive(Clone, PartialEq, Eq)]
struct EventRow {
    id: String,
    name: String,
    group: Group,
    /// Whether this account is known to play in it.
    member: bool,
    todo: Option<Todo>,
    series: SeriesColour,
    competition: Competition,
    bracket: BracketKind,
    team_size: i32,
    draft: Option<&'static str>,
    proposal: Option<ProposalChip>,
    event_date: Option<u32>,
    days: Vec<String>,
    imported: bool,
    player_count: i32,
    rating: RatingGate,
    prize: Option<Prize>,
    abandoned: bool,
    status: TourneyStatus,
    signup_opens: Option<u32>,
    signup_closes: Option<u32>,
}

impl EventRow {
    fn new(event: &Tourney, member: bool, todo: Option<Todo>) -> Self {
        Self {
            id: event.id.clone(),
            name: event.name.clone(),
            group: Group::of(event, member || todo.is_some()),
            member,
            todo,
            series: event.series_colour,
            competition: event.competition,
            bracket: event.bracket_kind,
            team_size: event.team_size,
            draft: (!event.published).then_some(if event.can_manage {
                "tournaments.list.draftBadge"
            } else {
                "tournaments.list.viewOnly"
            }),
            proposal: ProposalChip::of(event),
            event_date: event.event_date,
            days: present::event_days(&event.event_days)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            imported: event.imported,
            player_count: event.player_count,
            rating: event.rating.clone(),
            prize: event.prize,
            abandoned: event.abandoned,
            status: event.status,
            signup_opens: event.signup_opens_at,
            signup_closes: event.signup_closes_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Group(Group, usize),
    Note(Group, &'static str),
    Year(Option<u32>, usize),
    Event(usize),
    More(Option<u32>, usize, usize),
}

pub(super) struct EventList {
    state: ListState,
    members: Membership,
    events: Vec<EventRow>,
    rows: Vec<Row>,
    show_past: bool,
    hide_my_drafts: bool,
    hide_drafts: bool,
    selected_was_past: bool,
    shown: BTreeMap<Option<u32>, usize>,
}

impl EventList {
    pub(super) fn new(core: &Core) -> Self {
        let [hide_my_drafts, hide_drafts] = core.read(|state| {
            state
                .settings
                .browsing
                .remembered_filters
                .get(FOLDED_KEY)
                .and_then(|value| serde_json::from_str(value).ok())
                .unwrap_or_default()
        });
        Self {
            state: ListState::new(0, ListAlignment::Top, px(192.)),
            members: Membership::load(),
            events: Vec::new(),
            rows: Vec::new(),
            show_past: false,
            hide_my_drafts,
            hide_drafts,
            selected_was_past: false,
            shown: BTreeMap::new(),
        }
    }

    pub(super) fn has_events(&self) -> bool {
        !self.events.is_empty()
    }

    /// Whether the catalogue has a card for this event, and so shows what waits
    /// in it without help.
    pub(super) fn shows(&self, id: &str) -> bool {
        self.events.iter().any(|event| event.id == id)
    }

    /// The event worth opening when none has been chosen yet: one that waits on
    /// this account, one it plays in, one being played, then the signup that
    /// closes first. Drafts and the archive are never opened unasked.
    pub(super) fn suggestion(&self, now: u32) -> Option<String> {
        self.events
            .iter()
            .filter_map(|event| Some((event.urgency(now)?, event)))
            .min_by_key(|(order, _)| *order)
            .map(|(_, event)| event.id.clone())
    }

    pub(super) fn refresh(&mut self, core: &Core, cx: &App) -> Option<String> {
        self.members.sync(core, cx);
        let members = &self.members;
        let (next, selection) = core.read(|state| {
            let waiting = &state.tourney.site.pending.items;
            let events = state
                .tourney
                .events
                .iter()
                .map(|event| {
                    let todo = waiting
                        .iter()
                        .find(|item| item.tournament_id == event.id)
                        .map(|item| Todo {
                            text: pending_text(item),
                            section: Section::from_pending(item),
                        });
                    EventRow::new(event, members.contains(&event.id), todo)
                })
                .collect::<Vec<_>>();
            (events, state.tourney.selected_id.clone())
        });
        let selected_is_past = selection.as_ref().is_some_and(|id| {
            next.iter()
                .any(|event| &event.id == id && event.group == Group::Past)
        });
        let reveal_past = selected_is_past && !self.selected_was_past && !self.show_past;
        self.selected_was_past = selected_is_past;
        if reveal_past {
            self.show_past = true;
        }
        if self.events != next {
            let previous = std::mem::replace(&mut self.events, next);
            self.rebuild(Some(&previous));
        } else if reveal_past {
            self.rebuild(None);
        }
        selection
    }

    fn expanded(&self, group: Group) -> Option<bool> {
        match group {
            Group::MyDrafts => Some(!self.hide_my_drafts),
            Group::Drafts => Some(!self.hide_drafts),
            Group::Past => Some(self.show_past),
            _ => None,
        }
    }

    fn toggle(&mut self, group: Group, core: &Core) {
        match group {
            Group::MyDrafts => self.hide_my_drafts = !self.hide_my_drafts,
            Group::Drafts => self.hide_drafts = !self.hide_drafts,
            Group::Past => self.show_past = !self.show_past,
            _ => return,
        }
        if group != Group::Past {
            core.dispatch(SettingsCommand::remember_filter(
                FOLDED_KEY,
                serde_json::json!([self.hide_my_drafts, self.hide_drafts]).to_string(),
            ));
        }
        self.rebuild(None);
    }

    fn rebuild(&mut self, old_events: Option<&[EventRow]>) {
        let mut next = Vec::new();
        for group in Group::ALL {
            let mut indices: Vec<_> = self
                .events
                .iter()
                .enumerate()
                .filter_map(|(i, event)| (event.group == group).then_some(i))
                .collect();
            if indices.is_empty() {
                continue;
            }
            next.push(Row::Group(group, indices.len()));
            if !self.expanded(group).unwrap_or(true) {
                continue;
            }
            if group == Group::Past {
                let mut years = BTreeMap::<_, Vec<_>>::new();
                indices.sort_by_key(|&i| Reverse(self.events[i].event_date));
                for i in indices {
                    let year = self.events[i]
                        .event_date
                        .map(|date| present::calendar_day(date).0);
                    years.entry(year).or_default().push(i);
                }
                for (year, events) in years.into_iter().rev() {
                    let total = events.len();
                    let shown = self.shown.get(&year).copied().unwrap_or(ARCHIVE_PAGE);
                    next.push(Row::Year(year, total));
                    next.extend(events.into_iter().take(shown).map(Row::Event));
                    if total > shown {
                        next.push(Row::More(year, (total - shown).min(ARCHIVE_PAGE), total));
                    }
                }
            } else {
                if group == Group::Proposals {
                    indices.sort_by_key(|&i| {
                        self.events[i].proposal.as_ref().and_then(|p| p.deadline)
                    });
                    next.push(Row::Note(group, "tournaments.proposal.listNote"));
                } else if group == Group::Drafts {
                    next.push(Row::Note(group, "tournaments.list.otherDraftsNote"));
                } else if group == Group::Mine {
                    let now = super::unix_now();
                    indices.sort_by_key(|&i| self.events[i].urgency(now));
                }
                next.extend(indices.into_iter().map(Row::Event));
            }
        }

        let old_events = old_events.unwrap_or(&self.events);
        let same = |(old, new): (&Row, &Row)| match (old, new) {
            (Row::Event(old), Row::Event(new)) => old_events[*old] == self.events[*new],
            _ => old == new,
        };
        let prefix = self
            .rows
            .iter()
            .zip(&next)
            .take_while(|(old, new)| same((old, new)))
            .count();
        let suffix = self.rows[prefix..]
            .iter()
            .rev()
            .zip(next[prefix..].iter().rev())
            .take_while(|(old, new)| same((old, new)))
            .count();
        if prefix != self.rows.len() || prefix != next.len() {
            self.state.splice(
                prefix..self.rows.len() - suffix,
                next.len() - prefix - suffix,
            );
        }
        self.rows = next;
    }

    pub(super) fn remeasure(&self) {
        self.state.remeasure();
    }

    pub(super) fn render(
        &self,
        cx: &mut Context<TournamentsView>,
    ) -> crate::scrollbars::Framed<List, crate::scrollbars::ListScrollbar> {
        crate::scrollbars::variable(
            self.state.clone(),
            list(
                self.state.clone(),
                cx.processor(TournamentsView::event_list_row),
            )
            .flex_1()
            .w_full()
            .min_h_0(),
        )
        .with_gutter()
    }

    pub(super) fn row(
        &self,
        index: usize,
        selected: Option<&str>,
        now: u32,
        cx: &mut Context<TournamentsView>,
    ) -> AnyElement {
        let colors = tokens(cx).clone();
        let Some(row) = self.rows.get(index) else {
            return div().into_any_element();
        };
        let element = match *row {
            Row::Group(group, count) => {
                let caption = heading(t(group.title()), count, &colors).when(
                    !matches!(group, Group::MyDrafts | Group::Drafts | Group::Past),
                    |caption| caption.text_color(colors.text),
                );
                match self.expanded(group) {
                    Some(expanded) => {
                        self.group_disclosure(group, expanded, index, caption, &colors, cx)
                    }
                    None => caption.into_any_element(),
                }
            }
            Row::Note(_, key) => div()
                .px(colors.space(2))
                .py(colors.space(1))
                .text_size(px(12.))
                .text_color(colors.muted)
                .child(t(key))
                .into_any_element(),
            Row::Year(year, count) => heading(
                year.map_or_else(|| t("tournaments.list.noYear"), |year| year.to_string()),
                count,
                &colors,
            )
            .text_size(px(12.))
            .text_color(colors.muted)
            .into_any_element(),
            Row::Event(event) => {
                let event = &self.events[event];
                if event.compact() {
                    event.archive_row(selected, &colors, cx)
                } else {
                    event.card(selected, now, &colors, cx)
                }
                .into_any_element()
            }
            Row::More(year, count, total) => {
                crate::controls::button(("tourney-archive-more", index))
                    .h(px(32.))
                    .label(t_args(
                        "tournaments.list.showMore",
                        &[("count", &count.to_string()), ("total", &total.to_string())],
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        *this.events.shown.entry(year).or_insert(ARCHIVE_PAGE) += ARCHIVE_PAGE;
                        this.events.rebuild(None);
                        cx.notify();
                    }))
                    .into_any_element()
            }
        };
        div()
            .w_full()
            .pt(match row {
                Row::Group(..) if index > 0 => px(26.),
                Row::Year(..) if index > 0 && !matches!(self.rows[index - 1], Row::Group(..)) => {
                    px(10.)
                }
                _ => px(0.),
            })
            .pb(match row {
                Row::Event(event) if self.events[*event].compact() => px(2.),
                Row::Event(_) => px(8.),
                _ => px(10.),
            })
            .pr(px(10.))
            .child(element)
            .into_any_element()
    }

    fn group_disclosure(
        &self,
        group: Group,
        expanded: bool,
        index: usize,
        caption: Div,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> AnyElement {
        let weak = cx.weak_entity();
        let action = if expanded {
            AccessibleAction::Collapse
        } else {
            AccessibleAction::Expand
        };
        let foreground = colors.text;
        div()
            .id(("tourney-group", index))
            .role(Role::Button)
            .aria_label(t(group.title()))
            .aria_expanded(expanded)
            .focusable()
            .tab_stop(true)
            .flex()
            .items_center()
            .w_full()
            .gap(colors.space(2))
            .text_color(colors.muted)
            .hover(move |style| style.text_color(foreground))
            .focus_visible(move |style| style.text_color(foreground).underline())
            .cursor_pointer()
            .child(
                icon(if expanded {
                    "chevronDown"
                } else {
                    "chevronRight"
                })
                .size(px(14.)),
            )
            .child(caption)
            .on_click(cx.listener(move |this, _, _, cx| toggle_group(this, group, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if !event.is_held
                    && !event.keystroke.modifiers.modified()
                    && matches!(event.keystroke.key.as_str(), "enter" | "space")
                {
                    toggle_group(this, group, cx);
                    cx.stop_propagation();
                }
            }))
            .on_a11y_action(action, move |_, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.events.expanded(group) == Some(expanded) {
                        toggle_group(this, group, cx);
                    }
                });
            })
            .into_any_element()
    }
}

fn toggle_group(view: &mut TournamentsView, group: Group, cx: &mut Context<TournamentsView>) {
    view.events.toggle(group, view.core.read(cx));
    cx.notify();
}

fn heading(label: String, count: usize, colors: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.subtle)
                .child(count.to_string()),
        )
}

/// A plain marker beside a row's status: a draft, somebody else's draft.
fn row_tag(label: String, colors: &Tokens) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .rounded(colors.radius("sm"))
        .border_1()
        .border_color(colors.border_strong)
        .text_color(colors.muted)
        .text_size(px(11.))
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

/// The day of an event as a calendar leaf: what a list of events is scanned
/// by, in the same place on every card.
fn date_leaf(at: Option<u32>, colors: &Tokens) -> Div {
    let leaf = div()
        .flex_none()
        .w(px(52.))
        .py(px(6.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .rounded(colors.radius("md"))
        .bg(colors.text.opacity(0.05));
    let Some(seconds) = at.map(i64::from) else {
        return leaf
            .min_h(px(60.))
            .child(icon("calendar").size(px(18.)).text_color(colors.subtle));
    };
    let day = crate::datetime::local(seconds);
    let small = || {
        div()
            .text_size(px(11.))
            .line_height(px(14.))
            .text_color(colors.muted)
    };
    leaf.child(
        small()
            .font_weight(FontWeight::SEMIBOLD)
            .child(crate::datetime::month_short(day.month)),
    )
    .child(
        div()
            .text_size(px(20.))
            .line_height(px(24.))
            .font_weight(FontWeight::BOLD)
            .text_color(colors.text)
            .child(day.day.to_string()),
    )
    .child(small().child(crate::datetime::time(seconds)))
}

/// "You're in", the same mark wherever an event is listed or opened.
pub(super) fn member_mark(label: String, colors: &Tokens) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors.color("ok-text"))
        .child(
            icon("check")
                .size(px(13.))
                .text_color(colors.color("ok-text")),
        )
        .child(label)
}

impl EventRow {
    /// Drafts and the archive are lists to look something up in, so they take
    /// one quiet row each. The cards are for what is on or coming.
    fn compact(&self) -> bool {
        matches!(self.group, Group::MyDrafts | Group::Drafts | Group::Past) && self.todo.is_none()
    }

    /// How soon an event matters to this account, soonest first: what waits on
    /// it, what it plays in, what is being played, then open signups. `None`
    /// for drafts and the archive.
    fn urgency(&self, now: u32) -> Option<(u8, u32)> {
        let running = self.status != TourneyStatus::Signup;
        let rank = match self.group {
            Group::Mine if self.todo.is_some() => 0,
            Group::Mine if running => 1,
            Group::Mine => 2,
            Group::Ongoing => 3,
            Group::Upcoming => 4,
            _ => return None,
        };
        let next = self
            .signup_closes
            .filter(|closes| !running && *closes > now)
            .or(self.event_date)
            .unwrap_or(u32::MAX);
        Some((rank, next))
    }

    fn title(&self) -> String {
        if self.name.is_empty() {
            t("tournaments.untitled")
        } else {
            self.name.clone()
        }
    }

    /// The part every row shares: the whole of it opens the event.
    fn frame(
        &self,
        selected: Option<&str>,
        described: String,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> Stateful<Div> {
        let selection = selected == Some(self.id.as_str());
        let accent = colors.accent;
        let id = self.id.clone();
        let key_id = id.clone();
        let accessible_id = id.clone();
        let weak = cx.weak_entity();
        div()
            .id(SharedString::from(format!("tourney-event-{}", self.id)))
            .role(Role::Button)
            .aria_label(format!("{}, {described}", self.title()))
            .aria_selected(selection)
            .focusable()
            .tab_stop(true)
            .w_full()
            .relative()
            .overflow_hidden()
            .border_1()
            .focus_visible(move |style| style.border_color(accent))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_event(id.clone(), None, window, cx)
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if !event.is_held
                    && !event.keystroke.modifiers.modified()
                    && matches!(event.keystroke.key.as_str(), "enter" | "space")
                {
                    this.select_event(key_id.clone(), None, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.select_event(accessible_id.clone(), None, window, cx)
                });
            })
    }

    /// An event of the archive: its name and one line, no card. Hundreds of
    /// them are there to be scanned.
    fn archive_row(
        &self,
        selected: Option<&str>,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> Stateful<Div> {
        let selection = selected == Some(self.id.as_str());
        let hover = colors.surface_hover;
        let outcome = if self.abandoned {
            t("tournaments.list.abandoned")
        } else if self.imported || (self.draft.is_some() && self.player_count == 0) {
            String::new()
        } else {
            t_count("tournaments.list.entrants", i64::from(self.player_count))
        };
        let line = present::join_facts([
            present::date(self.event_date, false),
            present::format_line(self.competition, self.team_size, self.bracket),
            outcome,
            self.proposal
                .as_ref()
                .map(|chip| chip.text(super::unix_now()))
                .unwrap_or_default(),
        ]);
        self.frame(selected, line.clone(), colors, cx)
            .rounded(colors.radius("md"))
            .border_color(if selection {
                colors.border_strong
            } else {
                colors.border.opacity(0.)
            })
            .when(selection, |row| row.bg(colors.surface_raised))
            .hover(move |style| style.bg(hover))
            .px(colors.space(3))
            .py(px(7.))
            .flex()
            .items_center()
            .gap(colors.space(3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if self.abandoned {
                                colors.muted
                            } else {
                                colors.text
                            })
                            .child(self.title()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(17.))
                            .text_color(colors.muted)
                            .child(line),
                    ),
            )
            .when(self.member, |row| {
                row.child(member_mark(t("tournaments.list.played"), colors))
            })
    }

    /// An event that is on or coming: its day and its name lead, the prize
    /// stands out, where it stands comes under the name, and one quiet line
    /// says how it is played. Everything else is on the event's own page.
    fn card(
        &self,
        selected: Option<&str>,
        now: u32,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> Stateful<Div> {
        let selection = selected == Some(self.id.as_str());
        let upcoming_signup = self.status == TourneyStatus::Signup
            && !self.abandoned
            && self.signup_opens.is_some_and(|moment| moment > now);
        let closes = (self.status == TourneyStatus::Signup && !self.abandoned && !upcoming_signup)
            .then(|| present::countdown_short(self.signup_closes, now))
            .flatten();
        let starts = (!self.abandoned
            && matches!(
                self.status,
                TourneyStatus::Signup | TourneyStatus::Draft | TourneyStatus::Drafted
            ))
        .then(|| present::countdown_short(self.event_date, now))
        .flatten();
        let (status_key, tone) =
            present::status(self.status, self.abandoned, upcoming_signup, colors);
        let opens = self
            .signup_opens
            .filter(|_| upcoming_signup)
            .and_then(|opens| present::countdown_short(Some(opens), now));
        let status = match &opens {
            Some(time) => t_args("tournaments.list.signupsIn", &[("time", time)]),
            None => t(status_key),
        };
        // The one clock that matters next: until signups close while they are
        // open, otherwise until the event starts.
        let clock = match (&closes, &starts) {
            (Some(time), _) => Some(t_args("tournaments.list.closesShort", &[("time", time)])),
            (None, Some(time)) if opens.is_none() => {
                Some(t_args("tournaments.list.startsIn", &[("time", time)]))
            }
            _ => None,
        };
        let field = if self.imported {
            String::new()
        } else {
            t_count("tournaments.list.signedUp", i64::from(self.player_count))
        };
        let meta = present::join_facts([
            present::format_line(self.competition, self.team_size, self.bracket),
            field,
            present::rating_line(&self.rating),
        ]);
        let described = present::join_facts([
            status.clone(),
            present::moment(self.event_date, now),
            if self.days.len() > 1 {
                t_count("tournaments.list.dayCount", self.days.len() as i64)
            } else {
                String::new()
            },
        ]);
        let (hover, border) = (colors.surface_hover, colors.border_strong);
        let edge = present::series_tone(self.series, colors.accent, colors);
        self.frame(selected, described, colors, cx)
            .rounded(colors.radius("lg"))
            .border_color(if selection { border } else { colors.border })
            .bg(if selection {
                colors.surface_raised
            } else {
                colors.surface
            })
            .hover(move |style| style.bg(hover).border_color(border))
            .when(selection, |card| {
                // The series colour on the left edge (`.tournament-row::before`).
                // The browser clips that 3 px bar to the card's rounded
                // corners; GPUI clips to the rectangle only, and a strip ran
                // straight past them. A left border on a layer with the
                // card's inner radius bends and tapers into the corners the
                // same way.
                card.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .rounded(colors.radius("lg") - px(1.))
                        .border_l(px(3.))
                        .border_color(edge),
                )
            })
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .p(px(14.))
                    .child(date_leaf(self.event_date, colors))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(colors.space(3))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .line_clamp(2)
                                            .text_color(colors.text)
                                            .text_size(px(16.))
                                            .line_height(px(21.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(self.title()),
                                    )
                                    .children(self.prize.map(|prize| {
                                        div()
                                            .flex_none()
                                            .text_size(px(16.))
                                            .line_height(px(21.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(colors.color("league-gold"))
                                            .child(present::prize_text(prize))
                                    })),
                            )
                            .child(
                                div()
                                    .mt(px(6.))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_x(colors.space(2))
                                    .gap_y(px(2.))
                                    .min_h(px(18.))
                                    .child(present::status_dot(
                                        status,
                                        tone,
                                        self.status == TourneyStatus::Running && !self.abandoned,
                                    ))
                                    .child(div().flex_1())
                                    .children(self.draft.map(|key| {
                                        let hint = t(if key == "tournaments.list.draftBadge" {
                                            "tournaments.list.draftTitle"
                                        } else {
                                            "tournaments.list.viewOnlyTitle"
                                        });
                                        row_tag(t(key), colors)
                                            .id(SharedString::from(format!(
                                                "tourney-row-draft-{}",
                                                self.id
                                            )))
                                            .tooltip(move |window, cx| {
                                                gpui_kit::component::tooltip::Tooltip::new(
                                                    hint.clone(),
                                                )
                                                .build(window, cx)
                                            })
                                    }))
                                    // Under "My tournaments" the heading
                                    // has said it for every row.
                                    .when(self.member && self.group != Group::Mine, |row| {
                                        row.child(member_mark(t("tournaments.next.in"), colors))
                                    }),
                            )
                            .child(
                                div()
                                    .mt(px(3.))
                                    .truncate()
                                    .text_size(px(12.))
                                    .line_height(px(17.))
                                    .text_color(colors.muted)
                                    .child(meta),
                            )
                            .children(self.proposal.as_ref().map(|chip| {
                                div()
                                    .mt(px(6.))
                                    .text_size(px(12.))
                                    .line_height(px(17.))
                                    .text_color(colors.color("warn-text"))
                                    .child(chip.text(now))
                            })),
                    ),
            )
            // The clock has the foot of the card to itself: it is what a list
            // of coming events is scanned for.
            .children(clock.map(|clock| {
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(colors.space(2))
                    .min_h(px(38.))
                    .px(px(14.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(colors.border_strong)
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(
                        icon("clock")
                            .size(px(15.))
                            .flex_none()
                            .text_color(colors.accent),
                    )
                    .child(clock)
            }))
            .children(
                self.todo
                    .as_ref()
                    .map(|todo| self.todo_row(todo, colors, cx)),
            )
    }

    /// What the event waits on this account for. It opens the event where that
    /// is done; the rest of the card opens its overview.
    fn todo_row(
        &self,
        todo: &Todo,
        colors: &Tokens,
        cx: &mut Context<TournamentsView>,
    ) -> Stateful<Div> {
        let warn = colors.color("warn-text");
        let hover = colors.warn.opacity(0.16);
        let (id, section) = (self.id.clone(), todo.section);
        let key_id = id.clone();
        let accessible_id = id.clone();
        let weak = cx.weak_entity();
        div()
            .id(SharedString::from(format!("tourney-todo-{}", self.id)))
            .role(Role::Button)
            .aria_label(todo.text.clone())
            .focusable()
            .tab_stop(true)
            .relative()
            .flex()
            .items_center()
            .gap(colors.space(2))
            .min_h(px(36.))
            .px(colors.space(4))
            .py(px(6.))
            .border_t_1()
            .border_color(colors.warn.opacity(0.3))
            // GPUI clips to the card's rectangle, not to its corners.
            .rounded_b(colors.radius("lg") - px(1.))
            .bg(colors.warn.opacity(0.09))
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.bg(hover))
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.text)
            .child(icon("alert").size(px(15.)).flex_none().text_color(warn))
            .child(div().flex_1().min_w_0().child(todo.text.clone()))
            .child(
                icon("chevronRight")
                    .size(px(14.))
                    .flex_none()
                    .text_color(colors.muted),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_event(id.clone(), Some(section), window, cx);
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if !event.is_held
                    && !event.keystroke.modifiers.modified()
                    && matches!(event.keystroke.key.as_str(), "enter" | "space")
                {
                    this.select_event(key_id.clone(), Some(section), window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.select_event(accessible_id.clone(), Some(section), window, cx)
                });
            })
    }
}
