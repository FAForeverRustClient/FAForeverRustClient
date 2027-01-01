//! The client update notice, the required-update gate and the What's new
//! popup, ported from `ui/src/features/updates/` (`UpdateNotice.tsx`,
//! `UpdateGate.tsx`, `WhatsNewDialog.tsx`).
//!
//! All three follow `AppState::client_update`. The only state of their own is
//! the release the player chose to go on without for this session (the gate's
//! "Continue without it for now", which the web client keeps in `AppShell`)
//! and whether the notice's panel is open.
//!
//! The notice sits at the foot of the rail, where the web client's sidebar
//! footer has it. The gate and What's new are modal dialogs: nothing the player
//! opens can come on top of them, which is what lets them close themselves
//! (the topmost dialog) when the state no longer wants them.

mod model;
mod whats_new;

use faf_domain::state::{ClientRelease, ClientUpdateCommand, ClientUpdateStatus, NavCommand, Tab};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable, Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens, Tokens};
use crate::views::leaderboard::format::plain_error;
use model::{
    format_size, gate_status_key, https_url, installer_restarts_client, notice_label_key, Model,
    WhatsNew,
};

/// The slices the three read.
const SLICES: [Slice; 8] = [
    Slice::ClientUpdate,
    Slice::Auth,
    Slice::Settings,
    Slice::Lobby,
    Slice::Training,
    Slice::Tutorials,
    Slice::Replays,
    Slice::All,
];

pub struct Updates {
    core: Entity<Core>,
    model: Model,
    /// The release the player went on without, until the client restarts.
    deferred: Option<String>,
    panel_open: bool,
    gate_open: bool,
    whats_new_open: bool,
    /// The build whose empty notes were dismissed, so that goes out once.
    dismissed_empty: Option<String>,
    /// The rail is icons only: the notice shrinks to its icon (`is-sidebar-rail`).
    rail: bool,
    _subscription: Subscription,
}

