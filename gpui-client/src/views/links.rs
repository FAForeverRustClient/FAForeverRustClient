//! The Links tab, a port of `ui/src/features/links/` (`LinksView.tsx`,
//! `linkDirectory.ts`): FAF's own destinations in two cards (websites and
//! community, streams and videos, the Twitch channel marked live while it
//! broadcasts), then the repositories and the people thanked. Every address
//! opens in the system browser. Keep the constructor's signature:
//! `views::build` calls it.

use faf_domain::state::{LiveStream, StreamsCommand};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_plural};
use crate::theme::{icon, tokens, Tokens};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Play,
    Watch,
}

const SECTIONS: [(Section, &str); 2] = [
    (Section::Play, "links.section.play"),
    (Section::Watch, "links.section.watch"),
];

/// One destination. All of them are run by FAF (#651), so every row carries
/// the Official tag.
struct DirectoryLink {
    id: &'static str,
    icon: &'static str,
    name: &'static str,
    hint: &'static str,
    href: &'static str,
    section: Section,
    /// The streaming platform's login, for the live mark.
    channel: Option<&'static str>,
}

const DIRECTORY: [DirectoryLink; 8] = [
    DirectoryLink {
        id: "faforever",
        icon: "globe",
        name: "links.entry.website",
        hint: "links.entry.websiteHint",
        href: "https://www.faforever.com/",
        section: Section::Play,
        channel: None,
    },
    DirectoryLink {
        id: "discord",
        icon: "discord",
        name: "links.entry.discord",
        hint: "links.entry.discordHint",
        href: "https://discord.gg/fQxrjwru6E",
        section: Section::Play,
        channel: None,
    },
    DirectoryLink {
        id: "wiki",
        icon: "book",
        name: "links.entry.wiki",
        hint: "links.entry.wikiHint",
        href: "https://wiki.faforever.com/",
        section: Section::Play,
        channel: None,
    },
    DirectoryLink {
        id: "forum",
        icon: "chat",
        name: "links.entry.forum",
        hint: "links.entry.forumHint",
        href: "https://forum.faforever.com/",
        section: Section::Play,
        channel: None,
    },
    DirectoryLink {
        id: "tournaments",
        icon: "trophy",
        name: "links.entry.tournaments",
        hint: "links.entry.tournamentsHint",
        href: "https://tournaments.faforever.com/",
        section: Section::Play,
        channel: None,
    },
    DirectoryLink {
        id: "daily",
        icon: "calendar",
        name: "links.entry.daily",
        hint: "links.entry.dailyHint",
        href: "https://daily.faforever.com/",
        section: Section::Play,
        channel: None,
    },
    DirectoryLink {
        id: "twitch",
        icon: "twitch",
        name: "links.entry.twitch",
        hint: "links.entry.twitchHint",
        href: "https://www.twitch.tv/faflive",
        section: Section::Watch,
        channel: Some("faflive"),
    },
    DirectoryLink {
        id: "youtube",
        icon: "youtube",
        name: "links.entry.youtube",
        hint: "links.entry.youtubeHint",
        href: "https://www.youtube.com/c/ForgedAllianceForever",
        section: Section::Watch,
        channel: None,
    },
];

/// The repository groups, in drawing order: this client first.
const REPOSITORY_GROUPS: [(&str, &str); 3] = [
    ("client", "links.repos.client"),
    ("faf", "links.repos.faf"),
    ("others", "links.repos.others"),
];

/// `(group, name, description, href)`.
const REPOSITORIES: [(&str, &str, &str, &str); 7] = [
    (
        "client",
        "contribution.repo.rust",
        "contribution.repo.rustHint",
        "https://github.com/FAForeverRustClient/FAForeverRustClient",
    ),
    (
        "faf",
        "contribution.repo.github",
        "contribution.repo.githubHint",
        "https://github.com/FAForever",
    ),
    (
        "faf",
        "contribution.repo.game",
        "contribution.repo.gameHint",
        "https://github.com/FAForever/fa",
    ),
    (
        "faf",
        "contribution.repo.patches",
        "contribution.repo.patchesHint",
        "https://github.com/FAForever/FA-Binary-Patches",
    ),
    (
        "faf",
        "contribution.repo.server",
        "contribution.repo.serverHint",
        "https://github.com/FAForever/server",
    ),
    (
        "others",
        "contribution.repo.java",
        "contribution.repo.javaHint",
        "https://github.com/FAForever/downlords-faf-client",
    ),
    (
        "others",
        "contribution.repo.python",
        "contribution.repo.pythonHint",
        "https://github.com/FAForever/client",
    ),
];

