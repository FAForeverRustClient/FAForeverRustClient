use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use faf_domain::state::tourney::TourneyAdmin;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};

use super::form::{Dialog, Field};
use super::{actions, admin, card, muted, Manage};

pub(super) const MAX_BYTES: usize = 5 * 1024 * 1024;
pub(super) const MAX_IMAGES: usize = 10;

pub(super) struct Paste {
    pub request_id: u32,
    pub field: String,
    pub token: String,
    pub data_url: String,
}

pub(super) fn paste_token() -> (u32, String) {
    static NEXT_ID: AtomicU32 = AtomicU32::new(1);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    (id, format!("pending-image-{id}-end"))
}

#[derive(Default)]
pub(super) struct PasteQueue {
    in_flight: Option<Paste>,
    queued: VecDeque<Paste>,
}

impl PasteQueue {
    pub fn push(&mut self, picture: Paste) {
        self.queued.push_back(picture);
    }

    pub fn len(&self) -> usize {
        self.queued.len() + usize::from(self.in_flight.is_some())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn start(&mut self) -> Option<&Paste> {
        if self.in_flight.is_some() {
            return None;
        }
        self.in_flight = self.queued.pop_front();
        self.in_flight.as_ref()
    }

    pub fn finish(&mut self, request_id: u32) -> Option<Paste> {
        if self.in_flight.as_ref()?.request_id != request_id {
            return None;
        }
        self.in_flight.take()
    }
}

pub(super) fn render(panel: &Manage<'_>) -> Div {
    let event = panel.event;
    let colors = panel.colors;
    let core = panel.core.clone();
    let tournament_id = event.id.clone();
    let count = event.desc_images.len();
    card("tournaments.images.title", colors)
        .child(muted(
            t_args(
                "tournaments.images.hint",
                &[
                    ("count", &count.to_string()),
                    ("max", &MAX_IMAGES.to_string()),
                ],
            ),
            colors,
        ))
        .children(event.desc_images.iter().map(|file| {
            let path = format!("/desc-images/{file}");
            let used = [
                &event.description,
                &event.rewards,
                &event.sponsors,
                &event.lobby_options,
            ]
            .iter()
            .any(|text| text.contains(&path));
            let preview = super::super::shared::asset_url(&panel.state.asset_base, &path);
            actions(colors)
                .py(colors.space(2))
                .border_b_1()
                .border_color(colors.border)
                .id(SharedString::from(path.clone()))
                .child(
                    div()
                        .w(px(64.))
                        .h(px(44.))
                        .flex_none()
                        .rounded(colors.radius("sm"))
                        .overflow_hidden()
                        .bg(colors.bg)
                        .children(preview.map(|url| {
                            crate::http::pictures::img(url)
                                .size_full()
                                .object_fit(ObjectFit::Contain)
                        })),
                )
                .child(div().flex_1().min_w_0().truncate().child(file.clone()))
                .when(used, |row| {
                    row.child(muted(t("tournaments.images.inUse"), colors))
                })
                .child(panel.confirm(
                    "tournaments.images.remove",
                    t("tournaments.images.removeConfirm"),
                    panel.admin(TourneyAdmin::RemoveImage { file: file.clone() }),
                    true,
                ))
        }))
        .when(count >= MAX_IMAGES, |body| {
            body.child(muted(t("tournaments.images.full"), colors))
        })
        .when(count < MAX_IMAGES, |body| {
            body.child(actions(colors).child(panel.dialog_button(
                "tournaments.images.add",
                move || {
                    let id = tournament_id.clone();
                    Dialog::new(
                        &core,
                        "tournaments.images.title",
                        "tournaments.images.add",
                        vec![Field::image("picture", "tournaments.images.title")],
                        move |v| {
                            let data_url = v.text("picture");
                            (!data_url.is_empty()).then(|| {
                                admin(
                                    id.clone(),
                                    TourneyAdmin::AddImage {
                                        data_url: data_url.into(),
                                    },
                                )
                            })
                        },
                    )
                },
            )))
        })
}

pub(super) fn load(path: &Path) -> Result<(String, Arc<Image>), &'static str> {
    let unreadable = "tournaments.maps.imageUnreadable";
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| unreadable)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| unreadable)?;
    if bytes.len() > MAX_BYTES {
        return Err("tournaments.images.tooLarge");
    }
    let format = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ImageFormat::Png
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        ImageFormat::Jpeg
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        ImageFormat::Gif
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        ImageFormat::Webp
    } else if bytes.starts_with(b"BM") {
        ImageFormat::Bmp
    } else {
        return Err(unreadable);
    };
    let data = data_url(format, &bytes).ok_or(unreadable)?;
    let preview = Arc::new(Image::from_bytes(format, bytes));
    Ok((data, preview))
}

pub(super) fn data_url(format: ImageFormat, bytes: &[u8]) -> Option<String> {
    if bytes.is_empty()
        || bytes.len() > MAX_BYTES
        || !matches!(
            format,
            ImageFormat::Png
                | ImageFormat::Jpeg
                | ImageFormat::Gif
                | ImageFormat::Webp
                | ImageFormat::Bmp
        )
    {
        return None;
    }
    const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut url = format!("data:{};base64,", format.mime_type());
    url.reserve(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let first = group[0];
        let second = group.get(1).copied().unwrap_or_default();
        let third = group.get(2).copied().unwrap_or_default();
        let digit = |n| char::from(BASE64[usize::from(n)]);
        url.push(digit(first >> 2));
        url.push(digit((first & 3) << 4 | second >> 4));
        url.push(if group.len() > 1 {
            digit((second & 15) << 2 | third >> 6)
        } else {
            '='
        });
        url.push(if group.len() > 2 {
            digit(third & 63)
        } else {
            '='
        });
    }
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::{paste_token, Paste, PasteQueue};

    #[test]
    fn manage_pastes_run_in_order_and_ignore_late_answers() {
        let picture = |field: &str| {
            let (request_id, token) = paste_token();
            Paste {
                request_id,
                token,
                data_url: String::new(),
                field: field.into(),
            }
        };
        let mut queue = PasteQueue::default();
        let first = picture("description");
        let second = picture("sponsors");
        let (first_id, second_id) = (first.request_id, second.request_id);
        assert_ne!(first_id, second_id);
        queue.push(first);
        queue.push(second);
        assert_eq!(queue.start().unwrap().request_id, first_id);
        assert!(queue.start().is_none());
        assert!(queue.finish(second_id).is_none());
        assert_eq!(queue.finish(first_id).unwrap().field, "description");
        assert_eq!(queue.start().unwrap().request_id, second_id);
        assert!(queue.finish(first_id).is_none());
        assert_eq!(queue.finish(second_id).unwrap().field, "sponsors");
        assert!(queue.is_empty());
    }
}
