//! The picture an entry is recognised by, and the card the rail, the library
//! and the detail page's "read next" all draw (`TrainingCard.tsx`).

use std::rc::Rc;

use faf_domain::state::training::{TrainingKind, TrainingResource};

use super::model::{self, Series};
use super::*;
use crate::theme::Tokens;

/// The glyph a kind is recognised by before it is read.
pub(super) fn kind_icon(kind: TrainingKind) -> &'static str {
    match kind {
        TrainingKind::Lesson => "play",
        TrainingKind::Video => "eye",
        TrainingKind::Guide => "book",
        TrainingKind::BuildOrder => "list",
        TrainingKind::ReplayAnalysis => "replays",
        TrainingKind::Community => "users",
    }
}

/// An entry's picture in a 16:9 frame: the first candidate that loads, shown
/// whole on the raised plate as the web's `.training-art-image` (a square map
/// preview is not cropped), or a drawn cover in its kind's colour with its
/// title on it.
pub(super) fn art(
    id: impl Into<ElementId>,
    resource: &TrainingResource,
    kind_mark: bool,
    badge: Option<String>,
    clipped: &HashMap<String, String>,
    colors: &Tokens,
) -> Stateful<Div> {
    let candidates: Vec<String> = model::art_candidates(resource)
        .into_iter()
        .map(|url| clipped.get(&url).cloned().unwrap_or(url))
        .collect();
    let tint = colors.color(&model::kind_color_token(resource.kind));
    let cover: Rc<dyn Fn() -> AnyElement> =
        {
            let colors = colors.clone();
            let kind = resource.kind;
            let title = resource.title.clone();
            let author = resource.author.clone();
            Rc::new(move || {
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap(px(4.))
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(colors.radius("sm"))
                    // The light in the top right corner, which the web draws as a
                    // radial gradient; GPUI has linear ones only.
                    .child(div().absolute().inset_0().rounded(colors.radius("sm")).bg(
                        linear_gradient(
                            45.,
                            linear_color_stop(tint.opacity(0.), 0.5),
                            linear_color_stop(tint.opacity(0.36), 1.),
                        ),
                    ))
                    .border_1()
                    .border_color(crate::theme::color_mix(tint, 0.36, colors.border))
                    .bg(linear_gradient(
                        160.,
                        linear_color_stop(colors.surface_raised.blend(tint.opacity(0.24)), 0.),
                        linear_color_stop(colors.surface.blend(tint.opacity(0.08)), 1.),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .text_size(px(11.))
                            .font_weight(FontWeight(650.))
                            .text_color(colors.text.blend(tint.opacity(0.72)))
                            .child(ui::icon(kind_icon(kind), 13.))
                            .child(t(&model::kind_key(kind)).to_uppercase()),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.text)
                            .line_clamp(2)
                            .text_ellipsis()
                            .child(title.clone()),
                    )
                    .when(!author.is_empty(), |cover| {
                        cover.child(
                            div()
                                .text_size(px(11.))
                                .text_color(colors.muted)
                                .truncate()
                                .child(author.clone()),
                        )
                    })
                    .into_any_element()
            })
        };
    let picture = picture_chain(&candidates, cover.clone());
    div()
        .id(id)
        .relative()
        .w_full()
        .aspect_ratio(16. / 9.)
        .overflow_hidden()
        .rounded(colors.radius("md"))
        .bg(colors.surface_raised)
        .child(picture)
        .when_some(badge, |frame, badge| {
            frame.child(
                div()
                    .absolute()
                    .when(candidates.is_empty(), |chip| chip.top(px(8.)).right(px(8.)))
                    .when(!candidates.is_empty(), |chip| {
                        chip.left(px(5.)).bottom(px(5.))
                    })
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(colors.radius("sm"))
                    .bg(colors.surface.opacity(0.9))
                    .border_1()
                    .border_color(colors.border)
                    .text_size(px(11.))
                    .font_weight(FontWeight(650.))
                    .text_color(colors.text)
                    .child(ui::icon("list", 12.))
                    .child(badge),
            )
        })
        .when(kind_mark && !candidates.is_empty(), |frame| {
            frame.child(
                div()
                    .absolute()
                    .right(px(5.))
                    .bottom(px(5.))
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("sm"))
                    .bg(colors.surface)
                    .border_1()
                    .border_color(colors.border)
                    .text_color(colors.text)
                    .child(ui::icon(kind_icon(resource.kind), 12.)),
            )
        })
}