impl Updates {
    pub fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| {
                if SLICES.iter().any(|slice| event.touches(*slice)) {
                    this.refresh(window, cx);
                }
            },
        );
        // Dialogs need the window's root, which is still being built.
        cx.defer_in(window, |this, window, cx| this.refresh(window, cx));
        Self {
            core,
            model: Model::default(),
            deferred: None,
            panel_open: false,
            gate_open: false,
            whats_new_open: false,
            dismissed_empty: None,
            rail: false,
            _subscription: subscription,
        }
    }

    /// Set by the shell as the rail narrows to icons or widens again.
    pub fn set_rail(&mut self, rail: bool, cx: &mut Context<Self>) {
        if self.rail != rail {
            self.rail = rail;
            cx.notify();
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.core.read(cx).read(Model::from_state);
        if model == self.model {
            return;
        }
        self.model = model;
        if !self.model.notice_visible(self.deferred.as_deref()) {
            self.panel_open = false;
        }
        if let WhatsNew::Empty(version) = &self.model.whats_new {
            if self.dismissed_empty.as_ref() != Some(version) {
                self.dismissed_empty = Some(version.clone());
                self.dispatch(ClientUpdateCommand::DismissWhatsNew, cx);
            }
        }
        self.sync_dialogs(window, cx);
        cx.notify();
    }

    fn dispatch(&self, command: ClientUpdateCommand, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    /// Open or close the gate and What's new to match the state. Each closes
    /// as the topmost dialog: both are modal, so nothing sits above them.
    fn sync_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let gate_due = self.model.gated(self.deferred.as_deref()).is_some();
        let whats_new_due = self.model.whats_new_due().is_some();
        if self.whats_new_open && !whats_new_due {
            self.whats_new_open = false;
            window.close_dialog(cx);
        }
        if self.gate_open && !gate_due {
            self.gate_open = false;
            window.close_dialog(cx);
        }
        if gate_due && !self.gate_open {
            self.gate_open = true;
            self.panel_open = false;
            self.open_gate(window, cx);
        } else if whats_new_due && !self.whats_new_open && !self.gate_open {
            self.whats_new_open = true;
            self.open_whats_new(window, cx);
        }
    }

    fn open_gate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let updates = cx.entity();
        let body = cx.new(|cx| GateBody::new(updates, cx));
        window.open_dialog(cx, move |dialog, window, _| {
            // `.modal-panel.update-gate`: 440 px, 24 px inside, 20 at the foot.
            let width = (window.viewport_size().width - px(32.)).clamp(px(0.), px(440.));
            dialog
                .w(width)
                .pt(px(24.))
                .px(px(24.))
                .pb(px(20.))
                .close_button(false)
                .overlay_closable(false)
                .keyboard(false)
                .child(body.clone())
        });
    }

    fn open_whats_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let updates = cx.entity();
        let body = cx.new(|cx| DialogBody::new(updates.clone(), cx));
        let version = self
            .model
            .whats_new_due()
            .map(|(version, _)| version.to_string())
            .unwrap_or_default();
        window.open_dialog(cx, move |dialog, window, cx| {
            let on_close = updates.clone();
            let close = updates.clone();
            let notes = body.clone();
            let colors = tokens(cx);
            let width = (window.viewport_size().width - px(32.)).clamp(px(0.), px(680.));
            dialog
                .centered()
                .width(width)
                .pt(px(20.))
                .px(px(24.))
                .pb(px(16.))
                .gap(colors.space(3))
                .title(
                    div()
                        .pr(px(28.))
                        .pb(colors.space(2))
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child(t_args("updates.whatsNew.title", &[("version", &version)])),
                )
                .on_close(move |_, _, cx| {
                    on_close.update(cx, |this, cx| this.whats_new_closed(cx));
                })
                // The notes own their scrollbar. Keep the title and action outside it.
                .content(move |content, _, _| content.min_h_0().child(notes.clone()))
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .border_t_1()
                        .border_color(colors.border)
                        .pt(colors.space(3))
                        .child(
                            crate::controls::button("whats-new-close")
                                .primary()
                                .label(t("common.close"))
                                .on_click(move |_, window, cx| {
                                    close.update(cx, |this, cx| this.whats_new_closed(cx));
                                    window.close_dialog(cx);
                                }),
                        ),
                )
        });
    }

    /// The player closed What's new, by its button or the dialog's own close.
    fn whats_new_closed(&mut self, cx: &mut Context<Self>) {
        self.whats_new_open = false;
        self.dispatch(ClientUpdateCommand::DismissWhatsNew, cx);
    }

    /// Carry on without the required release until the client restarts:
    /// offered by the gate after a failed download.
    fn defer(&mut self, version: String, window: &mut Window, cx: &mut Context<Self>) {
        self.deferred = Some(version);
        if self.gate_open {
            self.gate_open = false;
            window.close_dialog(cx);
        }
        cx.notify();
    }

    fn set_panel(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.panel_open != open {
            self.panel_open = open;
            cx.notify();
        }
    }
}

impl Render for Updates {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let release = match &self.model.banner {
            Some(release) if self.model.notice_visible(self.deferred.as_deref()) => release.clone(),
            _ => return div().into_any_element(),
        };
        let colors = tokens(cx).clone();
        let status = self.model.status.clone();
        let waiting = self.model.waiting();
        let ready = matches!(status, ClientUpdateStatus::Ready { .. }) && !waiting;
        let failed = matches!(status, ClientUpdateStatus::Failed { .. });
        let downloading = matches!(status, ClientUpdateStatus::Downloading { .. });
        let percent = status.percent();
        let restarts = installer_restarts_client(&release);
        let label = if waiting {
            t("updates.waitingForGame")
        } else {
            t(notice_label_key(&status, restarts))
        };
        let shown = match (downloading, percent) {
            (true, Some(percent)) => t_args(
                "updates.notice.downloading",
                &[("percent", &percent.to_string())],
            ),
            _ => label.clone(),
        };

