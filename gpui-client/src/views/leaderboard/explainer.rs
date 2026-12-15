//! "How your rating is calculated", a port of `RatingExplainer.tsx`: the FAF
//! wiki's rating page in the client's voice, with its figures drawn from the
//! page's own numbers, and a contents column beside the text. It opens as a
//! dialog over the boards, so whoever asks how the numbers work comes back to
//! the row they were looking at.

use super::figures::{bell_curves, skill_chain, trajectory_chart, Curve, Marker, Span};
use super::*;

/// The wiki's own page, where this text comes from and stays current.
const RATING_SYSTEM_WIKI: &str = "https://wiki.faforever.com/en/Infrastructure/Rating-System";

/// The page's sections in order: each one's title key.
const SECTIONS: [&str; 7] = [
    "leaderboard.rating.whyTrueskillTitle",
    "leaderboard.rating.twoNumbersTitle",
    "leaderboard.rating.leaderboardNumberTitle",
    "leaderboard.rating.nothingForAWinTitle",
    "leaderboard.rating.teamsTitle",
    "leaderboard.rating.balanceTitle",
    "leaderboard.rating.whichGamesTitle",
];

/// The longest line of text, the reading measure of the training guides.
const MEASURE: f32 = 680.;

/// Open the page over the window.
pub fn open(window: &mut Window, cx: &mut App) {
    let page = cx.new(|cx| Explainer {
        scroll: ScrollHandle::new(),
        focus: cx.focus_handle(),
    });
    window.open_dialog(cx, move |dialog, window, _| {
        let width = f32::from(window.viewport_size().width);
        dialog
            .width(px((width * 0.94).min(1040.)))
            .margin_top(px(32.))
            .child(page.clone())
    });
}

struct Explainer {
    scroll: ScrollHandle,
    focus: FocusHandle,
}

impl Explainer {
    fn paragraph(text: String, cx: &App) -> AnyElement {
        div()
            .max_w(px(MEASURE))
            .text_size(px(14.))
            .line_height(relative(1.6))
            .text_color(tokens(cx).text)
            .child(text)
            .into_any_element()
    }

    fn heading(index: usize, cx: &App) -> AnyElement {
        div()
            .id(("rating-section", index))
            .role(Role::Heading)
            .aria_level(3)
            .pt(tokens(cx).space(4))
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(t(SECTIONS[index]))
            .into_any_element()
    }

    fn figure(drawing: impl IntoElement, caption: AnyElement, cx: &App) -> AnyElement {
        let colors = tokens(cx);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .max_w(px(MEASURE))
            .child(
                panel(cx)
                    .p(colors.space(3))
                    .overflow_hidden()
                    .child(drawing),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(relative(1.5))
                    .text_color(colors.muted)
                    .child(caption),
            )
            .into_any_element()
    }

    fn caption(key: &str) -> AnyElement {
        div().child(t(key)).into_any_element()
    }

    /// The section being read: the last whose heading has reached the top
    /// of the text (within 72 px, as the patch notes), or the last section
    /// once the text is scrolled to its end.
    fn active_section(&self, anchors: &[usize; 7]) -> usize {
        let offset = -self.scroll.offset().y;
        let end = self.scroll.max_offset().y;
        if offset > px(0.) && end > px(0.) && offset >= end - px(1.) {
            return SECTIONS.len() - 1;
        }
        // The handle keeps each child's bounds as laid out, before the
        // scroll moves it: the scrolled distance comes off them here.
        let top = self.scroll.bounds().top() + offset;
        anchors
            .iter()
            .rposition(|&anchor| {
                self.scroll
                    .bounds_for_item(anchor)
                    .is_some_and(|bounds| bounds.top() - top <= px(72.))
            })
            .unwrap_or(0)
    }

