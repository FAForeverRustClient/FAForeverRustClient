//! One entry, opened one level down in place of its section
//! (`ResourceDetail.tsx`, `GuideReader.tsx`, `SeriesNav.tsx`): what it is,
//! the way in, its facts, a guide read natively, its series and what to read
//! next. Videos open on YouTube at their start time rather than embedded.

use std::sync::Arc;

use faf_domain::state::training::{related_resources, TrainingCommand, TrainingDocument};
use faf_domain::state::ReplayCommand;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::text::TextView;

use super::model::{self, GuideChunk, GuideSection, GuideSegment, Series};
use super::*;
use crate::theme::Tokens;

/// The reading measure, as the web client's reader sets it.
const MEASURE: f32 = 760.;
/// Minimum depth-1 sections before a contents list is shown (`ReadingLayout.tsx`).
const MIN_SECTIONS: usize = 3;

/// A guide prepared for the reader, kept while the same text is open.
pub(super) struct Reading {
    resource_id: String,
    markdown_len: usize,
    chunks: Vec<GuideChunk>,
    sections: Vec<GuideSection>,
    source: Option<String>,
}

/// What a guide's relative addresses are relative to.
#[derive(Clone, Default)]
struct Bases {
    page: Option<String>,
    document: Option<String>,
}

impl Bases {
    fn image(&self, address: &str) -> Option<String> {
        let relative = !address.starts_with('/') && !address.contains("://");
        if relative {
            if let Some(found) = model::resolve_address(address, self.document.as_deref()) {
                return Some(found);
            }
        }
        model::resolve_address(address, self.page.as_deref())
    }

    fn link(&self, address: &str) -> Option<String> {
        let path = address.split('#').next().unwrap_or(address);
        if path.to_ascii_lowercase().ends_with(".md")
            && !address.contains("://")
            && !address.starts_with('/')
        {
            if let Some(found) = model::resolve_address(address, self.document.as_deref()) {
                return Some(found);
            }
        }
        model::resolve_address(address, self.page.as_deref())
    }
}

fn no_image() -> ImageSource {
    ImageSource::from(Arc::new(Image::from_bytes(ImageFormat::Png, Vec::new())))
}

impl TrainingView {
    fn reading(&mut self, resource: &TrainingResource) -> Option<&Reading> {
        let document = &self.training.document;
        if document.resource_id != resource.id || document.status != TrainingStatus::Ready {
            return None;
        }
        let stale = self.reading.as_ref().is_none_or(|reading| {
            reading.resource_id != resource.id || reading.markdown_len != document.markdown.len()
        });
        if stale {
            let outline = model::guide_outline(&document.markdown);
            let (chunks, sections) = model::guide_chunks(&outline.body);
            self.section_tops.borrow_mut().clear();
            self.reading = Some(Reading {
                resource_id: resource.id.clone(),
                markdown_len: document.markdown.len(),
                chunks,
                sections,
                source: outline.source,
            });
        }
        self.reading.as_ref()
    }

    fn jump_to_section(&mut self, section_id: usize, cx: &mut Context<Self>) {
        let Some(target_y) = self.section_tops.borrow().get(&section_id).copied() else {
            return;
        };
        let content_top = self.guide_top.get();
        let offset_y = (content_top - target_y + px(12.)).min(px(0.));
        self.scroll.set_offset(point(px(0.), offset_y));
        cx.notify();
    }

    /// A link pressed in a guide: a vault replay plays in the client, another
    /// entry of the catalogue opens here, a video opens at its moment, and
    /// everything else opens in the browser.
    fn follow_link(&mut self, href: &str, bases: &Bases, cx: &mut Context<Self>) {
        let Some(address) = bases.link(href) else {
            return;
        };
        if let Some(uid) = model::replay_uid_from_link(&address) {
            self.send(ReplayCommand::WatchVault { uid }, cx);
            return;
        }
        let current = self.training.selected_id.clone();
        if let Some(target) = model::entry_for_link(&self.training.resources, &address) {
            if Some(&target.id) != current.as_ref() {
                self.send(
                    TrainingCommand::Select {
                        resource_id: Some(target.id.clone()),
                    },
                    cx,
                );
                return;
            }
        }
        let url = model::youtube_watch_url(&address).unwrap_or(address);
        Self::open_url(&url, cx);
    }

