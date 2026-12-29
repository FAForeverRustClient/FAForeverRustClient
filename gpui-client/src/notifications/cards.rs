//! In-client notification card (shared by bell history and timed toasts) and
//! error recovery actions.
//!
//! Ports `ui/src/features/notifications/NotificationCard.tsx`,
//! `ui/src/features/notifications/NotificationRecovery.tsx`, and
//! `ui/src/features/notifications/notifications.css`.

use std::rc::Rc;

use faf_domain::state::{ClientNotification, NotificationAction};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args};
use crate::theme::{icon, Tokens};

use super::presentation::{
    action_label, is_twitch_url, mute_label, notification_tone, NotificationArtwork,
    NotificationTone,
};
use super::text::{
    format_notification_time, labels_stand_alone, notification_body, notification_body_detail,
    notification_title, parse_body_segments, BodySegment,
};

/// Options controlling how [`render_notification_card`] renders one entry.
pub struct CardRenderOptions {
    pub history: bool,
    pub show_unread_dot: bool,
    pub dimmed_read: bool,
    pub use_24_hour_time: bool,
    pub copied_details: bool,
    pub recovery_preview_only: bool,
}

pub type WindowAction = Rc<dyn Fn(&mut Window, &mut App)>;
pub type HoverAction = Rc<dyn Fn(bool, &mut App)>;
pub type AppAction = Rc<dyn Fn(&mut App)>;

/// Callbacks for one in-client notification card.
pub struct CardHandlers {
    pub on_activate: WindowAction,
    pub on_dismiss: WindowAction,
    /// Switch the event off, for a card whose action offers it.
    pub on_mute: AppAction,
    pub on_hover: Option<HoverAction>,
    pub on_copy_details: Option<AppAction>,
    pub on_open_logs: Option<AppAction>,
}

