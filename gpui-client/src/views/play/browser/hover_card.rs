//! The one hover card the custom games show at a time: a game's lineup, or
//! the friends or foes in it.
//!
//! GPUI's own `hoverable_tooltip` always waits half a second before it closes,
//! so these cards keep their own timing, from the hover settings under
//! Appearance.

use std::time::Instant;

use gpui_kit::component::WindowExt;

use super::*;

/// How long after a card closed the next one still opens at once, so moving
/// along the list does not wait at every game (`WARM_WINDOW_MS`).
const WARM_WINDOW: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq)]
pub(super) struct SocialTarget {
    pub(super) game_id: i32,
    pub(super) foes: bool,
    /// The players and the team each is in, in the tag's order.
    pub(super) people: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Lineup(i32),
    Social(SocialTarget),
}

impl Target {
    fn game_id(&self) -> i32 {
        match self {
            Self::Lineup(id) => *id,
            Self::Social(social) => social.game_id,
        }
    }
}

struct OpenCard {
    target: Target,
    view: AnyView,
    at: Point<Pixels>,
}

#[derive(Default)]
pub(in crate::views::play) struct HoverCards {
    /// What the pointer is on. A tag lies on its row, so both can be set.
    row: Option<i32>,
    tag: Option<SocialTarget>,
    over_card: bool,
    open: Option<OpenCard>,
    /// Counts the cards opened, so each has a hover state of its own.
    opened: usize,
    last_closed: Option<Instant>,
    /// The card about to open, or the open one about to close.
    pending: Option<Task<()>>,
}

/// What the pointer's position asks for.
#[derive(Debug, PartialEq)]
enum Step {
    /// Leave things as they are, and call off whatever was pending.
    Keep,
    Open(Target),
    Close,
}

impl HoverCards {
    /// Decided from everything the pointer is on rather than from the last
    /// event, because leaving a row and reaching its card arrive in either
    /// order.
    fn step(&self) -> Step {
        if self.over_card {
            return Step::Keep;
        }
        let wanted = self
            .tag
            .clone()
            .map(Target::Social)
            .or(self.row.map(Target::Lineup));
        let open = self.open.as_ref().map(|card| &card.target);
        match wanted {
            Some(target) if open == Some(&target) => Step::Keep,
            Some(target) => Step::Open(target),
            None if open.is_some() => Step::Close,
            None => Step::Keep,
        }
    }

    /// Whether a card was closed.
    fn close(&mut self) -> bool {
        self.pending = None;
        self.over_card = false;
        let closed = self.open.take().is_some();
        if closed {
            self.last_closed = Some(Instant::now());
        }
        closed
    }

    fn warm(&self) -> bool {
        self.open.is_some()
            || self
                .last_closed
                .is_some_and(|at| at.elapsed() < WARM_WINDOW)
    }
}

impl PlayView {
    pub(super) fn hover_game(
        &mut self,
        id: i32,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if hovered {
            self.hover_cards.row = Some(id);
        } else if self.hover_cards.row == Some(id) {
            self.hover_cards.row = None;
        }
        self.follow_pointer(window, cx);
    }

    /// The pointer left the list: covers a row that went away under it, which
    /// never reports that it was left.
    pub(super) fn leave_games(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hover_cards.row = None;
        self.follow_pointer(window, cx);
    }

    pub(super) fn hover_social_tag(
        &mut self,
        target: SocialTarget,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if hovered {
            self.hover_cards.tag = Some(target);
        } else if self.hover_cards.tag.as_ref() == Some(&target) {
            self.hover_cards.tag = None;
        }
        self.follow_pointer(window, cx);
    }

    /// Close the card now and forget what the pointer was on.
    pub(in crate::views::play) fn dismiss_hover_card(&mut self, cx: &mut Context<Self>) {
        self.hover_cards.row = None;
        self.hover_cards.tag = None;
        if self.hover_cards.close() {
            cx.notify();
        }
    }

