//! Requests to host tournaments, edit articles, or import Challonge events.

use faf_domain::state::tourney::{AccessKind, HostingStatus, TourneySite};
use gpui_kit::component::input::Textarea;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::Disableable;

use super::*;

const KINDS: [(AccessKind, &str, &str, &str); 3] = [
    (
        AccessKind::Host,
        "trophy",
        "tournaments.access.host",
        "tournaments.access.hostHint",
    ),
    (
        AccessKind::Editor,
        "book",
        "tournaments.access.editor",
        "tournaments.access.editorHint",
    ),
    (
        AccessKind::Importer,
        "download",
        "tournaments.access.importer",
        "tournaments.access.importerHint",
    ),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Available,
    Requested,
    Approved,
}

impl Status {
    fn from_flags(approved: bool, pending: bool) -> Self {
        if approved {
            Self::Approved
        } else if pending {
            Self::Requested
        } else {
            Self::Available
        }
    }

    fn key(self) -> Option<&'static str> {
        match self {
            Self::Available => None,
            Self::Requested => Some("tournaments.access.pending"),
            Self::Approved => Some("tournaments.access.approved"),
        }
    }
}

fn statuses(hosting: &HostingStatus, site: &TourneySite) -> [Status; 3] {
    [
        Status::from_flags(hosting.allowed, hosting.pending),
        Status::from_flags(
            site.account.editor || site.editor_access.allowed,
            site.editor_access.pending,
        ),
        Status::from_flags(
            site.account.importer || site.account.site_admin || site.importer_access.allowed,
            site.importer_access.pending,
        ),
    ]
}

pub(in crate::views::tournaments) fn access_button(
    core: &Entity<Core>,
    cx: &App,
) -> Option<Button> {
    let visible = core.read(cx).read(|state| {
        let tourney = &state.tourney;
        let [host, editor, importer] = statuses(&tourney.hosting, &tourney.site);
        tourney.hosting.logged_in
            && (host != Status::Approved || [editor, importer].contains(&Status::Available))
    });
    if !visible {
        return None;
    }
    let core = core.clone();
    Some(
        button("tournament-request-access", t("tournaments.access.request"))
            .raised()
            .on_click(move |_, window, cx| {
                for kind in [AccessKind::Editor, AccessKind::Importer] {
                    core.read(cx).dispatch(TourneyRead::LoadSite {
                        read: SiteRead::Access { kind },
                    });
                }
                let dialog = cx.new(|cx| AccessDialog::new(core.clone(), window, cx));
                window.open_dialog(cx, move |frame, window, cx| {
                    crate::controls::dialog_frame(frame, cx)
                        .title(t("tournaments.access.request"))
                        .centered()
                        .width((window.viewport_size().width - px(36.)).min(px(560.)))
                        .child(dialog.clone())
                });
            }),
    )
}

struct AccessDialog {
    core: Entity<Core>,
    chosen: Option<AccessKind>,
    message: Entity<TextareaState>,
    message_placeholder: String,
    _state: Subscription,
}

impl AccessDialog {
    fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.subscribe_in(&core, window, |_, _, event: &StateChanged, _, cx| {
            if event.touches(Slice::Tourney) {
                cx.notify();
            }
        });
        Self {
            core,
            chosen: None,
            message: area("", 3, window, cx),
            message_placeholder: String::new(),
            _state: state,
        }
    }
}