/// Render a notification entry as either a history row inside the bell panel
/// or a floating timed toast card.
pub fn render_notification_card(
    id: impl Into<ElementId>,
    item: &ClientNotification,
    artwork: Option<&NotificationArtwork>,
    opts: &CardRenderOptions,
    handlers: CardHandlers,
    colors: &Tokens,
) -> Stateful<Div> {
    let heading = notification_title(item);
    let body_text = notification_body(item);
    let body_detail = notification_body_detail(item);
    let tone = notification_tone(item);
    let has_action = item.action.is_some();
    let art_source = artwork.and_then(NotificationArtwork::image_source);

    let dot_color = match tone {
        NotificationTone::Server => colors.ok,
        NotificationTone::Warning => colors.warn,
        NotificationTone::Error => colors.error,
        NotificationTone::Default => colors.accent,
    };

    let id: ElementId = id.into();
    let hover_group = SharedString::from(format!("{id:?}-hover"));
    let content_id = SharedString::from(format!("{id:?}-content"));
    let body_id = SharedString::from(format!("{id:?}-body"));
    let dismiss_id = SharedString::from(format!("{id:?}-dismiss"));
    let mute_id = SharedString::from(format!("{id:?}-mute"));
    let open_logs_id = SharedString::from(format!("{id:?}-logs"));
    let copy_id = SharedString::from(format!("{id:?}-copy"));

    let on_activate = handlers.on_activate.clone();
    let on_dismiss = handlers.on_dismiss.clone();

    let body_el = div()
        .id(body_id)
        .min_w_0()
        .when_some(body_detail, |d, detail| {
            d.tooltip(move |window, cx| Tooltip::new(detail.clone()).build(window, cx))
        })
        .child(render_formatted_body(
            &body_text,
            labels_stand_alone(item.kind),
            colors,
        ));

    let mut text_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .when(art_source.is_some(), |d| d.justify_center().min_h(px(40.)))
        .child(
            div()
                .min_w_0()
                .text_size(px(13.))
                .line_height(relative(1.3))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(heading.clone()),
        )
        .child(body_el);

    if opts.history {
        let time_str = format_notification_time(&item.created_at, opts.use_24_hour_time);
        if !time_str.is_empty() {
            text_col = text_col.child(
                div()
                    .mt(px(2.))
                    .text_size(px(11.))
                    .line_height(relative(1.3))
                    .text_color(colors.subtle)
                    .child(time_str),
            );
        }
    }

    let action_chip = render_action_chip(item.action.as_ref(), colors);

    let content_row = div()
        .id(content_id)
        .when(has_action, |d| {
            d.role(Role::Button)
                .aria_label(
                    action_label(item.action.as_ref())
                        .map(|label| format!("{label} {heading}"))
                        .unwrap_or_else(|| heading.clone()),
                )
                .cursor_pointer()
                .on_click(move |_, window, cx| on_activate(window, cx))
        })
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(10.))
        .py(px(12.))
        .pl(px(24.))
        .pr(if opts.history {
            px(0.)
        } else {
            colors.space(2)
        })
        .when_some(art_source, |row, source| {
            row.child(
                crate::http::pictures::img(source)
                    .flex_none()
                    .w(px(40.))
                    .max_h(px(40.))
                    .object_fit(ObjectFit::Cover)
                    .with_fallback(|| div().into_any_element()),
            )
        })
        .child(text_col)
        .when_some(action_chip, |row, chip| row.child(chip));

    let dismiss_btn = div()
        .flex_none()
        .when(opts.history, |d| d.self_center().pr(px(8.)))
        .when(!opts.history, |d| d.self_start().mt(px(6.)).mr(px(8.)))
        .child(
            base::Button::new(dismiss_id)
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(colors.radius("sm"))
                .text_color(if opts.history {
                    colors.subtle
                } else {
                    colors.muted
                })
                .cursor_pointer()
                .when(opts.history, |button| {
                    button
                        .opacity(0.)
                        .group_hover(hover_group.clone(), |style| style.opacity(1.))
                        .focus_visible(|style| {
                            style.opacity(1.).border_2().border_color(colors.accent)
                        })
                        .hover(|style| style.bg(colors.surface_raised).text_color(colors.text))
                })
                .when(!opts.history, |button| {
                    button
                        .opacity(0.75)
                        .group_hover(hover_group.clone(), |style| style.opacity(1.))
                })
                .accessibility_label(t_args("notifications.dismiss", &[("title", &heading)]))
                .child(icon("close").size(px(if opts.history { 14. } else { 18. })))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    on_dismiss(window, cx);
                }),
        );

    let entry_row = div()
        .relative()
        .flex()
        .items_center()
        .min_w_0()
        .w_full()
        .when(opts.show_unread_dot, |row| {
            row.child(
                div()
                    .absolute()
                    .left(px(10.))
                    .w(px(6.))
                    .h(px(6.))
                    .rounded(px(999.))
                    .bg(dot_color),
            )
        })
        .child(content_row)
        .child(dismiss_btn);

    let recovery =
        (opts.history && item.kind == faf_domain::state::NotificationKind::Error).then(|| {
            let open_cb = handlers.on_open_logs;
            let copy_cb = handlers.on_copy_details;
            let preview_activate = handlers.on_activate.clone();
            let preview_activate_2 = handlers.on_activate;
            let preview_only = opts.recovery_preview_only;
            let recovery_button = |id, label: String| {
                crate::controls::button(id)
                    .ghost()
                    .h(px(32.))
                    .px(colors.space(3))
                    .border_1()
                    .border_color(colors.border)
                    .accessibility_label(label.clone())
                    .child(
                        div()
                            .text_size(colors.font_size)
                            .font_weight(FontWeight::MEDIUM)
                            .child(label),
                    )
            };
            div()
                .flex()
                .flex_wrap()
                .gap(colors.space(2))
                .pl(px(24.))
                .pr(px(14.))
                .pb(px(12.))
                .child(
                    recovery_button(open_logs_id, t("notifications.openLogs")).on_click(
                        move |_, window, cx| {
                            cx.stop_propagation();
                            if preview_only {
                                preview_activate(window, cx);
                            } else if let Some(ref cb) = open_cb {
                                cb(cx);
                            }
                        },
                    ),
                )
                .child(
                    recovery_button(
                        copy_id,
                        t(if opts.copied_details {
                            "notifications.copiedDetails"
                        } else {
                            "notifications.copyDetails"
                        }),
                    )
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        if preview_only {
                            preview_activate_2(window, cx);
                        } else if let Some(ref cb) = copy_cb {
                            cb(cx);
                        }
                    }),
                )
        });

    let mut card = div()
        .id(id)
        .group(hover_group)
        .flex()
        .flex_col()
        .min_w_0()
        .w_full()
        .hover(|d| d.bg(colors.surface_hover).opacity(1.));

    if opts.history {
        card = card.when(opts.dimmed_read, |d| d.opacity(0.72));
    } else {
        card = card
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border_strong)
            .rounded(colors.radius("lg"))
            .overflow_hidden()
            .shadow(colors.popover_shadow());
    }

    if let Some(on_hover) = handlers.on_hover {
        card = card.on_hover(move |hovered, _, cx| on_hover(*hovered, cx));
    }

    // The way out of an event, on its card: plain text under the action, so it
    // does not compete with what the card offers.
    let on_mute = handlers.on_mute;
    let mute = mute_label(item.action.as_ref()).map(|label| {
        div().flex().justify_end().pr(px(40.)).pb(px(8.)).child(
            base::Button::new(mute_id)
                .accessibility_label(label.clone())
                .px(px(6.))
                .py(px(2.))
                .rounded(colors.radius("sm"))
                .text_size(px(11.))
                .text_color(colors.subtle)
                .cursor_pointer()
                .hover(|button| button.text_color(colors.text))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    on_mute(cx);
                })
                .child(label),
        )
    });

    card.child(entry_row)
        .children(mute)
        .when_some(recovery, |c, rec| c.child(rec))
}