    /// The page's blocks in order, and the index of each section's heading
    /// among them, for the contents column.
    fn blocks(&self, cx: &App) -> (Vec<AnyElement>, [usize; 7]) {
        let colors = tokens(cx).clone();
        let mut blocks: Vec<AnyElement> = Vec::new();
        let mut anchors = [0; 7];
        let games = |count: i64| {
            let formatted = format::number(count);
            t_plural(
                "leaderboard.rating.figure.games",
                count,
                &[("formatted", &formatted)],
            )
        };
        let mut section = |index: usize, blocks: &mut Vec<AnyElement>| {
            anchors[index] = blocks.len();
            blocks.push(Self::heading(index, cx));
        };
        let p = |key: &str| Self::paragraph(t(key), cx);

        section(0, &mut blocks);
        blocks.push(p("leaderboard.rating.whyTrueskillBody"));
        blocks.push(p("leaderboard.rating.inflation"));
        blocks.push(Self::figure(
            trajectory_chart(t("leaderboard.rating.trajectoriesAlt"), cx),
            Self::caption("leaderboard.rating.trajectoriesCaption"),
            cx,
        ));

        section(1, &mut blocks);
        blocks.push(p("leaderboard.rating.twoNumbersBody"));
        blocks.push(p("leaderboard.rating.meanAndDeviation"));
        blocks.push(p("leaderboard.rating.newAccountBody"));
        blocks.push(Self::figure(
            bell_curves(
                "new-player",
                vec![Curve::new(1500., 500.)
                    .label(crate::i18n::label("leaderboard.rating.figure.newAccount"))],
                (0., 3000.),
                500.,
                Vec::new(),
                None,
                t("leaderboard.rating.newPlayerAlt"),
                cx,
            ),
            Self::caption("leaderboard.rating.newPlayerCaption"),
            cx,
        ));
        blocks.push(p("leaderboard.rating.settledLead"));
        blocks.push(Self::figure(
            bell_curves(
                "settled",
                vec![
                    Curve::new(1500., 500.)
                        .label(crate::i18n::label("leaderboard.rating.figure.newAccount"))
                        .label_at(2700.)
                        .context(),
                    Curve::new(1188., 91.).label(games(30)),
                    Curve::new(2189., 57.).label(games(500)),
                ],
                (0., 3000.),
                500.,
                Vec::new(),
                None,
                format!(
                    "{}. {}.",
                    t("leaderboard.rating.settledAlt"),
                    t("leaderboard.rating.afterThirtyAlt")
                ),
                cx,
            ),
            div()
                .child(format!(
                    "{} {}",
                    t("leaderboard.rating.settledCaption"),
                    t("leaderboard.rating.afterThirtyCaption")
                ))
                .into_any_element(),
            cx,
        ));

        section(2, &mut blocks);
        blocks.push(
            div()
                .max_w(px(MEASURE))
                .px(colors.space(3))
                .py(colors.space(2))
                .rounded(colors.radius("md"))
                .bg(colors.surface_raised)
                .font_family(colors.mono_font_family.clone())
                .text_size(px(14.))
                .child(crate::i18n::label("leaderboard.rating.formula"))
                .into_any_element(),
        );
        blocks.push(p("leaderboard.rating.formulaWhy"));
        blocks.push(Self::figure(
            bell_curves(
                "formula",
                vec![Curve::new(2260., 139.3)],
                (1500., 3000.),
                250.,
                vec![
                    Marker {
                        value: 2260.,
                        label: format!(
                            "{} {}",
                            t("leaderboard.rating.figure.mean"),
                            format::number(2260)
                        ),
                    },
                    Marker {
                        value: 1842.,
                        label: format!(
                            "{} {}",
                            t("leaderboard.rating.figure.listed"),
                            format::number(1842)
                        ),
                    },
                ],
                Some(Span {
                    from: 1842.,
                    to: 2260.,
                    label: format!("3 \u{d7} {}", format::decimal(139.3)),
                }),
                t("leaderboard.rating.formulaExample"),
                cx,
            ),
            Self::caption("leaderboard.rating.formulaExample"),
            cx,
        ));
        blocks.push(p("leaderboard.rating.thirtyGames"));

        section(3, &mut blocks);
        blocks.push(p("leaderboard.rating.nothingForAWinBody"));
        blocks.push(p("leaderboard.rating.wentDownOnAWin"));

        section(4, &mut blocks);
        blocks.push(p("leaderboard.rating.teamsBody"));

        section(5, &mut blocks);
        blocks.push(p("leaderboard.rating.balanceBody"));
        blocks.push(p("leaderboard.rating.balanceDeviation"));
        blocks.push(
            div()
                .flex()
                .flex_wrap()
                .gap(colors.space(3))
                .children(
                    [
                        (
                            "balance-new",
                            1500.,
                            500.,
                            "leaderboard.rating.balanceNewCaption",
                            "leaderboard.rating.newPlayerAlt",
                        ),
                        (
                            "balance-settled",
                            1188.,
                            91.,
                            "leaderboard.rating.balanceSettledCaption",
                            "leaderboard.rating.afterThirtyAlt",
                        ),
                    ]
                    .into_iter()
                    .map(|(id, mean, deviation, caption, alt)| {
                        div().flex_1().min_w(px(280.)).child(Self::figure(
                            bell_curves(
                                id,
                                vec![Curve::new(mean, deviation)],
                                (0., 3000.),
                                1000.,
                                Vec::new(),
                                None,
                                t(alt),
                                cx,
                            ),
                            Self::caption(caption),
                            cx,
                        ))
                    }),
                )
                .into_any_element(),
        );
        blocks.push(p("leaderboard.rating.balanceChainLead"));
        blocks.push(Self::figure(
            skill_chain(t("leaderboard.rating.skillChainAlt"), cx),
            Self::caption("leaderboard.rating.skillChainCaption"),
            cx,
        ));
        blocks.push(
            div()
                .max_w(px(MEASURE))
                .pl(colors.space(3))
                .border_l_2()
                .border_color(colors.border_strong)
                .text_size(px(13.))
                .line_height(relative(1.6))
                .text_color(colors.muted)
                .child(crate::i18n::label("leaderboard.rating.balanceCaveat"))
                .into_any_element(),
        );

        section(6, &mut blocks);
        blocks.push(p("leaderboard.rating.whichGamesBody"));
        blocks.push(p("leaderboard.rating.unratedLead"));
        blocks.push(
            div()
                .id("rating-unrated")
                .role(Role::List)
                .max_w(px(MEASURE))
                .flex()
                .flex_col()
                .gap(colors.space(1))
                .text_size(px(14.))
                .line_height(relative(1.6))
                .children(
                    [
                        "leaderboard.rating.unratedSettings",
                        "leaderboard.rating.unratedMap",
                        "leaderboard.rating.unratedTeams",
                        "leaderboard.rating.unratedShort",
                        "leaderboard.rating.unratedSimMods",
                        "leaderboard.rating.unratedDesyncs",
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(index, key)| {
                        div()
                            .id(("rating-unrated-item", index))
                            .role(Role::ListItem)
                            .flex()
                            .gap(colors.space(2))
                            .child(div().text_color(colors.muted).child("\u{2022}"))
                            .child(div().flex_1().child(t(key)))
                    }),
                )
                .into_any_element(),
        );
        blocks.push(
            panel(cx)
                .max_w(px(MEASURE))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(colors.space(3))
                .p(colors.space(4))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(220.))
                        .child(crate::i18n::label("leaderboard.rating.moreOnTheWiki")),
                )
                .child(
                    crate::controls::button("rating-open-wiki")
                        .primary()
                        .icon(IconName::ExternalLink)
                        .label(crate::i18n::label("leaderboard.rating.openWiki"))
                        .on_click(|_, _, cx| cx.open_url(RATING_SYSTEM_WIKI)),
                )
                .into_any_element(),
        );
        (blocks, anchors)
    }
}