/// The entry's picture behind its detail's title, filling it to every edge and
/// darkened towards the text (`.training-detail-hero-backdrop`). Nothing for
/// an entry without a picture.
pub(super) fn backdrop(resource: &TrainingResource, colors: &Tokens) -> Option<Div> {
    fn cover(sources: &[String]) -> AnyElement {
        let Some((source, rest)) = sources.split_first() else {
            return Empty.into_any_element();
        };
        let rest = rest.to_vec();
        crate::http::pictures::img(source.clone())
            .size_full()
            .object_fit(ObjectFit::Cover)
            .with_fallback(move || cover(&rest))
            .into_any_element()
    }
    let candidates = model::art_candidates(resource);
    if candidates.is_empty() {
        return None;
    }
    let surface = colors.surface;
    let wash = |from: f32, to: f32| {
        linear_gradient(
            90.,
            linear_color_stop(surface.opacity(from), 0.),
            linear_color_stop(surface.opacity(to), 1.),
        )
    };
    let half = || div().absolute().top_0().bottom_0();
    Some(
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(0.55)
                    .child(cover(&candidates)),
            )
            .child(half().left_0().w(relative(0.45)).bg(wash(0.94, 0.82)))
            .child(half().left(relative(0.45)).right_0().bg(wash(0.82, 0.45)))
            .child(div().absolute().inset_0().bg(linear_gradient(
                0.,
                linear_color_stop(surface.opacity(0.6), 0.),
                linear_color_stop(surface.opacity(0.), 0.55),
            ))),
    )
}

fn picture_chain(sources: &[String], cover: Rc<dyn Fn() -> AnyElement>) -> AnyElement {
    let Some((source, rest)) = sources.split_first() else {
        return cover();
    };
    let rest = rest.to_vec();
    let loading = cover.clone();
    // The picture takes the tile's proportions rather than its own, or a square
    // map would be as tall as the tile is wide and lose its lower half. Beside
    // it its blurred copy fills the tile.
    div()
        .absolute()
        .inset_0()
        .child(crate::http::pictures::backdrop(source.clone()).opacity(0.55))
        .child(
            crate::http::pictures::img(source.clone())
                .size_full()
                .aspect_ratio(16. / 9.)
                .object_fit(ObjectFit::Contain)
                .with_loading(move || loading())
                .with_fallback(move || picture_chain(&rest, cover.clone())),
        )
        .into_any_element()
}

