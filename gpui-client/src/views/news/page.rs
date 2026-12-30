//! The news hub's page: the featured story beside the ways to follow and
//! support FAF, the other stories in a row to page through, and the menus and
//! invitations under them.
//!
//! The page keeps the site's own look (`newshub.css` on www.faforever.com), as
//! it does embedded in the standard client: always dark, with the site's
//! greys, whatever theme the client wears. Most lengths there are a share of
//! the page's width, so they are here.

use gpui_kit::prelude::*;
use gpui_kit::*;

use super::feed::{Feed, Invitation, Post};
use crate::i18n::t;
use crate::theme::icon;

const BLACK: u32 = 0x000000;
const PANEL: u32 = 0x262626;
const ROW: u32 = 0x3f3f3f;
const TEXT: u32 = 0xffffff;
pub(super) const COPY: u32 = 0xb2b2b2;
const FAINT: u32 = 0x696969;
/// The site's orange, under the pointer on "Report a bug".
const ORANGE: u32 = 0xec9d36;

const BACKGROUND: &str = "https://www.faforever.com/images/newshub.jpg";
const DISCORD_LOGO: &str = "https://www.faforever.com/images/logos/discord.svg";
const TWITCH_LOGO: &str = "https://www.faforever.com/images/logos/twitch.png";
const YOUTUBE_LOGO: &str = "https://www.faforever.com/images/logos/youtube.png";
const PATREON_LOGO: &str = "https://www.faforever.com/images/logos/patreon.png";

/// Public `faforever.com` icons rendered at their native size via `img(url)`
/// (no `#fit=` resize), safe to warm directly into GPUI's picture cache.
/// `DISCORD_LOGO` is bundled locally (`assets/news/discord.svg`) and skipped.
pub(super) fn preload_icon_urls() -> Vec<String> {
    vec![TWITCH_LOGO.to_owned(), YOUTUBE_LOGO.to_owned()]
}

/// Public `faforever.com` raster pictures rendered via `img_within` (`#fit=`),
/// warmed into the disk cache only so startup does not decode and retain a
/// redundant full-resolution copy alongside the viewport-fitted texture.
pub(super) fn preload_disk_urls(feed: &Feed) -> Vec<String> {
    let mut urls = vec![BACKGROUND.to_owned(), PATREON_LOGO.to_owned()];
    for post in feed.posts.iter().take(6) {
        if let Some(url) = &post.picture {
            urls.push(url.clone());
        }
    }
    urls
}

const DISCORD: &str = "https://discord.gg/mXahVSKGVb";
const TWITCH: &str =
    "https://www.twitch.tv/directory/game/Supreme%20Commander%3A%20Forged%20Alliance";
const YOUTUBE: &str = "https://www.youtube.com/channel/UChiCO27pbaXDR0d0JfxlIpw";
const PATREON: &str = "https://www.patreon.com/faf";
const REPORT_BUG: &str = "https://discord.com/channels/197033481883222026/907037442832482315";
const SUBMIT_NEWS: &str = "https://discord.com/channels/197033481883222026/1102940262617067541";

/// The site's menus: each heading's key, with its entries' keys and addresses.
const MENUS: [(&str, [(&str, &str); 3]); 3] = [
    (
        "news.newPlayers",
        [
            (
                "news.faq",
                "https://forum.faforever.com/category/18/frequently-asked-questions",
            ),
            ("news.firstTime", "https://youtu.be/Nks9loE96ok"),
            (
                "news.guides",
                "https://wiki.faforever.com/en/Play/Learning/Learning-SupCom",
            ),
        ],
    ),
    (
        "news.community",
        [
            ("news.forums", "https://forum.faforever.com"),
            ("news.statistics", "https://kazbek.github.io/FAF-Analytics/"),
            ("news.guidelines", "https://www.faforever.com/coc"),
        ],
    ),
    (
        "news.development",
        [
            ("news.github", "https://github.com/FAForever/fa"),
            ("news.contribute", "https://faforever.com/contribution"),
            (
                "news.vaultRules",
                "https://wiki.faforever.com/en/Vault-Rules",
            ),
        ],
    ),
];

/// The space between two story cards.
const CARD_GAP: f32 = 25.;
/// An arrow beside the row of stories, and the space between them.
const ARROW: f32 = 31.;
const ARROW_GAP: f32 = 14.;