/// The people thanked, as the web client lists them: `(name, note key)`.
const ACKNOWLEDGMENTS: [(&str, Option<&str>); 4] = [
    ("Seraphim-Noob", None),
    ("Nory", None),
    ("Nuggets", Some("links.thanks.note.feedback")),
    (
        "Katsu- & DPG Clan",
        Some("links.thanks.note.ruLocalization"),
    ),
];

/// The address a row leads to, as a reader says it: the host without `www.`.
fn display_host(href: &str) -> &str {
    let rest = href.split_once("://").map_or(href, |(_, rest)| rest);
    let host = rest.split(['/', '#', '?']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

/// The broadcast on a row's channel right now, matched on the login.
fn live_for<'a>(link: &DirectoryLink, live: &'a [LiveStream]) -> Option<&'a LiveStream> {
    let channel = link.channel?.trim();
    if channel.is_empty() {
        return None;
    }
    live.iter()
        .find(|stream| stream.channel.trim().eq_ignore_ascii_case(channel))
}

pub struct LinksView {
    _core: Entity<Core>,
    live: Vec<LiveStream>,
    _subscription: Subscription,
}

impl LinksView {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscription =
            cx.subscribe_in(&core, window, |this, core, event: &StateChanged, _, cx| {
                if event.touches(Slice::Streams) {
                    let next = core.read(cx).read(|state| state.streams.live.clone());
                    if next != this.live {
                        this.live = next;
                        cx.notify();
                    }
                }
            });
        // Look now, so the live mark is right without waiting for the ticker.
        core.read(cx).dispatch(StreamsCommand::Check);
        let live = core.read(cx).read(|state| state.streams.live.clone());
        Self {
            _core: core,
            live,
            _subscription: subscription,
        }
    }
}

/// A card: a raised header band with an uppercase title and optional count,
/// over a body container (`.links-card.surface`).
fn card(
    id: &'static str,
    title: String,
    count: Option<usize>,
    body: Div,
    colors: &Tokens,
) -> Stateful<Div> {
    let heading_id = SharedString::from(format!("{id}-heading"));
    div()
        .id(id)
        .role(Role::Region)
        .aria_label(title.clone())
        .flex()
        .flex_col()
        .min_w_0()
        .overflow_hidden()
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("md"))
        .child(
            div()
                .flex_none()
                .px(colors.space(3))
                .pt(colors.space(3))
                .pb(px(10.))
                .bg(colors.surface_raised)
                .border_b_1()
                .border_color(colors.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(colors.space(2))
                        .child(
                            div()
                                .id(heading_id)
                                .role(Role::Heading)
                                .aria_level(3)
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(colors.text)
                                .child(title.to_uppercase()),
                        )
                        .when_some(count, |this, count| {
                            let radius = (f32::from(colors.radius("sm")) - 2.0).max(0.0);
                            this.child(
                                div()
                                    .min_w(px(20.))
                                    .h(px(18.))
                                    .px(px(5.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(radius))
                                    .bg(colors.surface_hover)
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_height(px(11.))
                                    .text_color(colors.muted)
                                    .child(count.to_string()),
                            )
                        }),
                ),
        )
        .child(body)
}

/// The Official tag beside a directory name (`.links-tag.links-tag-official`).
fn official_tag(text: String, colors: &Tokens) -> Div {
    div()
        .flex_none()
        .px(px(5.))
        .rounded(colors.radius("sm"))
        .border_1()
        .border_color(colors.ok.opacity(0.35))
        .bg(colors.ok.opacity(0.12))
        .text_color(colors.color("ok-text"))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(17.))
        .child(text)
}