impl TrainingView {
    /// One card: the picture, the title, a caption (the reason it is
    /// recommended, the summary or the author) and who vouched for it.
    pub(super) fn card(
        &self,
        scope: &str,
        resource: &TrainingResource,
        reason: Option<String>,
        series: Option<&Series>,
        colors: &Tokens,
    ) -> Stateful<Div> {
        let head = series
            .map(|series| &self.training.resources[series.head()])
            .unwrap_or(resource);
        let title = series.map_or(resource.title.clone(), |series| series.title.clone());
        let badge = series.map(|series| {
            t_count(
                if series.episodes {
                    "training.series.episodes"
                } else {
                    "training.series.parts"
                },
                series.parts.len() as i64,
            )
        });
        let has_reason = reason.is_some();
        let caption = reason
            .or_else(|| (!head.summary.is_empty()).then(|| head.summary.clone()))
            .or_else(|| (!head.author.is_empty()).then(|| head.author.clone()));
        let id = SharedString::from(format!("training-card-{scope}-{}", head.id));
        ui::pressable(id.clone(), title.clone(), colors, self.select(head))
            .flex()
            .flex_col()
            .gap(px(8.))
            .min_w_0()
            .p(px(8.))
            .child(art(
                SharedString::from(format!("{id}-art")),
                head,
                true,
                badge,
                &self.clipped_art,
                colors,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_clamp(2)
                            .text_ellipsis()
                            .child(title),
                    )
                    .when_some(caption, |copy, caption| {
                        copy.child(
                            div()
                                .text_size(px(12.))
                                .text_color(if has_reason {
                                    colors.accent
                                } else {
                                    colors.muted
                                })
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(caption),
                        )
                    })
                    .when(!resource.approved_by.is_empty(), |copy| {
                        copy.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(11.))
                                .text_color(colors.color("ok-text"))
                                .child(ui::icon("check", 11.))
                                .child(t_args(
                                    "training.reviewedBy",
                                    &[("login", &resource.approved_by)],
                                )),
                        )
                    }),
            )
    }

    /// A creator or a channel: a round face and a name, the way platforms
    /// show a person.
    pub(super) fn creator_tile(
        &self,
        scope: &str,
        resource: &TrainingResource,
        colors: &Tokens,
    ) -> Stateful<Div> {
        creator_tile_with_action(scope, resource, colors, self.select(resource))
    }

    /// The last card of a mode chapter: the channels that hold more of it
    /// (`ChannelsCard` in `TrainingCard.tsx`).
    pub(super) fn channels_card(
        &self,
        mode: &str,
        channels: &[usize],
        colors: &Tokens,
        on_open: ui::Press,
    ) -> Stateful<Div> {
        let faces: Vec<&TrainingResource> = channels
            .iter()
            .take(4)
            .map(|&index| &self.training.resources[index])
            .collect();
        let overflow = channels.len().saturating_sub(faces.len());
        // As the web's `.training-channels-face`: near a third of the tile
        // each. Five overlap a little more, so the row stays inside it.
        let overlap = if faces.len() + usize::from(overflow > 0) > 4 {
            FACE_WIDTH / 3.
        } else {
            FACE_WIDTH / 4.
        };
        let title = t_args("training.library.channels.title", &[("mode", mode)]);
        let subtitle = t_count("training.library.channels.count", channels.len() as i64);
        ui::pressable(
            SharedString::from(format!("training-channels-card-{}", mode.to_lowercase())),
            format!("{title}, {subtitle}"),
            colors,
            on_open,
        )
        .flex()
        .flex_col()
        .gap(px(8.))
        .min_w_0()
        .p(px(8.))
        .child(
            div()
                .w_full()
                .aspect_ratio(16. / 9.)
                .overflow_hidden()
                .rounded(colors.radius("md"))
                .bg(colors.surface_raised)
                .border_1()
                .border_color(colors.border)
                .flex()
                .flex_col()
                .justify_between()
                .px(px(12.))
                .py(px(10.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.subtle)
                        .child(t("training.library.channels.eyebrow").to_uppercase()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_1()
                        .children(faces.into_iter().enumerate().map(|(ix, channel)| {
                            channel_face(channel, colors)
                                .when(ix > 0, |face| face.ml(relative(-overlap)))
                        }))
                        .when(overflow > 0, |row| {
                            row.child(
                                face_frame()
                                    .ml(relative(-overlap))
                                    .bg(colors.surface)
                                    .border_2()
                                    .border_color(colors.surface_raised)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.muted)
                                    .child(format!("+{overflow}")),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_clamp(2)
                        .text_ellipsis()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.muted)
                        .child(subtitle),
                ),
        )
    }

    /// Cards in rows of `columns`, the way the web client's grid tracks lay
    /// them out.
    pub(super) fn grid(columns: usize, cells: Vec<AnyElement>, colors: &Tokens) -> Div {
        div()
            .grid()
            .grid_cols(columns.max(1) as u16)
            .gap(colors.space(3))
            .children(cells)
    }
}

pub(super) fn creator_tile_with_action(
    scope: &str,
    resource: &TrainingResource,
    colors: &Tokens,
    press: ui::Press,
) -> Stateful<Div> {
    let name = strip_platform(&resource.title);
    let platform = platform_of(&resource.url);
    let initial: String = name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    let tint = colors.color(&model::kind_color_token(resource.kind));
    let face = {
        let colors = colors.clone();
        let initial = initial.clone();
        move || {
            div()
                .size_full()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(tint.opacity(0.3))
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(initial.clone())
                .into_any_element()
        }
    };
    let picture = match model::https_url(&resource.image_url) {
        Some(url) => {
            let fallback = face.clone();
            crate::http::pictures::img(url)
                .size_full()
                .aspect_ratio(1.)
                .rounded_full()
                .object_fit(ObjectFit::Cover)
                .with_fallback(fallback)
                .into_any_element()
        }
        None => face(),
    };
    ui::pressable(
        SharedString::from(format!("training-creator-{scope}-{}", resource.id)),
        resource.title.clone(),
        colors,
        press,
    )
    .flex()
    .flex_col()
    .items_center()
    .gap(px(6.))
    .p(px(8.))
    .w(px(120.))
    .child(
        div()
            .size(px(88.))
            .rounded_full()
            .overflow_hidden()
            .child(picture),
    )
    .child(
        div()
            .w_full()
            .text_center()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .truncate()
            .child(name),
    )
    .when_some(platform, |tile, platform| {
        tile.child(
            div()
                .text_size(px(11.))
                .text_color(colors.muted)
                .child(platform),
        )
    })
}

/// A face's share of the channels card's width.
const FACE_WIDTH: f32 = 0.29;

fn face_frame() -> Div {
    div()
        .flex_none()
        .w(relative(FACE_WIDTH))
        .min_w(px(40.))
        .max_w(px(76.))
        .aspect_square()
        .rounded_full()
}

fn channel_face(channel: &TrainingResource, colors: &Tokens) -> Div {
    let name = strip_platform(&channel.title);
    let initial: String = name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    let tint = colors.color(&model::kind_color_token(channel.kind));
    let fallback = {
        let colors = colors.clone();
        let initial = initial.clone();
        move || {
            div()
                .size_full()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(tint.opacity(0.35))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(initial.clone())
                .into_any_element()
        }
    };
    let picture = match model::https_url(&channel.image_url) {
        Some(url) => {
            let fallback = fallback.clone();
            crate::http::pictures::img(url)
                .size_full()
                .aspect_ratio(1.)
                .rounded_full()
                .object_fit(ObjectFit::Cover)
                .with_fallback(fallback)
                .into_any_element()
        }
        None => fallback(),
    };
    face_frame()
        .overflow_hidden()
        .border_2()
        .border_color(colors.surface_raised)
        .bg(colors.surface)
        .child(picture)
}

fn strip_platform(title: &str) -> String {
    for suffix in [" on YouTube", " on Twitch", " on youtube", " on twitch"] {
        if let Some(name) = title.strip_suffix(suffix) {
            return name.trim().to_string();
        }
    }
    title.to_string()
}

fn platform_of(url: &str) -> Option<String> {
    let parsed = gpui_kit::http_client::Url::parse(url).ok()?;
    let host = parsed.host_str()?.trim_start_matches("www.").to_string();
    Some(if host.ends_with("youtube.com") || host == "youtu.be" {
        "YouTube".into()
    } else if host.ends_with("twitch.tv") {
        "Twitch".into()
    } else {
        host
    })
}
