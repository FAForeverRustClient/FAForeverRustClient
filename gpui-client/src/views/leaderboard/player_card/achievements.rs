//! The player card's Achievements tab, a port of
//! `ui/src/features/player-card/PlayerAchievements.tsx`: the summary strip,
//! a filter by name, and the unlocked and locked achievements as cards.

use faf_domain::state::{PlayerAchievement, PlayerAchievementState, PlayerCardProfile};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::Sizable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::{parts, PlayerCard};
use crate::i18n::{t, t_args};
use crate::theme::tokens;
use crate::views::leaderboard::format;

/// The narrowest a card may be before the grid drops a column
/// (`minmax(300px, 1fr)`).
const CARD_MIN_WIDTH: f32 = 300.;

#[derive(Default)]
pub(super) struct State {
    filter: Option<Entity<InputState>>,
    _subscriptions: Vec<Subscription>,
}

pub(super) fn render(
    card: &mut PlayerCard,
    profile: &PlayerCardProfile,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let filter = filter_input(card, window, cx);
    let needle = filter.read(cx).value().to_lowercase();
    let matching = |state: PlayerAchievementState| -> Vec<&PlayerAchievement> {
        profile
            .achievements
            .iter()
            .filter(|achievement| achievement.state == state)
            .filter(|achievement| achievement.name.to_lowercase().contains(&needle))
            .collect()
    };
    let unlocked = matching(PlayerAchievementState::Unlocked);
    let locked = matching(PlayerAchievementState::Locked);
    let most_recent = unlocked
        .iter()
        .filter(|achievement| !achievement.updated_at.is_empty())
        .max_by(|left, right| left.updated_at.cmp(&right.updated_at));
    let earned_xp: i64 = unlocked
        .iter()
        .map(|achievement| i64::from(achievement.experience_points))
        .sum();
    let total_xp: i64 = profile
        .achievements
        .iter()
        .map(|achievement| i64::from(achievement.experience_points))
        .sum();

    let figure = |value: String, label: String| {
        div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(colors.space(1))
            .flex_1()
            .min_w_0()
            .min_h(px(70.))
            .p(colors.space(3))
            .bg(colors.surface)
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(value),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .child(label),
            )
    };
    let summary = div()
        .flex()
        .gap(px(1.))
        .overflow_hidden()
        .rounded(colors.radius("lg"))
        .border_1()
        .border_color(colors.border)
        .bg(colors.border)
        .child(figure(
            unlocked.len().to_string(),
            t("playerCard.achievements.unlocked"),
        ))
        .child(figure(
            locked.len().to_string(),
            t("playerCard.achievements.locked"),
        ))
        .child(figure(
            progress_text(earned_xp, total_xp),
            t("playerCard.achievements.experience"),
        ))
        .when_some(most_recent, |this, recent| {
            this.child(
                div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(colors.space(1))
                    .flex_1()
                    .min_w_0()
                    .min_h(px(70.))
                    .p(colors.space(3))
                    .bg(colors.surface)
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(t("playerCard.achievements.mostRecent")),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(recent.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(format::date(&recent.updated_at)),
                    ),
            )
        });

    let search = div()
        .flex()
        .flex_col()
        .gap(colors.space(1))
        .w(px(360.))
        .max_w_full()
        .text_size(px(11.))
        .text_color(colors.muted)
        .child(t("playerCard.achievements.filter"))
        .child(
            Input::new(&filter)
                .small()
                .min_h(px(34.))
                .px(colors.space(3))
                .bg(colors.bg)
                .border_color(colors.border_strong)
                .rounded(colors.radius("md"))
                .text_size(px(13.))
                .cleanable(true)
                .aria_label(t("playerCard.achievements.filter")),
        );

    let columns = grid_columns(window);
    div()
        .flex()
        .flex_col()
        .gap(colors.space(4))
        .child(summary)
        .child(search)
        .child(heading(
            t_args(
                "playerCard.achievements.unlockedHeading",
                &[("count", &unlocked.len().to_string())],
            ),
            cx,
        ))
        .child(grid("unlocked", &unlocked, columns, cx))
        .child(heading(
            t_args(
                "playerCard.achievements.lockedHeading",
                &[("count", &locked.len().to_string())],
            ),
            cx,
        ))
        .child(grid("locked", &locked, columns, cx))
        .into_any_element()
}

fn filter_input(
    card: &mut PlayerCard,
    window: &mut Window,
    cx: &mut Context<PlayerCard>,
) -> Entity<InputState> {
    if let Some(filter) = &card.achievements.filter {
        return filter.clone();
    }
    let filter = cx.new(|cx| {
        InputState::new(window, cx).placeholder(t("playerCard.achievements.filterPlaceholder"))
    });
    card.achievements
        ._subscriptions
        .push(cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        }));
    card.achievements.filter = Some(filter.clone());
    filter
}