/// The featured story's height beside the links, whatever the width.
const FEATURE: f32 = 295.;
/// Past this page width the support panel stops growing: it shares the
/// featured story's fixed height, and its last line ended up under the
/// stories on ultrawide screens.
const WIDEST_SUPPORT: f32 = 2600.;
/// The line height of the site's fonts, as a share of their size.
const LINE: f32 = 1.22;

/// The page's lengths at one width, by the site's own breakpoints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Measures {
    pub(super) margin: f32,
    /// The width inside the margins.
    inner: f32,
    /// Whether the featured story and the links beside it share a row.
    beside: bool,
    feature: f32,
    feature_title: f32,
    feature_text: f32,
    logo: f32,
    support: f32,
    patreon: f32,
    report: f32,
    card: f32,
    picture: f32,
    card_title: f32,
    card_text: f32,
    submit: f32,
    menu_gap: f32,
    menu_title: f32,
    menu_text: f32,
}

impl Measures {
    pub(super) fn at(width: f32) -> Self {
        let share = |percent: f32| (width * percent / 100.).round();
        // The site drops to the next layout at these widths.
        let step = |wide: f32, middle: f32, small: f32, narrow: f32| {
            if width > 1400. {
                wide
            } else if width > 1000. {
                middle
            } else if width > 875. {
                small
            } else {
                narrow
            }
        };
        let margin = step(50., 50., 50., 20.);
        Self {
            margin,
            inner: width - 2. * margin,
            beside: width > 875.,
            feature: if width > 875. { FEATURE } else { share(35.) },
            feature_title: step(width * 0.011, 20., 18., 14.),
            feature_text: step(width * 0.009, 16., 14., 12.),
            logo: 24.,
            support: (width.min(WIDEST_SUPPORT) * 0.02).max(18.),
            patreon: (width.min(WIDEST_SUPPORT) * step(0.123, 0.123, 0.123, 0.138)).round(),
            report: 16.5,
            card: share(step(16., 23., 30., 40.)),
            picture: share(step(10., 14., 20., 24.)),
            card_title: step(16., 14., 14., 14.),
            card_text: step(14., 12., 12., 12.),
            submit: width * step(0.018, 0.0225, 0.0225, 0.03),
            menu_gap: step(32., 32., 16., 16.),
            menu_title: step(19., 14., 12., 12.),
            menu_text: 12.,
        }
    }

    /// How far the row of `cards` reaches past the room it has.
    fn overflow(&self, cards: usize) -> f32 {
        let room = self.inner - 2. * (ARROW + ARROW_GAP);
        let row = cards as f32 * (self.card + CARD_GAP) - CARD_GAP;
        (row - room).max(0.)
    }
}

/// Round the background target box up to 128 px buckets so dragging the window
/// edge or toggling the sidebar does not re-decode the backdrop on every pixel.
fn quantized_viewport(viewport: Size<Pixels>) -> Size<Pixels> {
    let bucket = |side: Pixels| px(((f32::from(side) / 128.).ceil().max(1.)) * 128.);
    size(bucket(viewport.width), bucket(viewport.height))
}

/// The picture behind the whole page.
pub(super) fn background(viewport: Size<Pixels>) -> Div {
    div()
        .absolute()
        .inset_0()
        .bg(rgb(BLACK))
        .overflow_hidden()
        .child(
            crate::http::pictures::img_within(BACKGROUND, quantized_viewport(viewport))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_fallback(|| div().into_any_element()),
        )
}

pub(super) fn page(feed: &Feed, measures: Measures, stories: &ScrollHandle) -> AnyElement {
    let (featured, others) = match feed.posts.split_first() {
        Some((featured, others)) => (Some(featured), others),
        None => (None, &[][..]),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(24.))
        .child(
            div()
                .flex()
                .gap(px(20.))
                .when(!measures.beside, |row| row.flex_col())
                .children(featured.map(|post| featured_story(post, measures)))
                .child(follow(measures)),
        )
        .child(story_row(others, measures, stories))
        .child(menus(&feed.invitations, measures))
        .into_any_element()
}

