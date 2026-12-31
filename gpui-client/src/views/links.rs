//! FAF destinations, live channels, repositories and acknowledgments.
//! Links open in the system browser.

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

/// All directory entries belong to FAF. Show their origin once per section.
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

fn section(
    id: &'static str,
    key: &str,
    official: bool,
    body: Div,
    colors: &Tokens,
) -> Stateful<Div> {
    let title = t(key);
    div()
        .id(id)
        .role(Role::Region)
        .aria_label(title.clone())
        .flex()
        .flex_col()
        .min_w_0()
        .gap(colors.space(2))
        .child(
            div()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .min_h(px(24.))
                .when(!official, |row| row.child(icon("github").size(px(18.))))
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-heading")))
                        .role(Role::Heading)
                        .aria_level(3)
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .when(official, |row| {
                    row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(1))
                            .text_size(px(12.))
                            .text_color(colors.color("ok-text"))
                            .child(icon("shield").size(px(14.)))
                            .child(t("links.origin.official")),
                    )
                }),
        )
        .child(
            body.flex()
                .flex_col()
                .min_w_0()
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(colors.radius("lg"))
                .p(colors.space(1)),
        )
}

/// Both the directory and repository lists use the whole row as the link.
fn link_row(
    id: SharedString,
    glyph: Option<&'static str>,
    name: String,
    hint: String,
    href: &'static str,
    live: bool,
    colors: &Tokens,
) -> Stateful<Div> {
    let host = display_host(href);
    let destination = if glyph.is_some() {
        format!("{host} ({})", t("links.origin.officialTitle"))
    } else {
        href.trim_start_matches("https://").to_owned()
    };
    let label = if live {
        format!("{name}, {}, {hint}, {destination}", t("links.live"))
    } else {
        format!("{name}, {destination}")
    };
    let hover_bg = if live {
        colors.error.opacity(0.16)
    } else {
        colors.surface_hover
    };
    div()
        .id(id.clone())
        .group(id.clone())
        .role(Role::Link)
        .aria_label(label)
        .tab_index(0)
        .flex()
        .items_center()
        .gap(colors.space(3))
        .min_w_0()
        .px(px(10.))
        .py(px(8.))
        .border_2()
        .border_color(colors.accent.opacity(0.))
        .rounded(colors.radius("md"))
        .when(live, |row| row.bg(colors.error.opacity(0.08)))
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .active(|style| style.opacity(0.8))
        .focus_visible(|style| style.border_color(colors.accent))
        .on_click(move |_, _, cx| cx.open_url(href))
        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| cx.open_url(href))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                cx.open_url(href);
                cx.stop_propagation();
            }
        })
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(destination.clone()).build(window, cx)
        })
        .when_some(glyph, |row, glyph| {
            row.child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("md"))
                    .bg(colors.surface_raised)
                    .text_color(if live {
                        colors.color("error-text")
                    } else {
                        colors.text
                    })
                    .child(icon(glyph).size(px(18.))),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(colors.space(2))
                        .items_center()
                        .text_size(px(14.))
                        .line_height(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name)
                        .when(live, |line| {
                            line.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(colors.color("error-text"))
                                    .font_weight(FontWeight::BOLD)
                                    .child(t("links.live")),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(colors.muted)
                        .child(hint),
                ),
        )
        .child(
            div()
                .flex_none()
                .text_color(colors.subtle)
                .group_hover(id, |style| style.text_color(colors.text))
                .child(icon("external").size(px(15.))),
        )
}

impl LinksView {
    fn directory_row(&self, link: &DirectoryLink, colors: &Tokens) -> Stateful<Div> {
        let live = live_for(link, &self.live);
        let hint = match live {
            Some(stream) => {
                let title = if stream.title.trim().is_empty() {
                    t("links.liveNow")
                } else {
                    stream.title.clone()
                };
                match stream.viewers {
                    Some(viewers) => t_plural(
                        "links.liveWithViewers",
                        viewers.into(),
                        &[("title", &title)],
                    ),
                    None => title,
                }
            }
            None => t(link.hint),
        };
        link_row(
            SharedString::from(format!("links-{}", link.id)),
            Some(link.icon),
            t(link.name),
            hint,
            link.href,
            live.is_some(),
            colors,
        )
    }
}