        let mut glyph = div()
            .relative()
            .flex_none()
            .child(icon(if failed { "alert" } else { "download" }).size(px(16.)));
        // Something new is waiting: only before anything has been done about it.
        if matches!(status, ClientUpdateStatus::Available) {
            glyph = glyph.child(
                div()
                    .absolute()
                    .top(px(-2.))
                    .right(px(-2.))
                    .size(px(6.))
                    .rounded_full()
                    .bg(colors.accent),
            );
        }
        let face = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .text_color(if failed {
                        colors.color("error-text")
                    } else {
                        colors.text
                    })
                    .when(self.rail, |row| row.justify_center())
                    .child(glyph)
                    .when(!self.rail, |row| {
                        row.child(div().min_w_0().truncate().child(shown.clone()))
                    }),
            )
            .when(downloading, |face| {
                face.child(progress_bar(percent, &colors))
            });
        let rail = self.rail;
        let trigger = crate::controls::button("update-notice")
            .ghost()
            .small()
            .when(rail, |button| button.size(px(32.)))
            .when(!rail, |button| button.w_full())
            .accessibility_label(label)
            .tooltip(shown)
            .child(face);

        if ready {
            let core = self.core.clone();
            return div()
                .w_full()
                .mb(colors.space(2))
                .flex()
                .justify_center()
                .child(trigger.on_click(move |_, _, cx| {
                    core.read(cx).dispatch(ClientUpdateCommand::Install);
                }))
                .into_any_element();
        }

        let entity = cx.entity().downgrade();
        let panel = Panel {
            core: self.core.clone(),
            updates: cx.entity().downgrade(),
            model: self.model.clone(),
            release,
        };
        // The popover opens on a pointer press. A button without a click
        // handler offers assistive technology no Click at all; with one, a
        // screen reader's Click arrives as a synthesised pointer click, which
        // opens the popover like any other. The handler itself does nothing:
        // the popover handles the pointer, and Enter through its own action.
        let trigger = trigger.on_click(|_, _, _| {});
        let popover = Popover::new("update-notice-panel")
            .anchor(Anchor::BottomLeft)
            .trigger(trigger)
            .trigger_style({
                let mut style = StyleRefinement::default();
                style.size.width = Some(if rail {
                    px(32.).into()
                } else {
                    relative(1.).into()
                });
                style
            })
            .open(self.panel_open)
            .on_open_change(move |open, _, cx| {
                let open = *open;
                let _ = entity.update(cx, |this, cx| this.set_panel(open, cx));
            })
            .content(move |_, _, cx| panel.render(cx));
        div()
            .w_full()
            .mb(colors.space(2))
            .flex()
            .justify_center()
            .child(popover)
            .into_any_element()
    }
}

/// A download's progress: the share received, or a short bar while the size
/// is unknown.
fn progress_bar(percent: Option<u32>, colors: &Tokens) -> impl IntoElement {
    let fill = match percent {
        Some(percent) => div()
            .h_full()
            .w(relative(percent.min(100) as f32 / 100.))
            .bg(colors.accent),
        None => div()
            .h_full()
            .w(relative(0.3))
            .bg(colors.accent.opacity(0.6)),
    };
    div()
        .w_full()
        .h(px(3.))
        .rounded_full()
        .bg(colors.surface_raised)
        .overflow_hidden()
        .child(fill)
}

/// The notice's panel: the release, what is happening to it, and what can be
/// done about it.
struct Panel {
    core: Entity<Core>,
    updates: WeakEntity<Updates>,
    model: Model,
    release: ClientRelease,
}

impl Panel {
    fn close(updates: &WeakEntity<Updates>, cx: &mut App) {
        let _ = updates.update(cx, |this, cx| this.set_panel(false, cx));
    }