/// Something that leads to `link` in the system browser: a link for screen
/// readers and the keyboard, darker under the pointer. Without an address it
/// stays a plain block.
fn linked(
    element: Stateful<Div>,
    name: &str,
    link: Option<&str>,
    hover: u32,
    hover_text: Option<u32>,
) -> Stateful<Div> {
    let Some(link) = link.map(str::to_owned) else {
        return element.role(Role::Article).aria_label(name.to_owned());
    };
    let on_key = link.clone();
    element
        .role(Role::Link)
        .aria_label(name.to_owned())
        .aria_description(t("embed.openExternalTitle"))
        .tab_index(0)
        .cursor_pointer()
        .hover(move |style| {
            let style = style.bg(rgb(hover));
            match hover_text {
                Some(color) => style.text_color(rgb(color)),
                None => style,
            }
        })
        .focus_visible(move |style| {
            let style = style.bg(rgb(hover)).underline();
            match hover_text {
                Some(color) => style.text_color(rgb(color)),
                None => style,
            }
        })
        .on_click(move |_, _, cx| cx.open_url(&link))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                cx.open_url(&on_key);
                cx.stop_propagation();
            }
        })
}

fn title(text: &str, size: f32) -> Div {
    div()
        .text_size(px(size))
        .line_height(relative(LINE))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(TEXT))
        .child(text.to_owned())
}

fn copy(text: &str, size: f32) -> Div {
    div()
        .text_size(px(size))
        .line_height(relative(1.5))
        .text_color(rgb(COPY))
        .child(text.to_owned())
}

/// A story's picture filling its box, or the bare box while it loads or when
/// there is none.
fn picture(url: Option<&str>, width: f32, height: f32) -> Div {
    div()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .bg(rgb(BLACK))
        .flex()
        .items_center()
        .justify_center()
        .map(|frame| match url {
            Some(url) => {
                let bucket = |side: f32| px(((side / 64.).ceil().max(1.)) * 64.);
                frame.child(
                    crate::http::pictures::img_within(
                        url.to_owned(),
                        size(bucket(width), bucket(height)),
                    )
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(|| div().into_any_element()),
                )
            }
            None => frame.child(icon("news").size(px(24.)).text_color(rgb(FAINT))),
        })
}

fn featured_story(post: &Post, measures: Measures) -> Stateful<Div> {
    // Nine of the site's twelve columns, and its picture five twelfths of that.
    let width = if measures.beside {
        ((measures.inner - 220.) * 0.75 + 160.).round()
    } else {
        measures.inner
    };
    let story = div()
        .id("news-featured")
        .flex_none()
        .w(px(width))
        .h(px(measures.feature))
        .flex()
        .overflow_hidden()
        .bg(rgb(PANEL))
        .child(picture(
            post.picture.as_deref(),
            (width * 5. / 12.).round(),
            measures.feature,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .p(px(16.))
                .child(
                    title(&post.title.to_uppercase(), measures.feature_title)
                        .px(px(measures.feature_title * 0.25)),
                )
                .child(copy(&post.text, measures.feature_text).p(px(measures.feature_text * 0.8))),
        );
    linked(story, &post.title, post.link.as_deref(), BLACK, None)
}

fn logo(picture: Img, width: f32, height: f32) -> Img {
    picture
        .w(px(width))
        .h(px(height))
        .object_fit(ObjectFit::Contain)
        .with_fallback(|| div().into_any_element())
}

/// Where FAF can be followed and supported, and where a bug is reported.
fn follow(measures: Measures) -> Div {
    let channel = |name: &'static str, link: &str, url: &'static str, colors: (u32, u32)| {
        linked(
            div()
                .id(SharedString::from(format!("news-{name}")))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(colors.0))
                .child(logo(
                    crate::http::pictures::img(url),
                    measures.logo * 1.45,
                    measures.logo,
                )),
            name,
            Some(link),
            colors.1,
            None,
        )
    };
    let support = t("news.support");
    let report = t("news.reportBug");
    // The site's file is 5834 pixels wide, 26 MB once decoded. In steps wide
    // enough that a resized window almost never decodes it again.
    let patreon = px((measures.patreon / 512.).ceil().max(1.) * 512.);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        // At least as tall as the story: a title that wraps pushes the stories
        // down instead of reaching under them.
        .when(measures.beside, |panel| panel.min_h(px(measures.feature)))
        .child(
            div()
                .flex_1()
                .min_h(px(measures.logo + 20.))
                .flex()
                .child(channel(
                    "Discord",
                    DISCORD,
                    DISCORD_LOGO,
                    (0x151d48, 0x000c3c),
                ))
                .child(channel("Twitch", TWITCH, TWITCH_LOGO, (0x291548, 0x24003c)))
                .child(channel(
                    "YouTube",
                    YOUTUBE,
                    YOUTUBE_LOGO,
                    (0x481515, 0x3c0000),
                )),
        )
        .child(linked(
            div()
                .id("news-support")
                .flex_none()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(measures.support * 0.25))
                .px(px(measures.support * 0.5))
                .pt(px(measures.support * 0.5))
                .pb(px(measures.support * 0.75))
                .bg(rgb(PANEL))
                .child(title(&support.to_uppercase(), measures.support).text_center())
                .child(logo(
                    crate::http::pictures::img_within(PATREON_LOGO, size(patreon, patreon * 0.204)),
                    measures.patreon,
                    measures.patreon * 0.204,
                )),
            &format!("{support}: Patreon"),
            Some(PATREON),
            BLACK,
            None,
        ))
        .child(linked(
            div()
                .id("news-report-bug")
                .flex_none()
                .p(px(measures.report * 0.5))
                .text_center()
                .text_size(px(measures.report))
                .line_height(relative(LINE))
                .bg(rgb(ROW))
                .text_color(rgb(TEXT))
                .child(report.clone()),
            &report,
            Some(REPORT_BUG),
            ORANGE,
            Some(BLACK),
        ))
}