    fn follow_pointer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (enabled, open_ms, close_ms) = self.core.read(cx).read(|state| {
            let prefs = &state.settings.appearance;
            (
                prefs.hover_panels,
                prefs.hover_open_delay_ms,
                prefs.hover_close_delay_ms,
            )
        });
        self.hover_cards.pending = None;
        match self.hover_cards.step() {
            Step::Keep => {}
            Step::Open(_) if !enabled => {
                if self.hover_cards.close() {
                    cx.notify();
                }
            }
            Step::Open(target) => {
                if open_ms == 0 || self.hover_cards.warm() {
                    self.open_hover_card(target, window, cx);
                    return;
                }
                let timer = cx
                    .background_executor()
                    .timer(Duration::from_millis(open_ms.into()));
                self.hover_cards.pending = Some(cx.spawn_in(window, async move |view, cx| {
                    timer.await;
                    let _ = view.update_in(cx, |this, window, cx| {
                        this.open_hover_card(target, window, cx);
                    });
                }));
            }
            Step::Close => {
                // Without a delay this still runs just after the current
                // event, so reaching the card in the same move keeps it.
                let timer = (close_ms > 0).then(|| {
                    cx.background_executor()
                        .timer(Duration::from_millis(close_ms.into()))
                });
                self.hover_cards.pending = Some(cx.spawn(async move |view, cx| {
                    if let Some(timer) = timer {
                        timer.await;
                    }
                    let _ = view.update(cx, |this, cx| {
                        if this.hover_cards.close() {
                            cx.notify();
                        }
                    });
                }));
            }
        }
    }

    fn open_hover_card(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if self.game_menu.is_some()
            || window.has_active_dialog(cx)
            || self.game(target.game_id()).is_none()
        {
            return;
        }
        let play = cx.weak_entity();
        let view = match target.clone() {
            Target::Lineup(id) => cx.new(|_| lineup::Lineup::new(play, id)).into(),
            Target::Social(social) => cx
                .new(|_| social::SocialCard::new(play, social.game_id, social.foes, social.people))
                .into(),
        };
        self.hover_cards.pending = None;
        self.hover_cards.opened += 1;
        self.hover_cards.open = Some(OpenCard {
            target,
            view,
            at: window.mouse_position(),
        });
        cx.notify();
    }

    pub(super) fn hover_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let game_id = self.hover_cards.open.as_ref()?.target.game_id();
        if window.has_active_dialog(cx) || self.game(game_id).is_none() {
            self.hover_cards.close();
            return None;
        }
        let card = self.hover_cards.open.as_ref()?;
        // Beside the pointer, not under it, on whichever side has room.
        let pointer = Bounds::new(card.at - point(px(1.), px(1.)), size(px(2.), px(2.)));
        Some(
            deferred(
                anchored().attach(pointer, Anchor::BottomRight).child(
                    div()
                        .id(("game-hover-card", self.hover_cards.opened))
                        .occlude()
                        .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                            this.hover_cards.over_card = *hovered;
                            this.follow_pointer(window, cx);
                        }))
                        .child(card.view.clone()),
                ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{HoverCards, Instant, SocialTarget, Step, Target};

    #[test]
    fn a_tag_wins_over_the_row_it_lies_on() {
        let social = SocialTarget {
            game_id: 1,
            foes: false,
            people: Vec::new(),
        };
        let mut cards = HoverCards::default();
        assert_eq!(cards.step(), Step::Keep);
        cards.row = Some(1);
        assert_eq!(cards.step(), Step::Open(Target::Lineup(1)));
        cards.tag = Some(social.clone());
        assert_eq!(cards.step(), Step::Open(Target::Social(social)));
    }

    #[test]
    fn the_card_itself_keeps_it_open() {
        let cards = HoverCards {
            row: Some(2),
            over_card: true,
            ..Default::default()
        };
        assert_eq!(cards.step(), Step::Keep);
    }

    #[test]
    fn the_next_card_opens_at_once_only_shortly_after_the_last() {
        let mut cards = HoverCards::default();
        assert!(!cards.warm());
        cards.last_closed = Some(Instant::now());
        assert!(cards.warm());
    }
}