/// The Live badge at the start of a broadcasting channel's hint
/// (`.links-tag.links-tag-live`).
fn live_tag(text: String, colors: &Tokens) -> Div {
    div()
        .flex_none()
        .px(px(5.))
        .rounded(colors.radius("sm"))
        .bg(colors.error)
        .text_color(colors.text)
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .line_height(px(17.))
        .child(text)
}

/// A row that opens `href` in the system browser (`.links-row`).
#[allow(clippy::too_many_arguments)]
fn link_row(
    id: SharedString,
    glyph: &'static str,
    glyph_size: Pixels,
    gap: Pixels,
    is_live: bool,
    name: Div,
    hint: Div,
    href: &'static str,
    label: String,
    tooltip: Option<String>,
    colors: &Tokens,
) -> Stateful<Div> {
    let group_name = id.clone();
    let icon_color = if is_live {
        colors.color("error-text")
    } else {
        colors.muted
    };
    let hover_bg = if is_live {
        colors.error.opacity(0.18)
    } else {
        colors.surface_hover
    };
    let mut row = div()
        .id(id)
        .group(group_name.clone())
        .role(Role::Link)
        .aria_label(label)
        .tab_index(0)
        .flex()
        .items_start()
        .gap(gap)
        .min_w_0()
        // 6 px padding + 2 px transparent border matches the web's 8 px padding
        // and lets the 2 px focus ring paint without shifting the row.
        .p(px(6.))
        .border_2()
        .border_color(colors.accent.opacity(0.))
        .rounded(colors.radius("sm"))
        .when(is_live, |this| this.bg(colors.error.opacity(0.12)))
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .focus_visible(|style| style.border_color(colors.accent))
        .on_click(move |_, _, cx| cx.open_url(href))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                cx.open_url(href);
                cx.stop_propagation();
            }
        })
        .child(
            div()
                .flex_none()
                .mt(px(1.))
                .text_color(icon_color)
                .when(!is_live, |this| {
                    this.group_hover(group_name, |style| style.text_color(colors.text))
                })
                .child(icon(glyph).size(glyph_size)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(name)
                .child(
                    hint.text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(colors.muted),
                ),
        );
    if let Some(tip) = tooltip {
        row = row.tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        });
    }
    row
}

impl LinksView {
    fn directory_row(&self, link: &DirectoryLink, colors: &Tokens) -> Stateful<Div> {
        let live = live_for(link, &self.live);
        let host = display_host(link.href);
        let name = t(link.name);
        let origin_title = t("links.origin.officialTitle");
        let name_line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(name.clone()),
            )
            .child(official_tag(t("links.origin.official"), colors));
        let hint_line = match live {
            Some(stream) => {
                let title = if stream.title.trim().is_empty() {
                    t("links.liveNow")
                } else {
                    stream.title.clone()
                };
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(live_tag(t("links.live"), colors))
                    .child(div().min_w_0().child(match stream.viewers {
                        Some(viewers) => t_plural(
                            "links.liveWithViewers",
                            viewers.into(),
                            &[("title", &title)],
                        ),
                        None => title,
                    }))
            }
            None => div().min_w_0().child(t(link.hint)),
        };
        link_row(
            SharedString::from(format!("links-{}", link.id)),
            link.icon,
            px(18.),
            colors.space(3),
            live.is_some(),
            name_line,
            hint_line,
            link.href,
            format!("{name}, {host} ({origin_title})"),
            Some(format!("{host} ({origin_title})")),
            colors,
        )
    }
}