/// The other stories, with an arrow at each end that moves the row by a card.
fn story_row(others: &[Post], measures: Measures, scroll: &ScrollHandle) -> Div {
    let submit = t("news.submit");
    let end = measures.overflow(others.len() + 1);
    let arrow = |forward: bool| {
        let (id, mark, label) = if forward {
            ("news-next", "arrowRight", t("training.series.next"))
        } else {
            ("news-previous", "arrowLeft", t("training.series.previous"))
        };
        let step = if forward { -1. } else { 1. } * (measures.card + CARD_GAP);
        let scroll = scroll.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .flex_none()
            .w(px(ARROW))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(ROW))
            .text_color(rgb(if end > 0. { TEXT } else { FAINT }))
            .child(icon(mark).size(px(18.)))
            .when(end > 0., |arrow| {
                let scroll_key = scroll.clone();
                arrow
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(BLACK)))
                    .focus_visible(|style| style.bg(rgb(BLACK)))
                    .on_click(move |_, window, _| {
                        let now = f32::from(scroll.offset().x);
                        scroll.set_offset(point(px((now + step).clamp(-end, 0.)), px(0.)));
                        window.refresh();
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            let now = f32::from(scroll_key.offset().x);
                            scroll_key.set_offset(point(px((now + step).clamp(-end, 0.)), px(0.)));
                            window.refresh();
                            cx.stop_propagation();
                        }
                    })
            })
    };
    div()
        .flex()
        .gap(px(ARROW_GAP))
        .child(arrow(false))
        .child(
            div()
                .id("news-stories")
                .flex_1()
                .min_w_0()
                .flex()
                .gap(px(CARD_GAP))
                .overflow_x_scroll()
                // The wheel keeps moving the page while it is over the row.
                .restrict_scroll_to_axis()
                .track_scroll(scroll)
                .children(
                    others
                        .iter()
                        .enumerate()
                        .map(|(index, post)| story_card(index, post, measures)),
                )
                .child(linked(
                    div()
                        .id("news-submit")
                        .flex_none()
                        .w(px(measures.card))
                        .min_h(px(measures.picture * 1.6))
                        .p(px(21.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(PANEL))
                        .child(
                            title(&submit, measures.submit)
                                .text_center()
                                .w_full()
                                .text_color(rgb(FAINT)),
                        ),
                    &submit,
                    Some(SUBMIT_NEWS),
                    BLACK,
                    None,
                )),
        )
        .child(arrow(true))
}

fn story_card(index: usize, post: &Post, measures: Measures) -> Stateful<Div> {
    let card = div()
        .id(("news-post", index))
        .flex_none()
        .w(px(measures.card))
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(rgb(PANEL))
        .child(picture(
            post.picture.as_deref(),
            measures.card,
            measures.picture,
        ))
        .child(
            div()
                .p(px(if measures.card_title > 14. { 8. } else { 4. }))
                .child(
                    title(&post.title, measures.card_title)
                        .px(px(measures.card_title * 0.25))
                        .pt(px(measures.card_title * 0.25)),
                )
                .when(!post.text.is_empty(), |body| {
                    body.child(copy(&post.text, measures.card_text).p(px(measures.card_text * 0.5)))
                }),
        );
    linked(card, &post.title, post.link.as_deref(), BLACK, None)
}