    fn render(&self, cx: &mut App) -> AnyElement {
        let colors = tokens(cx).clone();
        let release = &self.release;
        let status = &self.model.status;
        let waiting = self.model.waiting();
        let ready = matches!(status, ClientUpdateStatus::Ready { .. }) && !waiting;
        let failed = matches!(status, ClientUpdateStatus::Failed { .. });
        let downloading = matches!(status, ClientUpdateStatus::Downloading { .. });
        let busy = downloading || waiting || matches!(status, ClientUpdateStatus::Installing);
        let restarts = installer_restarts_client(release);
        let notes_url = https_url(&release.notes_url);
        let title = t_args(
            if release.pre_release {
                "updates.available.prerelease"
            } else {
                "updates.available.stable"
            },
            &[("version", &release.version)],
        );
        let size = format_size(release.size_bytes);
        let mut facts = Vec::new();
        if !self.model.current_version.is_empty() {
            facts.push(t_args(
                "updates.running",
                &[("version", &self.model.current_version)],
            ));
        }
        if !size.is_empty() {
            facts.push(t_args("updates.installerSize", &[("size", &size)]));
        }

        let send = |command: ClientUpdateCommand| {
            let core = self.core.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                core.read(cx).dispatch(command.clone())
            }
        };
        let primary: Option<AnyElement> = if downloading {
            Some(
                crate::controls::button("update-cancel")
                    .small()
                    .label(t("updates.cancelDownload"))
                    .on_click(send(ClientUpdateCommand::CancelDownload))
                    .into_any_element(),
            )
        } else if busy {
            None
        } else if !release.download_url.is_empty() {
            let (key, command) = if ready {
                (
                    if restarts {
                        "updates.updateAndReopen"
                    } else {
                        "updates.notice.install"
                    },
                    ClientUpdateCommand::Install,
                )
            } else if failed {
                ("updates.notice.retry", ClientUpdateCommand::Download)
            } else {
                ("updates.download", ClientUpdateCommand::Download)
            };
            Some(
                crate::controls::button("update-primary")
                    .primary()
                    .small()
                    .label(t(key))
                    .on_click(send(command))
                    .into_any_element(),
            )
        } else {
            notes_url.clone().map(|url| {
                crate::controls::button("update-open-page")
                    .primary()
                    .small()
                    .label(t("updates.required.openPage"))
                    .on_click(move |_, _, cx| cx.open_url(&url))
                    .into_any_element()
            })
        };
        let notes = (self.model.notes_in_client || notes_url.is_some()).then(|| {
            let core = self.core.clone();
            let updates = self.updates.clone();
            let in_client = self.model.notes_in_client;
            let version = release.version.clone();
            let url = notes_url.clone();
            crate::controls::button("update-whats-new")
                .small()
                .label(t("updates.whatsNew"))
                .on_click(move |_, _, cx| {
                    Panel::close(&updates, cx);
                    if in_client {
                        let core = core.read(cx);
                        core.dispatch(NavCommand::Select {
                            tab: Tab::Changelog,
                        });
                        core.dispatch(NavCommand::SelectChangelogClientRelease {
                            version: version.clone(),
                        });
                    } else if let Some(url) = &url {
                        cx.open_url(url);
                    }
                })
        });
        // Not offered mid-download or mid-install: it would hide the notice
        // while the work it describes carried on.
        let later = (!busy).then(|| {
            let core = self.core.clone();
            let updates = self.updates.clone();
            crate::controls::button("update-later")
                .small()
                .ghost()
                .label(t("updates.notice.notNow"))
                .on_click(move |_, _, cx| {
                    core.read(cx).dispatch(ClientUpdateCommand::Dismiss);
                    Panel::close(&updates, cx);
                })
        });