    pub(super) fn detail(
        &mut self,
        resource: &TrainingResource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let source = self
            .reading(resource)
            .and_then(|reading| reading.source.clone());
        let video = model::youtube_id(&resource.url).is_some();
        let outside = source
            .clone()
            .unwrap_or_else(|| model::rendered_page(&resource.url));
        let opens_outside = !resource.url.is_empty()
            && ((resource.kind == TrainingKind::Lesson && resource.tutorial_id.is_some())
                || video
                || !resource.readable);
        let series = self.series.of(&resource.id).cloned();

        let mut column = div()
            .flex()
            .flex_col()
            .gap(colors.space(4))
            .child(
                ui::pressable(
                    "training-detail-back",
                    t("training.detail.back"),
                    &colors,
                    self.dispatcher(TrainingCommand::Select { resource_id: None }),
                )
                .flex()
                .items_center()
                .gap(px(6.))
                .self_start()
                .px(colors.space(2))
                .py(px(4.))
                .text_size(px(13.))
                .text_color(colors.muted)
                .child(ui::icon("arrowLeft", 15.))
                .child(crate::i18n::label("training.detail.back")),
            )
            .child(self.detail_card(
                resource,
                opens_outside,
                &outside,
                source.is_some(),
                &colors,
                cx,
            ));

        if let Some(series) = series.as_ref().filter(|_| !video) {
            if series.head() == self.index_of(resource) {
                column = column.child(self.series_parts(series, &colors));
            } else {
                column = column.child(self.series_bar(series, resource, &colors));
            }
        }
        if video {
            if let Some(list) = model::playlist_id(&resource.url) {
                let episodes: Vec<&TrainingResource> = self
                    .training
                    .resources
                    .iter()
                    .filter(|other| {
                        model::playlist_id(&other.url).as_deref() == Some(list.as_str())
                    })
                    .collect();
                if episodes.len() > 1 {
                    column = column.child(self.episodes(&episodes, resource, &colors));
                }
            }
        }
        let has_run = self.sync_run_analysis(resource);
        if has_run {
            let prose = resource
                .readable
                .then(|| self.guide_body(resource, &outside, true, window, &colors, cx));
            column = column.child(self.render_run_analysis(resource, prose, window, &colors, cx));
        } else {
            if resource.readable {
                column =
                    column.child(self.guide_body(resource, &outside, false, window, &colors, cx));
            }
            if !resource.recording_url.is_empty() {
                if let Some(problem) = run_problem(&self.training.document, &resource.id) {
                    column = column.child(
                        div()
                            .id("training-run-problem")
                            .text_size(px(13.))
                            .text_color(colors.muted)
                            .child(problem),
                    );
                }
            }
        }
        if let Some(series) = series.as_ref().filter(|_| !video) {
            if series.head() != self.index_of(resource) {
                column = column.child(self.series_steps(series, resource, &colors));
            }
        }
        let related: Vec<&TrainingResource> = related_resources(&self.training.resources, resource)
            .into_iter()
            .filter(|other| {
                series.as_ref().is_none_or(|series| {
                    self.series
                        .of(&other.id)
                        .is_none_or(|theirs| theirs != series)
                })
            })
            .collect();
        if !related.is_empty() {
            let cards = related
                .iter()
                .map(|other| {
                    self.card("related", other, None, None, &colors)
                        .into_any_element()
                })
                .collect();
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(3))
                    .child(ui::section_head(t("training.detail.related"), &colors))
                    .child(Self::grid(self.columns_hint, cards, &colors)),
            );
        }
        div()
            .id("training-detail")
            .role(Role::Article)
            .aria_label(resource.title.clone())
            .child(column)
    }

    fn index_of(&self, resource: &TrainingResource) -> usize {
        self.training
            .resources
            .iter()
            .position(|other| other.id == resource.id)
            .unwrap_or(usize::MAX)
    }

    fn detail_card(
        &self,
        resource: &TrainingResource,
        opens_outside: bool,
        outside: &str,
        has_source: bool,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut facts: Vec<(String, String)> = Vec::new();
        if let Some(level) = resource.level {
            facts.push((t("training.detail.level"), t(model::level_key(level))));
        }
        let (min, max) = resource.band();
        if let Some(band) = model::band(min, max) {
            facts.push((t("training.detail.rating"), band_text(band)));
        }
        if !resource.game_modes.is_empty() {
            facts.push((t("training.detail.modes"), resource.game_modes.join(", ")));
        }
        if !resource.maps.is_empty() {
            facts.push((t("training.detail.maps"), resource.maps.join(", ")));
        }
        if !resource.factions.is_empty() {
            facts.push((
                t("training.detail.factions"),
                resource
                    .factions
                    .iter()
                    .map(|name| model::faction_key(name).map_or(name.clone(), t))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
        if let Some(minutes) = resource.duration_minutes {
            facts.push((
                t("training.detail.duration"),
                t_count("training.detail.minutes", i64::from(minutes)),
            ));
        }
        if !resource.topics.is_empty() {
            facts.push((
                t("training.detail.topics"),
                resource
                    .topics
                    .iter()
                    .map(|topic| t(&model::topic_key(*topic)))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }

        let primary = opens_outside.then(|| {
            let entry = resource.clone();
            ui::button("training-detail-open", t(model::action_key(resource)))
                .primary()
                .icon(ui::glyph("external"))
                .on_click(move |_, _, cx| Self::open_resource(&entry, cx))
        });
        let mut tools: Vec<AnyElement> =
            vec![
                ui::button("training-detail-review", t("training.detail.askForReview"))
                    .icon(ui::glyph("replays"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send(
                            TrainingCommand::OpenReview {
                                replay_uid: None,
                                local_path: None,
                            },
                            cx,
                        )
                    }))
                    .into_any_element(),
            ];
        if !opens_outside && !outside.is_empty() {
            let outside = outside.to_string();
            tools.push(
                ui::button(
                    "training-detail-outside",
                    t(if has_source {
                        "training.detail.original"
                    } else {
                        "training.detail.openInBrowser"
                    }),
                )
                .icon(ui::glyph("external"))
                .on_click(move |_, _, cx| Self::open_url(&outside, cx))
                .into_any_element(),
            );
        }
        let lesson = resource
            .lesson_package()
            .is_some()
            .then(|| self.lesson_launcher(resource, colors, cx));

        div()
            .flex()
            .flex_col()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(24.))
                    .gap_y(colors.space(4))
                    .px(px(28.))
                    .py(px(24.))
                    .children(cards::backdrop(resource, colors))
                    .child(div().relative().w(px(248.)).flex_none().child(cards::art(
                        "training-detail-art",
                        resource,
                        false,
                        None,
                        &self.clipped_art,
                        colors,
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(colors.space(2))
                            .flex_1()
                            .min_w(px(240.))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(colors.space(3))
                                    .text_size(px(12.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_color(colors.muted)
                                            .child(ui::icon(cards::kind_icon(resource.kind), 13.))
                                            .child(t(&model::kind_key(resource.kind))),
                                    )
                                    .when(!resource.approved_by.is_empty(), |eyebrow| {
                                        eyebrow.child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.))
                                                .text_color(colors.color("ok-text"))
                                                .child(ui::icon("check", 13.))
                                                .child(t_args(
                                                    "training.reviewedBy",
                                                    &[("login", &resource.approved_by)],
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .id("training-detail-title")
                                    .role(Role::Heading)
                                    .aria_level(2)
                                    .text_size(px(30.))
                                    .line_height(px(35.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(resource.title.clone()),
                            )
                            .when(!resource.summary.is_empty(), |head| {
                                head.child(
                                    div()
                                        .text_size(px(14.))
                                        .text_color(colors.muted)
                                        .child(resource.summary.clone()),
                                )
                            })
                            .when(!resource.author.is_empty(), |head| {
                                head.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(px(13.))
                                        .child(ui::icon("user", 14.))
                                        .child(resource.author.clone()),
                                )
                            })
                            .children(primary),
                    )
                    .children(lesson),
            )
            .when(!facts.is_empty(), |card| {
                card.child(
                    div()
                        .px(colors.space(1))
                        .py(colors.space(3))
                        .border_t_1()
                        .border_color(colors.border)
                        .child(ui::facts("training-detail-facts", facts, colors)),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .px(colors.space(4))
                    .py(colors.space(3))
                    .border_t_1()
                    .border_color(colors.border)
                    .children(tools),
            )
    }

    fn guide_body(
        &mut self,
        resource: &TrainingResource,
        outside: &str,
        in_run_prose: bool,
        window: &Window,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let document = &self.training.document;
        if document.resource_id == resource.id {
            if let TrainingStatus::Failed { reason } = &document.status {
                let outside = outside.to_string();
                return ui::state_line(
                    "training-guide-failed",
                    t_args("training.detail.guideFailed", &[("reason", reason)]),
                    colors,
                )
                .role(Role::Alert)
                .when(!outside.is_empty(), |line| {
                    line.child(
                        ui::button("training-guide-browser", t("training.detail.openInBrowser"))
                            .icon(ui::glyph("external"))
                            .on_click(move |_, _, cx| Self::open_url(&outside, cx)),
                    )
                })
                .into_any_element();
            }
        }
        let bases = Bases {
            page: self
                .reading(resource)
                .and_then(|reading| reading.source.clone()),
            document: Some(resource.url.clone()),
        };
        let Some(reading) = self.reading(resource) else {
            return div()
                .id("training-guide-loading")
                .role(Role::Status)
                .text_size(px(13.))
                .text_color(colors.muted)
                .child(crate::i18n::label("training.detail.guideLoading"))
                .into_any_element();
        };
        let chunks = reading.chunks.clone();
        let sections = reading.sections.clone();
        if chunks.is_empty() {
            return div().into_any_element();
        }
        let has_toc = sections.iter().filter(|s| s.depth == 1).count() >= MIN_SECTIONS;
        let side_toc =
            has_toc && !in_run_prose && Self::workspace_width(window, cx) + 56.0 >= 980.0;
        let view = cx.weak_entity();
        let section_tops = self.section_tops.clone();

        let jump_row = (has_toc && !side_toc).then(|| {
            div()
                .id("training-guide-jump")
                .role(Role::Navigation)
                .aria_label(crate::i18n::label("training.guide.contents"))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(colors.space(2))
                .pb(colors.space(2))
                .border_b_1()
                .border_color(colors.border)
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.subtle)
                        .child(t("training.guide.contents").to_uppercase()),
                )
                .children(sections.iter().filter(|s| s.depth == 1).map(|section| {
                    let id = section.id;
                    let text = section.text.clone();
                    ui::pressable(
                        ("training-guide-jump-item", id),
                        text.clone(),
                        colors,
                        self.action(cx, move |this, _, cx| this.jump_to_section(id, cx)),
                    )
                    .px(px(8.))
                    .py(px(3.))
                    .bg(colors.surface)
                    .border_color(colors.border)
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(text)
                }))
        });

        let article = div()
            .id("training-guide")
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .flex_1()
            .min_w_0()
            .max_w(px(MEASURE))
            .text_size(px(15.))
            .line_height(rems(1.6))
            .children(jump_row)
            .children(chunks.into_iter().enumerate().map(|(index, chunk)| {
                let body = match chunk.segment {
                    GuideSegment::Markdown(text) => {
                        let (links, images) = (bases.clone(), bases.clone());
                        let view = view.clone();
                        TextView::markdown(("training-guide-text", index), text)
                            .selectable(true)
                            .on_link_click(move |href, _, _, cx| {
                                let href = href.to_string();
                                let links = links.clone();
                                let _ =
                                    view.update(cx, |this, cx| this.follow_link(&href, &links, cx));
                            })
                            .image_source(move |uri| match images.image(uri.as_ref()) {
                                Some(url) => ImageSource::from(url),
                                None => no_image(),
                            })
                            .into_any_element()
                    }
                    GuideSegment::Video { href, label } => {
                        video_line(index, &href, &label, colors).into_any_element()
                    }
                };
                match chunk.section {
                    Some(section_id) => {
                        let tops = section_tops.clone();
                        let probe = canvas(
                            move |bounds, _, _| {
                                tops.borrow_mut().insert(section_id, bounds.origin.y);
                            },
                            |_, _, _, _| {},
                        )
                        .h(px(0.))
                        .w_full();
                        div()
                            .flex()
                            .flex_col()
                            .child(probe)
                            .child(body)
                            .into_any_element()
                    }
                    None => body,
                }
            }));

        if !side_toc {
            return article.into_any_element();
        }

        let toc = div()
            .id("training-guide-toc")
            .role(Role::Navigation)
            .aria_label(crate::i18n::label("training.guide.contents"))
            .flex_none()
            .w(px(220.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .pl(colors.space(3))
            .border_l_1()
            .border_color(colors.border)
            .child(
                div()
                    .pb(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.subtle)
                    .child(t("training.guide.contents").to_uppercase()),
            )
            .children(sections.iter().map(|section| {
                let id = section.id;
                let text = section.text.clone();
                let is_part = section.depth > 1;
                ui::pressable(
                    ("training-guide-toc-item", id),
                    text.clone(),
                    colors,
                    self.action(cx, move |this, _, cx| this.jump_to_section(id, cx)),
                )
                .px(px(8.))
                .when(is_part, |el| el.pl(px(18.)))
                .py(px(4.))
                .text_size(px(12.))
                .text_color(if is_part { colors.subtle } else { colors.muted })
                .truncate()
                .child(text)
            }));

        div()
            .flex()
            .items_start()
            .gap(colors.space(4))
            .child(article)
            .child(toc)
            .into_any_element()
    }

    fn series_parts(&self, series: &Series, colors: &Tokens) -> impl IntoElement {
        div()
            .id("training-series-parts")
            .role(Role::List)
            .aria_label(series.title.clone())
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .max_w(px(MEASURE))
            .child(ui::section_head(t("training.series.contents"), colors))
            .children(
                series
                    .parts
                    .iter()
                    .skip(1)
                    .enumerate()
                    .map(|(index, &part)| {
                        let part = &self.training.resources[part];
                        let number = (index + 1).to_string();
                        let title = model::chapter_title(series, &part.title);
                        ui::pressable(
                            SharedString::from(format!("training-series-part-{}", part.id)),
                            format!(
                                "{}, {title}",
                                t_args("training.series.part", &[("number", &number)])
                            ),
                            colors,
                            self.select(part),
                        )
                        .flex()
                        .items_center()
                        .gap(colors.space(3))
                        .px(colors.space(3))
                        .py(colors.space(2))
                        .bg(colors.surface)
                        .border_color(colors.border)
                        .child(
                            div()
                                .w(px(24.))
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.muted)
                                .child(number.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div().text_size(px(11.)).text_color(colors.muted).child(
                                        t_args("training.series.part", &[("number", &number)]),
                                    ),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(title),
                                ),
                        )
                        .child(ui::icon("arrowRight", 15.))
                    }),
            )
    }

    fn neighbours(
        &self,
        series: &Series,
        resource: &TrainingResource,
    ) -> (usize, Option<usize>, Option<usize>) {
        let at = series
            .parts
            .iter()
            .position(|&part| self.training.resources[part].id == resource.id)
            .unwrap_or(0);
        let previous = (at > 1).then(|| series.parts[at - 1]);
        let next = (at + 1 < series.parts.len()).then(|| series.parts[at + 1]);
        (at, previous, next)
    }

    fn series_bar(
        &self,
        series: &Series,
        resource: &TrainingResource,
        colors: &Tokens,
    ) -> impl IntoElement {
        let (at, previous, next) = self.neighbours(series, resource);
        let count = (series.parts.len() - 1).to_string();
        let head = &self.training.resources[series.head()];
        let step = |id: &'static str, glyph: &'static str, key: &str, target: Option<usize>| {
            let label = t(key);
            match target {
                Some(target) => ui::pressable(
                    id,
                    format!(
                        "{label}: {}",
                        model::part_title(series, &self.training.resources[target].title)
                    ),
                    colors,
                    self.select(&self.training.resources[target]),
                )
                .p(px(6.))
                .child(ui::icon(glyph, 14.))
                .into_any_element(),
                None => div()
                    .p(px(6.))
                    .text_color(colors.subtle)
                    .child(ui::icon(glyph, 14.))
                    .into_any_element(),
            }
        };
        div()
            .id("training-series-bar")
            .role(Role::Navigation)
            .aria_label(series.title.clone())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(colors.space(3))
            .px(colors.space(3))
            .py(colors.space(2))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(colors.radius("md"))
            .child(
                ui::pressable(
                    "training-series-home",
                    format!("{}: {}", t("training.series.overview"), series.title),
                    colors,
                    self.select(head),
                )
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(6.))
                .py(px(2.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(ui::icon("grid", 14.))
                .child(series.title.clone()),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(t_args(
                        "training.series.partOf",
                        &[("number", &at.to_string()), ("count", &count)],
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap(px(3.))
                    .flex_1()
                    .children((1..series.parts.len()).map(|index| {
                        div()
                            .h(px(4.))
                            .w(px(16.))
                            .rounded(colors.radius("sm"))
                            .bg(if index <= at {
                                colors.accent
                            } else {
                                colors.border
                            })
                    })),
            )
            .child(step(
                "training-series-previous",
                "arrowLeft",
                "training.series.previous",
                previous,
            ))
            .child(step(
                "training-series-next",
                "arrowRight",
                "training.series.next",
                next,
            ))
    }

    fn series_steps(
        &self,
        series: &Series,
        resource: &TrainingResource,
        colors: &Tokens,
    ) -> impl IntoElement {
        let (_, previous, next) = self.neighbours(series, resource);
        let step = |id: &'static str, key: &str, target: usize, glyph: &'static str, end: bool| {
            let part = &self.training.resources[target];
            let title = model::part_title(series, &part.title);
            ui::pressable(
                id,
                format!("{}: {title}", t(key)),
                colors,
                self.select(part),
            )
            .flex()
            .flex_col()
            .when(end, |step| step.items_end())
            .gap(px(2.))
            .p(colors.space(3))
            .bg(colors.surface)
            .border_color(colors.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .child(ui::icon(glyph, 13.))
                    .child(t(key)),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
        };
        div()
            .id("training-series-steps")
            .role(Role::Navigation)
            .aria_label(series.title.clone())
            .flex()
            .justify_between()
            .gap(colors.space(3))
            .max_w(px(MEASURE))
            .child(match previous {
                Some(target) => step(
                    "training-step-previous",
                    "training.series.previous",
                    target,
                    "arrowLeft",
                    false,
                )
                .into_any_element(),
                None => div().into_any_element(),
            })
            .children(next.map(|target| {
                step(
                    "training-step-next",
                    "training.series.next",
                    target,
                    "arrowRight",
                    true,
                )
            }))
    }

    fn episodes(
        &self,
        episodes: &[&TrainingResource],
        resource: &TrainingResource,
        colors: &Tokens,
    ) -> impl IntoElement {
        div()
            .id("training-episodes")
            .role(Role::List)
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_w(px(MEASURE))
            .children(episodes.iter().enumerate().map(|(index, episode)| {
                let current = episode.id == resource.id;
                ui::pressable(
                    SharedString::from(format!("training-episode-{}", episode.id)),
                    episode.title.clone(),
                    colors,
                    self.select(episode),
                )
                .aria_selected(current)
                .flex()
                .items_center()
                .gap(colors.space(3))
                .px(colors.space(3))
                .py(colors.space(2))
                .when(current, |row| row.bg(colors.surface_raised))
                .child(
                    div()
                        .w(px(20.))
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child((index + 1).to_string()),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(if current { colors.text } else { colors.muted })
                        .child(episode.title.clone()),
                )
            }))
    }
}

fn band_text(band: model::Band) -> String {
    match band {
        model::Band::UpTo(max) => t_args("training.band.upTo", &[("max", &max.to_string())]),
        model::Band::From(min) => t_args("training.band.from", &[("min", &min.to_string())]),
        model::Band::Between(min, max) => t_args(
            "training.band.between",
            &[("min", &min.to_string()), ("max", &max.to_string())],
        ),
    }
}

/// Why the recorded run is not on screen, when an entry says it has one and
/// parsing failed or has not finished yet (`RunProblem` in `ResourceDetail.tsx`).
fn run_problem(document: &TrainingDocument, resource_id: &str) -> Option<String> {
    if document.resource_id != resource_id {
        return Some(t("training.run.loading"));
    }
    match &document.recording_status {
        TrainingStatus::Failed { reason } => {
            Some(t_args("training.run.failed", &[("reason", reason)]))
        }
        TrainingStatus::Ready => Some(t("training.run.unreadable")),
        _ => Some(t("training.run.loading")),
    }
}

/// A video a guide cites: its still, what the guide calls it, and where it
/// starts. Pressed, it opens on YouTube at that moment.
pub(super) fn video_line(index: usize, href: &str, label: &str, colors: &Tokens) -> Stateful<Div> {
    let start = model::video_start(href);
    let name = if label.is_empty() {
        t("training.guide.video")
    } else {
        label.to_string()
    };
    let when = if start > 0 {
        t_args(
            "training.guide.videoFrom",
            &[("time", &model::clock(start))],
        )
    } else {
        t("training.guide.videoWhole")
    };
    let watch = model::youtube_watch_url(href).unwrap_or_else(|| href.to_string());
    let still = model::video_thumbnail(href);
    ui::pressable(
        ("training-guide-video", index),
        format!("{name}, {when}, {}", t("training.guide.videoOnYouTube")),
        colors,
        std::rc::Rc::new(move |_, cx| TrainingView::open_url(&watch, cx)),
    )
    .flex()
    .items_center()
    .gap(colors.space(3))
    .p(colors.space(2))
    .bg(colors.surface)
    .border_color(colors.border)
    .child(
        div()
            .w(px(120.))
            .flex_none()
            .aspect_ratio(16. / 9.)
            .rounded(colors.radius("sm"))
            .overflow_hidden()
            .bg(colors.color("picture-backdrop"))
            .when_some(still, |frame, still| {
                frame.child(
                    crate::http::pictures::img(still)
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
            }),
    )
    .child(
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(name),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .child(when),
            ),
    )
    .child(
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(colors.muted)
            .child(crate::i18n::label("training.guide.videoOnYouTube"))
            .child(ui::icon("external", 13.)),
    )
}