/// "1,200 / 4,000".
fn progress_text(current: i64, total: i64) -> String {
    t_args(
        "playerCard.achievements.progress",
        &[
            ("current", &format::number(current)),
            ("total", &format::number(total)),
        ],
    )
}

/// How many cards fit across the card's content, which is the dialog's width
/// less its padding.
fn grid_columns(window: &Window) -> usize {
    super::fill_columns(window, CARD_MIN_WIDTH, 12.)
}

fn heading(text: String, cx: &App) -> Div {
    let colors = tokens(cx);
    div()
        .pb(colors.space(2))
        .border_b_1()
        .border_color(colors.border)
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn grid(id: &str, achievements: &[&PlayerAchievement], columns: usize, cx: &App) -> Div {
    let colors = tokens(cx).clone();
    let mut rows = div().flex().flex_col().gap(colors.space(3));
    for (row_index, row) in achievements.chunks(columns).enumerate() {
        let mut line = div().flex().gap(colors.space(3));
        for achievement in row {
            line = line.child(achievement_card(achievement, cx).flex_1().min_w_0());
        }
        for gap in row.len()..columns {
            line = line.child(
                div()
                    .id(SharedString::from(format!(
                        "achievement-gap-{id}-{row_index}-{gap}"
                    )))
                    .flex_1()
                    .min_w_0(),
            );
        }
        rows = rows.child(line);
    }
    rows
}

fn achievement_card(achievement: &PlayerAchievement, cx: &App) -> Div {
    let colors = tokens(cx).clone();
    let unlocked = achievement.state == PlayerAchievementState::Unlocked;
    let icon = if unlocked {
        &achievement.unlocked_icon_url
    } else {
        &achievement.revealed_icon_url
    };
    let progress = match achievement.total_steps {
        Some(total) if total > 0 => {
            (f64::from(achievement.current_steps) / f64::from(total)).min(1.0)
        }
        _ if unlocked => 1.0,
        _ => 0.0,
    };
    let star = {
        let color = colors.muted;
        move || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(color)
                .child("\u{2605}")
                .into_any_element()
        }
    };
    let picture = div()
        .size(px(58.))
        .flex_none()
        .overflow_hidden()
        .rounded(colors.radius("md"))
        .bg(colors.bg)
        .child(if icon.is_empty() {
            star()
        } else {
            crate::http::pictures::img(icon.clone())
                .size_full()
                .object_fit(ObjectFit::Contain)
                .with_fallback(star)
                .into_any_element()
        });
    let unlockers = (achievement.unlockers_count.is_some()
        || achievement.unlockers_percent.is_some())
    .then(|| {
        let count = achievement
            .unlockers_count
            .map(|count| format::number(count.into()))
            .unwrap_or_else(|| t("common.notAvailable"));
        let share = achievement
            .unlockers_percent
            .map(|percent| format!(" ({percent:.1}%)"))
            .unwrap_or_default();
        format!(
            "{}{share}",
            t_args("playerCard.achievements.unlockers", &[("count", &count)])
        )
    });
    let steps = achievement
        .total_steps
        .filter(|_| achievement.incremental)
        .map(|total| {
            div()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .mt(colors.space(2))
                .child(
                    div()
                        .flex_1()
                        .h(px(5.))
                        .overflow_hidden()
                        .rounded(colors.radius("sm"))
                        .bg(colors.bg)
                        .child(div().h_full().w(relative(progress as f32)).bg(colors.ok)),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(colors.muted)
                        .child(progress_text(
                            achievement.current_steps.into(),
                            total.into(),
                        )),
                )
        });
    parts::panel(cx)
        .flex()
        .gap(colors.space(3))
        .p(colors.space(3))
        .when(unlocked, |this| this.border_color(colors.border_strong))
        .when(!unlocked, |this| this.opacity(0.68))
        .child(picture)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(colors.space(2))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(achievement.name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .child(format!("{} XP", achievement.experience_points)),
                        ),
                )
                .child(
                    div()
                        .mt(colors.space(1))
                        .text_size(px(11.))
                        .line_height(relative(1.4))
                        .text_color(colors.muted)
                        .child(achievement.description.clone()),
                )
                .children(steps)
                .when_some(unlockers, |this, text| {
                    this.child(
                        div()
                            .text_size(px(11.))
                            .text_color(colors.muted)
                            .child(text),
                    )
                }),
        )
}
