//! The News tab. The web client embeds the FAF news hub page
//! (`ui/src/features/news/NewsView.tsx`); the native client does not embed web
//! pages, since a child WebView2 costs about 260 MiB while shown. Instead this
//! tab reads the news hub's own data (`news/feed.rs`) and draws its stories
//! natively, laid out as on the page itself (`news/page.rs`). Each story opens where it leads in the system
//! browser, and the strip above keeps "Open in browser" for the whole page.
//!
//! Keep the constructor's signature: `views::build` calls it.

mod feed;
mod page;
pub(crate) use feed::inspect_cache;

use crate::controls::Button;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use self::feed::{Feed, NEWS_HUB_URL};
use self::page::Measures;
use crate::core::{Core, Slice, StateChanged};
use crate::i18n::t;
use crate::theme::{icon, tokens, Tokens};

enum State {
    /// Not asked for yet: the first time the tab is drawn, it loads.
    Idle,
    /// Loading, still showing what was there before a reload.
    Loading {
        previous: Option<Feed>,
    },
    Ready(Feed),
    Failed,
}

/// Shared news hub loader started at application boot so the public news
/// files and their pictures load in parallel with OAuth session restore.
struct NewsLoader {
    state: State,
    _load: Option<Task<()>>,
}

struct PreloadedNews(Entity<NewsLoader>);
impl Global for PreloadedNews {}

#[cfg(all(test, windows))]
pub(crate) fn seed_tour(cx: &mut App) {
    let feed = Feed {
        updated: std::time::SystemTime::now(),
        cached: false,
        posts: (1..=12)
            .map(|i| feed::Post {
                title: format!("Tournament results from round {i}"),
                text: "Results, highlights and upcoming matches from the latest round.".repeat(3),
                link: None,
                picture: None,
            })
            .collect(),
        invitations: Vec::new(),
    };
    let loader = cx.new(|_| NewsLoader {
        state: State::Ready(feed),
        _load: None,
    });
    cx.set_global(PreloadedNews(loader));
}