fn repositories(colors: &Tokens) -> Stateful<Div> {
    let body = div().children(REPOSITORY_GROUPS.iter().map(|&(group, key)| {
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(3))
                    .px(colors.space(3))
                    .pt(colors.space(2))
                    .pb(colors.space(1))
                    .child(
                        div()
                            .id(SharedString::from(format!("links-repo-heading-{group}")))
                            .role(Role::Heading)
                            .aria_level(4)
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.muted)
                            .child(t(key)),
                    )
                    .child(div().flex_1().h(px(1.)).bg(colors.border)),
            )
            .children(REPOSITORIES.iter().filter(|repo| repo.0 == group).map(
                |&(_, name, description, href)| {
                    link_row(
                        SharedString::from(format!("links-repo-{href}")),
                        None,
                        t(name),
                        t(description),
                        href,
                        false,
                        colors,
                    )
                },
            ))
    }));
    section(
        "links-repositories",
        "contribution.repositories",
        false,
        body,
        colors,
    )
}

fn thanks(colors: &Tokens) -> Stateful<Div> {
    div()
        .id("links-thanks")
        .role(Role::Region)
        .aria_label(t("contribution.specialThanks"))
        .border_t_1()
        .border_color(colors.border)
        .pt(colors.space(4))
        .flex()
        .flex_wrap()
        .gap_x(px(24.))
        .gap_y(colors.space(2))
        .items_center()
        .child(
            div()
                .id("links-thanks-heading")
                .role(Role::Heading)
                .aria_level(3)
                .flex()
                .items_center()
                .gap(colors.space(2))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(icon("users").size(px(16.)))
                .child(t("contribution.specialThanks")),
        )
        .children(ACKNOWLEDGMENTS.iter().map(|&(name, note)| {
            div()
                .flex()
                .flex_wrap()
                .items_baseline()
                .gap_x(colors.space(1))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(name)
                .when_some(note, |row, key| {
                    row.child(
                        div()
                            .text_color(colors.muted)
                            .font_weight(FontWeight::NORMAL)
                            .child(format!("({})", t(key))),
                    )
                })
        }))
}

impl Render for LinksView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let padding = crate::theme::page_padding(cx);
        let available =
            f32::from(window.viewport_size().width - padding * 2. - crate::scrollbars::GUTTER)
                - crate::shell::rail_width(window, cx);
        let wide = available >= 820.;
        let directory = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(20.))
            .when(wide, |column| column.flex_1())
            .children(SECTIONS.iter().map(|&(kind, key)| {
                let id = match kind {
                    Section::Play => "links-section-play",
                    Section::Watch => "links-section-watch",
                };
                let body = div().children(
                    DIRECTORY
                        .iter()
                        .filter(|link| link.section == kind)
                        .map(|link| self.directory_row(link, &colors)),
                );
                section(id, key, true, body, &colors)
            }));

        div()
            .id("links")
            .size_full()
            .overflow_y_scrollbar()
            .pt(padding)
            .px(padding)
            .pb(px(18.))
            .text_size(colors.font_size)
            .text_color(colors.text)
            .child(
                div()
                    .w_full()
                    .max_w(px(1200.))
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .child(
                        div()
                            .id("links-heading")
                            .role(Role::Heading)
                            .aria_level(2)
                            .text_size(px(20.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("links.title")),
                    )
                    .child(
                        div()
                            .flex()
                            .when(!wide, |row| row.flex_col())
                            .gap(px(20.))
                            .child(directory)
                            .child(repositories(&colors).when(wide, |column| column.flex_1())),
                    )
                    .child(thanks(&colors)),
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