        let line = |text: String| div().child(text);
        let close = {
            let updates = self.updates.clone();
            crate::controls::button("update-panel-close")
                .ghost()
                .small()
                .size(px(24.))
                .icon(icon("close").size(px(14.)))
                .accessibility_label(t("common.close"))
                .on_click(move |_, _, cx| Panel::close(&updates, cx))
        };
        div()
            .w(px(300.))
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(close),
            )
            .when(!facts.is_empty(), |panel| {
                panel.child(div().text_color(colors.muted).child(facts.join(" ")))
            })
            .when(matches!(status, ClientUpdateStatus::Installing), |panel| {
                panel.child(line(t(if restarts {
                    "updates.updating"
                } else {
                    "updates.started"
                })))
            })
            .when(waiting, |panel| {
                panel.child(line(t("updates.waitingForGame")))
            })
            .when_some(
                match status {
                    ClientUpdateStatus::Failed { reason } => {
                        let detail = (!reason.trim().is_empty()).then(|| reason.clone());
                        Some((plain_error(reason), detail))
                    }
                    _ => None,
                },
                |panel, (summary, detail)| {
                    panel.child(
                        div()
                            .id("update-panel-error")
                            .text_color(colors.color("error-text"))
                            .when_some(detail, |el, raw| {
                                el.tooltip(move |window, cx| {
                                    Tooltip::new(raw.clone()).build(window, cx)
                                })
                            })
                            .child(summary),
                    )
                },
            )
            .when(release.download_url.is_empty(), |panel| {
                panel.child(line(t_args(
                    "updates.noInstallerFor",
                    &[("version", &release.version)],
                )))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(colors.space(2))
                    .children(primary)
                    .children(notes)
                    .children(later),
            )
            .into_any_element()
    }
}

/// The gate's content, following the update state.
struct GateBody {
    updates: Entity<Updates>,
    _observe: Subscription,
}

impl GateBody {
    fn new(updates: Entity<Updates>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&updates, |_, _, cx| cx.notify());
        Self {
            updates,
            _observe: observe,
        }
    }
}

impl Render for GateBody {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let (model, deferred) = {
            let updates = self.updates.read(cx);
            (updates.model.clone(), updates.deferred.clone())
        };
        let Some(release) = model.gated(deferred.as_deref()).cloned() else {
            return div().into_any_element();
        };
        let core = self.updates.read(cx).core.clone();
        let status = &model.status;
        let restarts = installer_restarts_client(&release);
        let waiting = model.waiting();
        let failed = matches!(status, ClientUpdateStatus::Failed { .. });
        let percent = status.percent();
        let notes_url = https_url(&release.notes_url);
        let size = format_size(release.size_bytes);
        let status_text = if waiting {
            Some(t("updates.waitingForGame"))
        } else if let ClientUpdateStatus::Failed { reason } = status {
            Some(plain_error(reason))
        } else {
            gate_status_key(status, restarts).map(|key| match percent {
                Some(percent) => t_args(key, &[("percent", &percent.to_string())]),
                None => t(key),
            })
        };

        let primary = match status {
            ClientUpdateStatus::Ready { .. } | ClientUpdateStatus::Installing => {
                let core = core.clone();
                crate::controls::button("gate-install")
                    .primary()
                    .label(t(if restarts {
                        "updates.updateAndReopen"
                    } else {
                        "updates.runInstaller"
                    }))
                    .disabled(matches!(status, ClientUpdateStatus::Installing) || waiting)
                    .on_click(move |_, _, cx| core.read(cx).dispatch(ClientUpdateCommand::Install))
            }
            _ => {
                let core = core.clone();
                let downloading = matches!(status, ClientUpdateStatus::Downloading { .. });
                crate::controls::button("gate-download")
                    .primary()
                    .label(t(if failed {
                        "updates.required.retry"
                    } else if downloading {
                        "updates.downloading"
                    } else {
                        "updates.required.install"
                    }))
                    .disabled(downloading)
                    .on_click(move |_, _, cx| core.read(cx).dispatch(ClientUpdateCommand::Download))
            }
        };
        let page = notes_url.map(|url| {
            crate::controls::button("gate-page")
                .label(t(if failed {
                    "updates.required.openPage"
                } else {
                    "updates.whatsNew"
                }))
                .on_click(move |_, _, cx| cx.open_url(&url))
        });
        // The way out, and only after a failure: a download that cannot
        // succeed here must not leave the player with no client at all.
        let later = failed.then(|| {
            let updates = self.updates.clone();
            let version = release.version.clone();
            crate::controls::button("gate-later")
                .label(t("updates.required.later"))
                .on_click(move |_, window, cx| {
                    let version = version.clone();
                    updates.update(cx, |this, cx| this.defer(version, window, cx));
                })
        });