fn render_action_chip(action: Option<&NotificationAction>, colors: &Tokens) -> Option<Div> {
    if let Some(NotificationAction::OpenStream { url }) = action {
        if is_twitch_url(url) {
            return Some(
                div()
                    .flex_none()
                    .self_center()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .min_h(px(28.))
                    .px(px(9.))
                    .py(px(5.))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border_strong)
                    .rounded(colors.radius("sm"))
                    .text_size(px(12.))
                    .line_height(relative(1.25))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.text)
                    .child(icon("twitch").size(px(14.)))
                    .child("Twitch"),
            );
        }
    }
    let label = action_label(action)?;
    Some(
        div()
            .flex_none()
            .self_center()
            .flex()
            .items_center()
            .justify_center()
            .min_h(px(28.))
            .max_w(px(128.))
            .px(px(9.))
            .py(px(5.))
            .bg(colors.surface_raised)
            .border_1()
            .border_color(colors.border_strong)
            .rounded(colors.radius("sm"))
            .text_size(px(12.))
            .line_height(relative(1.25))
            .font_weight(FontWeight::MEDIUM)
            .text_center()
            .text_color(colors.text)
            .child(label),
    )
}

fn render_formatted_body(body: &str, labels_stand_alone: bool, colors: &Tokens) -> AnyElement {
    let segments = parse_body_segments(body, labels_stand_alone);
    let has_link = segments
        .iter()
        .any(|seg| matches!(seg, BodySegment::Link { .. }));
    if !has_link {
        let plain: String = segments
            .into_iter()
            .map(|seg| match seg {
                BodySegment::Text(s) => s,
                BodySegment::Link { label, .. } => label,
            })
            .collect();
        return div()
            .min_w_0()
            .text_size(px(12.))
            .line_height(relative(1.4))
            .text_color(colors.muted)
            .child(plain)
            .into_any_element();
    }
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .min_w_0()
        .text_size(px(12.))
        .line_height(relative(1.4))
        .text_color(colors.muted)
        .children(segments.into_iter().enumerate().map(|(ix, seg)| {
            match seg {
                BodySegment::Text(text) => div().child(text).into_any_element(),
                BodySegment::Link { label, url } => div()
                    .id(("notif-body-link", ix))
                    .role(Role::Link)
                    .aria_label(label.clone())
                    .text_color(colors.accent)
                    .underline()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cx.open_url(&url);
                    })
                    .child(label)
                    .into_any_element(),
            }
        }))
        .into_any_element()
}

/// Build the clipboard payload for [`NotificationRecovery`], deduplicating
/// identical title, formatted body, and raw body lines.
pub fn recovery_details_text(item: &ClientNotification) -> String {
    let mut lines: Vec<String> = Vec::new();
    for candidate in [
        notification_title(item),
        notification_body(item),
        item.body.clone(),
    ] {
        if !candidate.is_empty() && !lines.contains(&candidate) {
            lines.push(candidate);
        }
    }
    lines.join("\n")
}