impl NewsLoader {
    fn new() -> Self {
        Self {
            state: State::Idle,
            _load: None,
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let previous = match std::mem::replace(&mut self.state, State::Idle) {
            State::Ready(feed) => Some(feed),
            State::Loading { previous } => previous,
            State::Idle | State::Failed => None,
        };
        // Nothing on screen yet: the stories from the last fetch stand in
        // while the new ones load.
        let stored = previous
            .is_none()
            .then(|| cx.background_spawn(async { feed::stored() }));
        self.state = State::Loading { previous };
        let client = cx.http_client();
        let feed = cx.background_spawn(feed::fetch(client));
        self._load = Some(cx.spawn(async move |this, cx| {
            if let Some(stored) = stored {
                if let Some(stored) = stored.await {
                    let _ = this.update(cx, |loader, cx| {
                        if let State::Loading { previous: None } = loader.state {
                            crate::http::pictures::warm(page::preload_icon_urls(), cx);
                            crate::http::pictures::warm_disk(page::preload_disk_urls(&stored), cx);
                            loader.state = State::Loading {
                                previous: Some(stored),
                            };
                            cx.notify();
                        }
                    });
                }
            }
            let result = feed.await;
            this.update(cx, |loader, cx| {
                let shown = match std::mem::replace(&mut loader.state, State::Idle) {
                    State::Loading { previous } => previous,
                    _ => None,
                };
                loader.state = match (result, shown) {
                    (Ok(feed), _) => {
                        crate::http::pictures::warm(page::preload_icon_urls(), cx);
                        crate::http::pictures::warm_disk(page::preload_disk_urls(&feed), cx);
                        State::Ready(feed)
                    }
                    // Older stories beat an error over an empty tab; the
                    // reload button stays to try again.
                    (Err(error), Some(mut shown)) => {
                        shown.cached = true;
                        tracing::warn!(%error, "news hub could not be refreshed");
                        State::Ready(shown)
                    }
                    (Err(error), None) => {
                        tracing::warn!(%error, "news hub could not be loaded");
                        State::Failed
                    }
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

/// Start loading the public news hub feed at application startup, in parallel
/// with window creation and session restore.
pub(crate) fn preload(cx: &mut App) {
    if cx.try_global::<PreloadedNews>().is_some() {
        return;
    }
    let loader = cx.new(|cx| {
        let mut loader = NewsLoader::new();
        loader.load(cx);
        loader
    });
    cx.set_global(PreloadedNews(loader));
}

pub struct NewsView {
    _navigation: Subscription,
    _loader_observation: Subscription,
    active: bool,
    loader: Entity<NewsLoader>,
    /// Where the row of stories stands.
    stories: ScrollHandle,
}

impl NewsView {
    pub fn new(core: Entity<Core>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let loader = cx
            .try_global::<PreloadedNews>()
            .map(|preloaded| preloaded.0.clone())
            .unwrap_or_else(|| {
                let loader = cx.new(|_| NewsLoader::new());
                cx.set_global(PreloadedNews(loader.clone()));
                loader
            });
        let loader_observation = cx.observe(&loader, |_, _, cx| cx.notify());
        let active = |core: &Entity<Core>, cx: &App| {
            core.read(cx)
                .read(|state| state.nav.active_tab == faf_domain::state::Tab::News)
        };
        let navigation = cx.subscribe(&core, move |this, core, event: &StateChanged, cx| {
            if !event.touches(Slice::Nav) {
                return;
            }
            let was_active = this.active;
            this.active = active(&core, cx);
            if this.active
                && !was_active
                && matches!(&this.loader.read(cx).state, State::Ready(feed) if feed.cached)
            {
                this.load(cx);
            }
        });
        Self {
            _navigation: navigation,
            _loader_observation: loader_observation,
            active: active(&core, cx),
            loader,
            stories: ScrollHandle::new(),
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loader.update(cx, NewsLoader::load);
    }

    /// What the tab shows below the strip: the feed, or why there is none.
    fn body(&self, measures: Measures, cx: &mut Context<Self>) -> AnyElement {
        let colors = tokens(cx).clone();
        let feed = match &self.loader.read(cx).state {
            State::Ready(feed) => feed,
            State::Loading {
                previous: Some(feed),
            } => feed,
            State::Idle | State::Loading { previous: None } => {
                return quiet_line("news-loading", t("embed.loading"), &colors);
            }
            State::Failed => {
                let retry = crate::controls::button("news-retry")
                    .small()
                    .label(t("common.retry"))
                    .on_click(cx.listener(|this, _, _, cx| this.load(cx)));
                return notice("news-failed", t("news.failed"), Some(retry));
            }
        };
        if feed.posts.is_empty() {
            return notice("news-empty", t("news.empty"), None);
        }
        div()
            .flex()
            .flex_col()
            .child(page::page(feed, measures, &self.stories))
            .into_any_element()
    }
}

impl Render for NewsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.loader.read(cx).state, State::Idle) {
            self.load(cx);
        }
        let colors = tokens(cx).clone();
        let loading = matches!(self.loader.read(cx).state, State::Loading { .. });
        let workspace = (f32::from(window.viewport_size().width)
            - crate::shell::rail_width(window, cx))
        .max(200.);
        let measures = Measures::at(workspace);
        let reload = crate::controls::button("news-reload")
            .h(px(32.))
            .icon(icon("refresh").size(px(14.)))
            .label(t("embed.reload"))
            .tooltip(t("embed.reloadTitle"))
            .loading(loading)
            .disabled(loading)
            .on_click(cx.listener(|this, _, _, cx| this.load(cx)));
        div()
            .id("news")
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(toolbar(
                NEWS_HUB_URL,
                stored_since(&self.loader.read(cx).state).map(stored_note),
                Some(reload.into_any_element()),
                &colors,
            ))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(page::background(size(
                        px(workspace),
                        window.viewport_size().height,
                    )))
                    .child(
                        div()
                            .id("news-feed")
                            .role(Role::Main)
                            .aria_label(t("news.frameTitle"))
                            .size_full()
                            .overflow_y_scrollbar()
                            .child(
                                div()
                                    .px(px(measures.margin))
                                    .pt(px(50.))
                                    .pb(px(30.))
                                    .child(self.body(measures, cx)),
                            ),
                    ),
            )
    }
}

/// A single quiet line in the middle of the feed, such as "Loading…".
fn quiet_line(id: &'static str, text: String, colors: &Tokens) -> AnyElement {
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(text.clone())
        .pb(colors.space(4))
        .flex()
        .justify_center()
        .text_size(px(13.))
        .text_color(rgb(page::COPY))
        .child(text)
        .into_any_element()
}

/// Why there are no stories, as the web client's `StatusNotice`, with an
/// optional action.
fn notice(id: &'static str, text: String, action: Option<Button>) -> AnyElement {
    crate::notice::StatusNotice::new(id, crate::notice::Tone::Info, text)
        .actions(action)
        .into_any_element()
}

/// When the stories on screen were fetched, once a refresh has failed and
/// they are what stays. Not while one is still running: that is every
/// start, and the line would come and go with it.
fn stored_since(state: &State) -> Option<std::time::SystemTime> {
    match state {
        State::Ready(feed) if feed.cached => Some(feed.updated),
        _ => None,
    }
}

fn stored_note(since: std::time::SystemTime) -> String {
    let seconds = since
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    crate::i18n::t_args(
        "cache.stored",
        &[("date", &crate::datetime::short_date_time(seconds as i64))],
    )
}

/// The web embed's strip: the page's origin at the start, the way out at the
/// end (after `extra`, such as Reload), a hairline under both. `note` says the
/// page is not current; it stands in the strip, whose height is fixed, so it
/// never moves the page.
fn toolbar(
    url: &'static str,
    note: Option<String>,
    extra: Option<AnyElement>,
    colors: &Tokens,
) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .gap(colors.space(3))
        .px(px(10.))
        .py(px(6.))
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(11.))
                .line_height(relative(1.45))
                .text_color(colors.muted)
                .child(host(url).to_string()),
        )
        .children(note.map(|note| {
            div()
                .id("news-cached")
                .role(Role::Status)
                .aria_label(note.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(11.))
                .line_height(relative(1.45))
                .text_color(colors.muted)
                .child(note)
        }))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(colors.space(2))
                .children(extra)
                .child(
                    crate::controls::button("external-page-open")
                        .h(px(32.))
                        .icon(icon("external").size(px(14.)))
                        .label(t("embed.openExternal"))
                        .tooltip(t("embed.openExternalTitle"))
                        .on_click(move |_, _, cx| cx.open_url(url)),
                ),
        )
}

/// The host of an `https://` address, shown as the page's source.
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '#', '?']).next().unwrap_or(rest)
}

#[cfg(test)]
mod tests {
    use super::feed::{Feed, Post};
    use super::{host, stored_since, State};

    fn feed(cached: bool) -> Feed {
        Feed {
            updated: std::time::UNIX_EPOCH,
            cached,
            posts: vec![Post {
                title: "Cup".into(),
                text: String::new(),
                link: None,
                picture: None,
            }],
            invitations: Vec::new(),
        }
    }

    #[test]
    fn stored_stories_are_marked_only_after_a_failed_refresh() {
        // Every start: the stored stories stand in, then the new ones arrive.
        // Neither step may add or take away a line.
        assert!(stored_since(&State::Loading {
            previous: Some(feed(true)),
        })
        .is_none());
        assert!(stored_since(&State::Ready(feed(false))).is_none());
        // The refresh failed and the stored ones stay.
        assert!(stored_since(&State::Ready(feed(true))).is_some());
    }

    #[test]
    fn host_is_the_address_without_scheme_or_path() {
        assert_eq!(
            host("https://www.faforever.com/newshub"),
            "www.faforever.com"
        );
        assert_eq!(
            host("https://unitdb.faforever.com/#/"),
            "unitdb.faforever.com"
        );
    }
}