        let title = t("updates.required.title");
        let downloading = matches!(status, ClientUpdateStatus::Downloading { .. });
        let mark = if failed {
            colors.error
        } else {
            colors.border_strong
        };
        let header = div()
            .flex()
            .items_start()
            .gap(px(14.))
            .child(
                div()
                    .size(px(36.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(if failed {
                        crate::theme::color_mix(mark, 0.35, colors.border)
                    } else {
                        mark
                    })
                    .bg(if failed {
                        colors.surface_raised.blend(colors.error.opacity(0.12))
                    } else {
                        colors.surface_raised
                    })
                    .text_color(if failed {
                        colors.color("error-text")
                    } else {
                        colors.text
                    })
                    .child(icon(if failed { "alert" } else { "download" }).size(px(18.))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .justify_between()
                            .gap(colors.space(3))
                            .child(
                                div()
                                    .id("update-gate-title")
                                    .role(Role::Heading)
                                    .aria_level(2)
                                    .aria_label(title.clone())
                                    .text_size(px(16.))
                                    .line_height(relative(1.3))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .when(!size.is_empty(), |row| {
                                row.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(12.))
                                        .text_color(colors.subtle)
                                        .child(size),
                                )
                            }),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .text_size(px(13.))
                            .line_height(relative(1.5))
                            .text_color(colors.muted)
                            .child(t_args(
                                "updates.required.why",
                                &[("version", &release.version)],
                            )),
                    ),
            );
        let failure_detail = match status {
            ClientUpdateStatus::Failed { reason } if !reason.trim().is_empty() => {
                Some(reason.clone())
            }
            _ => None,
        };
        // Whatever the client is doing about it right now: the download, what
        // to do after it, or a failure with its way on. A failure leaves the
        // gate up and turns the primary button into a retry.
        let live = if failed {
            Some(
                div()
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(colors.radius("md"))
                    .border_1()
                    .border_color(crate::theme::color_mix(colors.error, 0.3, colors.border))
                    .bg(colors.surface_raised.blend(colors.error.opacity(0.08)))
                    .child(
                        div()
                            .id("update-gate-error")
                            .text_size(px(12.5))
                            .line_height(relative(1.45))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.color("error-text"))
                            .when_some(failure_detail, |el, raw| {
                                el.tooltip(move |window, cx| {
                                    Tooltip::new(raw.clone()).build(window, cx)
                                })
                            })
                            .children(status_text),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .text_size(px(12.))
                            .line_height(relative(1.45))
                            .text_color(colors.muted)
                            .child(t("updates.required.failedHint")),
                    ),
            )
        } else {
            status_text.map(|text| {
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(2))
                    .text_size(px(12.5))
                    .line_height(relative(1.45))
                    .text_color(colors.muted)
                    .child(text)
                    .when(downloading, |live| {
                        live.child(progress_bar(percent, &colors))
                    })
            })
        };

        div()
            .flex()
            .flex_col()
            .child(header)
            .children(live.map(|live| live.mt(colors.space(4))))
            .child(
                div()
                    .mt(px(20.))
                    .pt(colors.space(4))
                    .border_t_1()
                    .border_color(colors.border)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(colors.space(2))
                    .children(later.map(|later| div().mr_auto().child(later)))
                    .children(page)
                    .child(primary),
            )
            .into_any_element()
    }
}

/// What's new's content, following the update state.
struct DialogBody {
    updates: Entity<Updates>,
    _observe: Subscription,
}

impl DialogBody {
    fn new(updates: Entity<Updates>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&updates, |_, _, cx| cx.notify());
        Self {
            updates,
            _observe: observe,
        }
    }
}

impl Render for DialogBody {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let Some((_, sections)) = self.updates.read(cx).model.whats_new_due() else {
            return div().into_any_element();
        };
        div()
            .id("whats-new-body")
            .min_h_0()
            .max_h((window.viewport_size().height * 0.62).min(px(520.)))
            .overflow_y_scrollbar()
            .pr(colors.space(4))
            .child(whats_new::body(sections, &colors))
            .into_any_element()
    }
}