fn heading(id: SharedString, text: &str, size: f32) -> Stateful<Div> {
    title(&text.to_uppercase(), size)
        .id(id)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(text.to_owned())
        // Narrow at the sides, so a long word fits its column.
        .px(px(4.))
        .py(px(size * 0.8))
        .text_center()
        .bg(rgb(PANEL))
}

/// The menus and, beside them, what is coming up.
fn menus(invitations: &[Invitation], measures: Measures) -> Div {
    let column = ((measures.inner / 6.) - measures.menu_gap).floor();
    let events = ((measures.inner / 2.) - measures.menu_gap).floor();
    let menu = |(name, entries): (&'static str, [(&'static str, &'static str); 3])| {
        div()
            .flex()
            .flex_col()
            .bg(rgb(ROW))
            .map(|menu| {
                if measures.beside {
                    menu.w(px(column)).flex_none()
                } else {
                    menu.w(px(events)).flex_none()
                }
            })
            .child(heading(name.into(), &t(name), measures.menu_title))
            .children(entries.map(|(key, link)| {
                let name = t(key);
                linked(
                    div()
                        .id(key)
                        .px(px(6.))
                        .py(px(measures.menu_text * 0.8))
                        .text_center()
                        .text_size(px(measures.menu_text))
                        .line_height(px(14.))
                        .text_color(rgb(COPY))
                        .child(name.clone()),
                    &name,
                    Some(link),
                    BLACK,
                    Some(TEXT),
                )
            }))
    };
    div()
        .flex()
        .flex_wrap()
        .gap(px(measures.menu_gap))
        .children(MENUS.map(menu))
        .when(!invitations.is_empty(), |row| {
            row.child(
                div()
                    .flex_none()
                    .w(px(events))
                    .flex()
                    .flex_col()
                    .bg(rgb(ROW))
                    .child(
                        heading(
                            "news-upcoming".into(),
                            &t("news.upcoming"),
                            measures.menu_title,
                        )
                        .py(px(measures.menu_title)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .children(invitations.iter().enumerate().map(invitation)),
                    ),
            )
        })
}

fn invitation((index, invitation): (usize, &Invitation)) -> Stateful<Div> {
    let paragraph = |text: &str| {
        div()
            .p(px(7.))
            .text_size(px(14.))
            .line_height(relative(1.5))
            .child(text.to_owned())
    };
    linked(
        div()
            .id(("news-invitation", index))
            .flex_1()
            .min_w_0()
            .text_center()
            .text_color(rgb(COPY))
            .child(paragraph(&invitation.title))
            .children(invitation.text.iter().map(|text| paragraph(text))),
        &invitation.title,
        Some(&invitation.link),
        BLACK,
        Some(TEXT),
    )
}

#[cfg(test)]
mod tests {
    use super::{Measures, ARROW, ARROW_GAP, CARD_GAP, LINE};

    #[test]
    fn lengths_follow_the_sites_breakpoints() {
        let wide = Measures::at(1500.);
        assert_eq!((wide.feature, wide.card, wide.picture), (295., 240., 150.));
        let middle = Measures::at(1200.);
        assert_eq!((middle.feature, middle.card), (295., 276.));
        assert!(Measures::at(900.).beside);
        assert!(!Measures::at(800.).beside);
    }

    #[test]
    fn no_text_falls_under_the_smallest_size() {
        for width in [300., 800., 900., 1001., 1401., 3400.] {
            let at = Measures::at(width);
            for size in [at.feature_text, at.card_text, at.menu_text, at.report] {
                assert!(size >= 11., "{size} at {width}");
            }
        }
    }

    #[test]
    fn the_support_panel_fits_beside_the_featured_story() {
        for width in [900., 1500., 2560., 3240., 3440., 5120.] {
            let at = Measures::at(width);
            let channels = at.logo + 20.;
            let support = at.support * (0.5 + LINE + 0.25 + 0.75) + at.patreon * 0.204;
            let report = at.report * (1. + LINE);
            let height = channels + support + report;
            assert!(height <= at.feature, "{height} at {width}");
        }
    }

    #[test]
    fn the_row_moves_only_as_far_as_its_last_card() {
        let at = Measures::at(1500.);
        assert_eq!(at.overflow(2), 0.);
        let room = 1400. - 2. * (ARROW + ARROW_GAP);
        assert_eq!(at.overflow(8), 8. * (240. + CARD_GAP) - CARD_GAP - room);
    }
}