impl Render for LinksView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        // Matches `@container (max-width: 760px)` after sidebar and page padding.
        let viewport = f32::from(window.viewport_size().width);
        let rail = crate::shell::rail_width(window, cx);
        let wide = viewport - rail - 56. > 760.;

        let directory = div()
            .flex()
            .when(!wide, |this| this.flex_col())
            .items_stretch()
            .gap(colors.space(3))
            .pt(colors.space(4))
            .children(SECTIONS.iter().map(|&(section, key)| {
                let links: Vec<&DirectoryLink> = DIRECTORY
                    .iter()
                    .filter(|link| link.section == section)
                    .collect();
                let id = match section {
                    Section::Play => "links-section-play",
                    Section::Watch => "links-section-watch",
                };
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p(colors.space(2))
                    .children(links.iter().map(|link| self.directory_row(link, &colors)));
                card(id, t(key), Some(links.len()), body, &colors)
                    .when(wide, |this| this.flex_1().flex_basis(px(0.)))
            }));

        let repo_groups = div()
            .flex()
            .when(!wide, |this| this.flex_col())
            .items_start()
            .gap(colors.space(3))
            .p(colors.space(2))
            .children(REPOSITORY_GROUPS.iter().map(|&(group, title)| {
                div()
                    .when(wide, |this| this.flex_1().flex_basis(px(0.)))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .mx(colors.space(2))
                            .my(colors.space(1))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.muted)
                            .child(t(title)),
                    )
                    .children(
                        REPOSITORIES
                            .iter()
                            .filter(|repository| repository.0 == group)
                            .map(|&(_, name, description, href)| {
                                let label = t(name);
                                link_row(
                                    SharedString::from(format!("links-repo-{href}")),
                                    "github",
                                    px(16.),
                                    colors.space(2),
                                    false,
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.text)
                                        .child(label.clone()),
                                    div().min_w_0().child(t(description)),
                                    href,
                                    format!("{label}, {}", display_host(href)),
                                    None,
                                    &colors,
                                )
                            }),
                    )
            }));

        let repositories = card(
            "links-repositories",
            t("contribution.repositories"),
            None,
            repo_groups,
            &colors,
        )
        // Matches `grid-template-columns: repeat(4, 1fr)` with `grid-column: span 3`.
        .when(wide, |this| this.flex_basis(px(0.)).flex_grow(3.09));

        let thanks_body = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(colors.space(2))
            .children(ACKNOWLEDGMENTS.iter().map(|&(name, note)| {
                div()
                    .flex()
                    .items_start()
                    .gap(colors.space(2))
                    .min_w_0()
                    .p(colors.space(2))
                    .child(
                        div()
                            .flex_none()
                            .mt(px(1.))
                            .text_color(colors.muted)
                            .child(icon("user").size(px(16.))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.text)
                                    .child(name),
                            )
                            .when_some(note, |this, note| {
                                this.child(
                                    div()
                                        .text_size(px(12.))
                                        .line_height(px(17.))
                                        .text_color(colors.muted)
                                        .child(t(note)),
                                )
                            }),
                    )
            }));

        let thanks = card(
            "links-thanks",
            t("contribution.specialThanks"),
            None,
            thanks_body,
            &colors,
        )
        .when(wide, |this| this.flex_basis(px(0.)).flex_grow(1.0));

        div()
            .id("links")
            .size_full()
            .overflow_y_scrollbar()
            .pt(crate::theme::page_padding(cx))
            .px(crate::theme::page_padding(cx))
            .pb(px(18.))
            .text_size(colors.font_size)
            .child(
                div()
                    .w_full()
                    .max_w(px(1100.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("links-heading")
                            .role(Role::Heading)
                            .aria_level(2)
                            .text_size(px(20.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .child(t("links.title")),
                    )
                    .child(directory)
                    .child(
                        div()
                            .flex()
                            .when(!wide, |this| this.flex_col())
                            .items_stretch()
                            .gap(colors.space(3))
                            .pt(colors.space(4))
                            .child(repositories)
                            .child(thanks),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn stream(channel: &str) -> LiveStream {
        LiveStream {
            channel: channel.into(),
            ..Default::default()
        }
    }

    #[test]
    fn hosts_read_without_www() {
        assert_eq!(display_host("https://www.faforever.com/"), "faforever.com");
        assert_eq!(display_host("https://discord.gg/fQxrjwru6E"), "discord.gg");
    }

    #[test]
    fn live_mark_matches_the_channel_login() {
        let twitch = DIRECTORY.iter().find(|link| link.id == "twitch").unwrap();
        let youtube = DIRECTORY.iter().find(|link| link.id == "youtube").unwrap();
        let live = [stream(" FAFLive ")];
        assert!(live_for(twitch, &live).is_some());
        assert!(live_for(youtube, &live).is_none());
        assert!(live_for(twitch, &[stream("someone")]).is_none());
    }

    #[test]
    fn every_section_has_links() {
        for (section, _) in SECTIONS {
            assert!(DIRECTORY.iter().any(|link| link.section == section));
        }
    }
}