impl Render for AccessDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let (held, writing) = self.core.read(cx).read(|state| {
            let tourney = &state.tourney;
            (
                statuses(&tourney.hosting, &tourney.site),
                tourney.pending.is_some(),
            )
        });
        let available = KINDS
            .iter()
            .zip(held)
            .filter(|(_, status)| *status == Status::Available)
            .map(|((kind, _, _, _), _)| *kind)
            .collect::<Vec<_>>();
        let chosen = self
            .chosen
            .filter(|choice| available.contains(choice))
            .or_else(|| available.first().copied());
        if let Some(kind) = chosen {
            let placeholder = t(if kind == AccessKind::Host {
                "tournaments.host.placeholder"
            } else {
                "tournaments.access.messagePlaceholder"
            });
            if self.message_placeholder != placeholder {
                self.message_placeholder = placeholder.clone();
                self.message.update(cx, |input, cx| {
                    input.set_placeholder(placeholder, window, cx)
                });
            }
        }
        let choices = KINDS
            .into_iter()
            .zip(held)
            .enumerate()
            .map(|(index, ((kind, icon, label, hint), status))| {
                let active = chosen == Some(kind);
                let available = status == Status::Available;
                let label = t(label);
                panel(&colors)
                    .id(("tournament-access-option", index))
                    .flex_row()
                    .items_center()
                    .px(px(14.))
                    .py(colors.space(3))
                    .border_color(if active { colors.accent } else { colors.border })
                    .when(available, |row| {
                        row.bg(colors.surface_raised)
                            .cursor_pointer()
                            .hover(|row| {
                                row.border_color(if active {
                                    colors.accent
                                } else {
                                    colors.border_strong
                                })
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.chosen = Some(kind);
                                cx.notify();
                            }))
                    })
                    .when(active, |row| row.bg(colors.surface_hover))
                    .child(
                        div()
                            .relative()
                            .w(px(16.))
                            .flex_none()
                            .when(available, |cell| {
                                cell.child(
                                    Radio::new(("tournament-access-kind", index))
                                        .checked(active)
                                        .cursor_pointer()
                                        .accessibility_label(label.clone())
                                        .on_change(cx.listener(move |this, _, _, cx| {
                                            this.chosen = Some(kind);
                                            cx.notify();
                                        })),
                                )
                                // The web draws a ring around a dot, the kit a tick.
                                .when(active, |cell| {
                                    cell.child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .size(px(16.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded_full()
                                            .border_2()
                                            .border_color(colors.accent)
                                            .bg(colors.surface)
                                            .child(
                                                div().size(px(8.)).rounded_full().bg(colors.accent),
                                            ),
                                    )
                                })
                            }),
                    )
                    .child(
                        div()
                            .size(px(34.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(colors.surface_hover)
                            .rounded(colors.radius("md"))
                            .text_color(if active { colors.text } else { colors.muted })
                            .child(crate::theme::icon(icon).size(px(18.))),
                    )
                    .child(
                        column(&colors)
                            .flex_1()
                            .gap(px(2.))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(13.))
                                    .text_color(if available { colors.text } else { colors.muted })
                                    .child(label),
                            )
                            .child(muted(t(hint), &colors).text_size(px(12.))),
                    )
                    .children(status.key().map(|key| {
                        let (tone, text) = if status == Status::Approved {
                            (colors.ok, "ok-text")
                        } else {
                            (colors.warn, "warn-text")
                        };
                        badge(t(key), &colors)
                            .flex()
                            .flex_row_reverse()
                            .items_center()
                            .gap(px(4.))
                            .px(px(7.))
                            .py(px(2.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(status == Status::Approved, |badge| {
                                badge.child(
                                    crate::theme::icon("check")
                                        .size(px(12.))
                                        .text_color(colors.color(text)),
                                )
                            })
                            .bg(tone.opacity(0.12))
                            .border_1()
                            .border_color(tone.opacity(0.35))
                            .rounded(colors.radius("sm"))
                            .text_size(px(11.))
                            .text_color(colors.color(text))
                    }))
            })
            .collect::<Vec<_>>();
        column(&colors)
            .gap(colors.space(4))
            .pt(colors.space(2))
            .child(muted(t("tournaments.access.intro"), &colors))
            .child(
                column(&colors)
                    .id("tournament-access-choices")
                    .role(Role::RadioGroup)
                    .aria_label(t("tournaments.access.request"))
                    .gap(colors.space(2))
                    .children(choices),
            )
            .when(chosen.is_some(), |column| {
                column.child(field(
                    t("tournaments.access.message"),
                    Textarea::new(&self.message)
                        .bg(colors.surface_raised)
                        .border_color(colors.border_strong)
                        .aria_label(t("tournaments.access.message")),
                    &colors,
                ))
            })
            .child(
                actions(&colors)
                    .justify_end()
                    .child(
                        button(
                            "tournament-access-close",
                            t(if chosen.is_some() {
                                "common.cancel"
                            } else {
                                "common.close"
                            }),
                        )
                        .raised()
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .when_some(chosen, |row, kind| {
                        row.child(
                            button("tournament-access-send", t("tournaments.host.send"))
                                .primary()
                                .disabled(writing)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let message =
                                        this.message.read(cx).value().chars().take(300).collect();
                                    site_write(
                                        &this.core,
                                        SiteWrite::RequestAccess { kind, message },
                                        cx,
                                    );
                                    window.close_dialog(cx);
                                })),
                        )
                    }),
            )
    }
}