impl Render for Explainer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let (blocks, anchors) = self.blocks(cx);
        let height = f32::from(window.viewport_size().height) * 0.72;
        let wide = f32::from(window.viewport_size().width) >= 860.;
        let active = self.active_section(&anchors);
        // `.reading-toc` of the web's `ReadingLayout`: a 240 px column whose
        // entries hang from a 1 px rail in the border colour, the section
        // being read marked by its piece of the rail in the text colour.
        let contents = div()
            .id("rating-contents")
            .role(Role::Navigation)
            .aria_label(crate::i18n::label("common.contents"))
            .w(px(240.))
            .flex_none()
            .flex()
            .flex_col()
            .child(
                // Lined up with the entries' text, not with the rail.
                div()
                    .pl(px(13.))
                    .pb(colors.space(2))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted)
                    .child(crate::i18n::label("common.contents")),
            )
            .children(SECTIONS.iter().enumerate().map(|(index, key)| {
                let anchor = anchors[index];
                let scroll = self.scroll.clone();
                let current = active == index;
                div()
                    .id(("rating-contents-entry", index))
                    .role(Role::Link)
                    .aria_label(t(key))
                    .aria_selected(current)
                    .tab_index(0)
                    .pl(px(12.))
                    .py(px(4.))
                    .border_l_1()
                    .border_color(if current { colors.text } else { colors.border })
                    .text_size(px(13.))
                    .line_height(relative(1.35))
                    .text_color(if current { colors.text } else { colors.muted })
                    .when(current, |entry| entry.font_weight(FontWeight::SEMIBOLD))
                    .cursor_pointer()
                    .hover(|style| style.text_color(colors.text))
                    .focus_visible(|style| style.bg(colors.surface_hover).text_color(colors.text))
                    .on_click({
                        let scroll = scroll.clone();
                        move |_, window, _| {
                            scroll.scroll_to_top_of_item(anchor);
                            window.refresh();
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            scroll.scroll_to_top_of_item(anchor);
                            window.refresh();
                            cx.stop_propagation();
                        }
                    })
                    .child(t(key))
            }));
        div()
            .id("rating-explainer")
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .gap(colors.space(4))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .id("rating-explainer-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::i18n::label("leaderboard.rating.explainTitle")),
                    )
                    .child(
                        div()
                            .max_w(px(MEASURE))
                            .text_size(px(15.))
                            .line_height(relative(1.55))
                            .text_color(colors.muted)
                            .child(crate::i18n::label("leaderboard.rating.lede")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(colors.space(4))
                    .h(px(height))
                    .child(crate::scrollbars::panel(
                        div()
                            .id("rating-explainer-body")
                            .track_scroll(&self.scroll)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(colors.space(3))
                            .pr(colors.space(3))
                            .children(blocks),
                        Some(&self.scroll),
                    ))
                    .when(wide, |this| this.child(contents)),
            )
    }
}
