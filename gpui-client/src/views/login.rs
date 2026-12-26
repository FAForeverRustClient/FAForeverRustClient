//! Signed out: the login card, as the web client's `LoginView.tsx` and
//! `auth.css`. Sign in through the browser, or, without an account, start the
//! game offline or open the replays on this disk.

use std::time::Duration;

use crate::checkbox::Checkbox;
use crate::controls::Button;
use faf_domain::state::settings::GeneralPreferencesPatch;
use faf_domain::state::{
    AuthCommand, AuthStatus, FafEnvironment, NavCommand, SettingsCommand, Tab,
};
use gpui_kit::accesskit::Live;
use gpui_kit::base::SelectableText;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, Selectable, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::i18n::t;
use crate::theme::{icon, tokens, Tokens};
use crate::views::leaderboard::format::plain_error;

/// The FAF wordmark, painted in `--color-brand-mark` like `BrandMark.tsx`.
const BRAND_MARK: &[u8] = include_bytes!("../../../ui/public/assets/faflogo.svg");

/// The account pages under the card, `ACCOUNT_LINKS` in
/// `ui/src/shared/externalLinks.ts`.
const ACCOUNT_LINKS: [(&str, &str); 3] = [
    ("auth.createAccount", "https://user.faforever.com/register"),
    (
        "auth.forgotPassword",
        "https://user.faforever.com/recover-account",
    ),
    (
        "auth.support",
        "https://forum.faforever.com/category/9/faf-support-client-and-account-issues",
    ),
];

/// What was pressed last, so Retry beside a failure does that again: both
/// come back as a failed login, and only this screen knows which one it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attempt {
    Login,
    OfflineGame,
}

pub struct LoginView {
    core: Entity<Core>,
    status: AuthStatus,
    error: Option<String>,
    link: Option<String>,
    /// "Stay signed in", seeded from `settings.general.auto_login`.
    remember: bool,
    attempt: Option<Attempt>,
    /// A development build with the offline ports, where test mode works.
    offline_auth: bool,
    /// FAF's game, which Play offline starts, is not set up yet; and whether
    /// the client will download it.
    game_missing: bool,
    game_pending: bool,
    /// The reason as it was sent is unfolded under the failure.
    error_detail: bool,
    /// Which FAF deployment this run talks to, and why it could not be
    /// switched.
    environment: FafEnvironment,
    environment_error: Option<String>,
    /// The developers' section, once it was opened or closed by hand: folded
    /// away by default, and open while the client is not on the live servers.
    developers: Option<bool>,
    show_link: bool,
    copy_result: Option<bool>,
    copy_reset: Option<Task<()>>,
    /// Shared by Sign in and Cancel sign-in, which take each other's place:
    /// a keyboard user who starts signing in stays on the button that can
    /// stop it, instead of losing focus with the button that went away.
    action_focus: FocusHandle,
    _subscription: Subscription,
}

impl LoginView {
    pub fn new(core: Entity<Core>, cx: &mut Context<Self>) -> Self {
        let subscription = cx.subscribe(&core, |this, _, event: &StateChanged, cx| {
            if event.touches(Slice::Auth)
                || event.touches(Slice::Settings)
                || event.touches(Slice::Install)
                || event.touches(Slice::Session)
            {
                this.refresh(cx);
            }
        });
        let remember = core
            .read(cx)
            .read(|state| state.settings.general.auto_login);
        let mut view = Self {
            core,
            status: AuthStatus::LoggedOut,
            error: None,
            link: None,
            remember,
            attempt: None,
            offline_auth: false,
            game_missing: false,
            game_pending: false,
            error_detail: false,
            environment: FafEnvironment::default(),
            environment_error: None,
            developers: None,
            show_link: false,
            copy_result: None,
            copy_reset: None,
            action_focus: cx.focus_handle(),
            _subscription: subscription,
        };
        view.refresh(cx);
        view
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (status, error, link, offline_auth, environment, game_missing, game_pending) =
            self.core.read(cx).read(|state| {
                (
                    state.auth.status,
                    state.auth.error.clone(),
                    state.auth.sign_in_link.clone(),
                    state.session.offline_auth,
                    state.session.environment,
                    // Only after the first look at the disk, so the note does
                    // not flash up at every start.
                    state.install.checked && !state.install.game_ready,
                    state.install.game_pending,
                )
            });
        self.status = status;
        self.error = error;
        if self.link != link {
            self.show_link = false;
            self.copy_result = None;
            self.copy_reset = None;
            self.link = link;
        }
        self.offline_auth = offline_auth;
        self.environment = environment;
        self.game_missing = game_missing;
        self.game_pending = game_pending;
        cx.notify();
    }

    fn save_remember(&self, remember: bool, cx: &App) {
        self.core.read(cx).dispatch(SettingsCommand::PatchGeneral {
            patch: GeneralPreferencesPatch {
                auto_login: Some(remember),
                ..Default::default()
            },
        });
    }

    fn login(&mut self, cx: &mut Context<Self>) {
        self.attempt = Some(Attempt::Login);
        let saved = self
            .core
            .read(cx)
            .read(|state| state.settings.general.auto_login);
        if saved != self.remember {
            self.save_remember(self.remember, cx);
        }
        self.core.read(cx).dispatch(AuthCommand::Login {
            remember: self.remember,
        });
    }

    /// The game itself, into its own menu, as the Java client's button does.
    fn launch_offline_game(&mut self, cx: &mut Context<Self>) {
        self.attempt = Some(Attempt::OfflineGame);
        self.core.read(cx).dispatch(AuthCommand::LaunchOfflineGame);
    }

    /// The replay archive is why the offline session exists; the tab is
    /// chosen first so the shell lands on it.
    fn open_local_replays(&mut self, cx: &mut Context<Self>) {
        let core = self.core.read(cx);
        core.dispatch(NavCommand::Select { tab: Tab::Replays });
        core.dispatch(AuthCommand::PlayOffline);
    }

    fn copy_link(&mut self, cx: &mut Context<Self>) {
        let Some(link) = self.link.as_ref() else {
            return;
        };
        let item = ClipboardItem::new_string(link.clone());
        cx.write_to_clipboard(item.clone());
        // Windows can silently reject a write when another app holds the clipboard.
        self.copy_result = Some(cx.read_from_clipboard().as_ref() == Some(&item));
        cx.notify();
        self.copy_reset = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |this, cx| {
                this.copy_result = None;
                cx.notify();
            });
        }));
    }

    /// Remember another FAF deployment and start again, which is when the
    /// core reads it.
    fn switch_environment(&mut self, environment: FafEnvironment, cx: &mut Context<Self>) {
        if environment == self.environment {
            return;
        }
        let switched = faf_app::infra::environment::choose(environment)
            .and_then(|()| crate::exit::restart(&self.core, cx));
        self.environment_error = switched.err();
        cx.notify();
    }

    /// A line that folds something open, as the web's `details`.
    fn disclosure(
        id: &'static str,
        label: String,
        open: bool,
        tokens: &Tokens,
    ) -> gpui_kit::base::Button {
        base::Button::new(id)
            .accessibility_label(label.clone())
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(tokens.muted)
            .cursor_pointer()
            .hover(|line| line.text_color(tokens.text))
            .child(icon(if open { "chevronDown" } else { "chevronRight" }).size(px(12.)))
            .child(label)
    }

    /// Which FAF servers to use (`EnvironmentChoice.tsx`). Only offered signed
    /// out, since every deployment has accounts of its own.
    fn render_environment(&self, busy: bool, tokens: &Tokens, cx: &mut Context<Self>) -> Div {
        let open = self
            .developers
            .unwrap_or(self.environment != FafEnvironment::Production);
        let choice = |environment: FafEnvironment, id: &'static str, key: &'static str| {
            crate::controls::button(id)
                .small()
                .h(px(28.))
                .label(t(key))
                .selected(self.environment == environment)
                .disabled(busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.switch_environment(environment, cx);
                }))
        };
        div()
            .w_full()
            .mt(px(14.))
            .flex()
            .flex_col()
            .items_center()
            .text_size(px(12.))
            .line_height(relative(1.45))
            .text_color(tokens.muted)
            .child(
                Self::disclosure("login-developers", t("auth.developers"), open, tokens).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.developers = Some(!open);
                        cx.notify();
                    }),
                ),
            )
            .when(open, |section| {
                section
                    .child(
                        div()
                            .id("login-environment")
                            .role(Role::Group)
                            .aria_label(t("auth.environment"))
                            .mt(px(10.))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .gap(px(8.))
                            .child(t("auth.environment"))
                            .child(choice(
                                FafEnvironment::Production,
                                "environment-live",
                                "auth.environment.production",
                            ))
                            .child(choice(
                                FafEnvironment::Test,
                                "environment-test",
                                "auth.environment.test",
                            ))
                            .child(choice(
                                FafEnvironment::Local,
                                "environment-local",
                                "auth.environment.local",
                            )),
                    )
                    .child(div().mt(px(8.)).child(t("auth.environmentHint")))
            })
            .when_some(self.environment_error.clone(), |section, reason| {
                section.child(
                    div().w_full().mt(px(8.)).child(
                        Self::notice(tokens, true)
                            .id("login-environment-error")
                            .role(Role::Alert)
                            .child(crate::i18n::t_args(
                                "auth.environmentFailed",
                                &[("reason", &reason)],
                            )),
                    ),
                )
            })
    }

    /// The address the browser sign-in waits on, for when no browser appears.
    fn render_link(&self, link: String, tokens: &Tokens, cx: &mut Context<Self>) -> Div {
        let copy_label = t(match self.copy_result {
            Some(true) => "auth.linkCopied",
            Some(false) => "maps.preview.copyFailed",
            None => "auth.copyLink",
        });
        div()
            .w_full()
            .mt(px(6.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(tokens.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(tokens.muted)
                    .child(Text::new(
                        "login-link-label".into(),
                        t("auth.noBrowser").into(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .when_some(crate::urls::https_link(&link), |row, url| {
                        row.child(
                            crate::controls::button("login-link-open")
                                .h(px(32.))
                                .px(px(10.))
                                .accessibility_label(t("training.detail.openInBrowser"))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .child(t("training.detail.openInBrowser")),
                                )
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                    })
                    .child(
                        // `.login-link-copy`: 32 px, 12 px text, 10 px sides. The
                        // kit sets a label in its own size, so the words are a
                        // child and the name is given separately.
                        crate::controls::button("login-link-copy")
                            .flex_none()
                            .h(px(32.0))
                            .px(px(10.0))
                            .icon(
                                icon(if self.copy_result == Some(true) {
                                    "check"
                                } else {
                                    "copy"
                                })
                                .size(px(14.0)),
                            )
                            .accessibility_label(copy_label.clone())
                            .child(div().text_size(px(12.0)).child(copy_label))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_link(cx);
                            })),
                    ),
            )
            .child(
                Self::disclosure("login-link", t("auth.linkLabel"), self.show_link, tokens)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_link = !this.show_link;
                        cx.notify();
                    })),
            )
            .when(self.show_link, |column| {
                column.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .p(px(8.))
                        .bg(tokens.bg)
                        .border_1()
                        .border_color(tokens.border)
                        .rounded(tokens.radius("sm"))
                        .text_size(px(12.))
                        .text_color(tokens.text)
                        .whitespace_normal()
                        .child(SelectableText::new("login-link-text", link)),
                )
            })
    }

    /// A short notice in the card: the offline setup note or a failure.
    fn notice(tokens: &Tokens, error: bool) -> Div {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(tokens.space(3))
            .min_h(px(40.))
            .pl(tokens.space(3))
            .pr(tokens.space(2))
            .py(tokens.space(2))
            .rounded(tokens.radius("md"))
            .border_1()
            .border_color(if error {
                crate::theme::color_mix(tokens.error, 0.4, tokens.border)
            } else {
                tokens.border
            })
            .bg(if error {
                tokens.surface.blend(tokens.error.opacity(0.08))
            } else {
                tokens.surface
            })
            .text_size(px(12.0))
            .line_height(relative(1.4))
            .text_color(if error { tokens.text } else { tokens.muted })
    }

    fn primary_button(id: &'static str, label: &str) -> Button {
        let label = t(label);
        crate::controls::button(id)
            .primary()
            .w_full()
            .h(px(32.))
            .accessibility_label(label.clone())
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
    }
}

/// Marks an element's accessibility node as a live region, so a screen reader
/// announces its text when it appears or changes. GPUI has no setter for it;
/// the node is still open while synthetic children are added.
fn live(builder: &mut A11ySubtreeBuilder, politeness: Live) {
    builder.parent_node().set_live(politeness);
}

impl Render for LoginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = tokens(cx).clone();
        let busy = self.status == AuthStatus::LoggingIn;
        let title = t("auth.welcome");
        let short = window.viewport_size().height <= px(640.);

        let actions = if busy {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .id("login-status")
                        .role(Role::Status)
                        .aria_label(t("auth.signingIn"))
                        // Announced once signing in starts.
                        .a11y_synthetic_children(|builder| live(builder, Live::Polite))
                        .child(Self::primary_button("signing-in", "auth.signingIn").disabled(true)),
                )
                .child(
                    // Ghost, as the web client's cancel button.
                    crate::controls::button("cancel-sign-in")
                        .ghost()
                        .w_full()
                        .h(px(32.))
                        .border_1()
                        .border_color(tokens.border)
                        .text_color(tokens.muted)
                        .label(t("auth.cancel"))
                        .track_focus(&self.action_focus)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.read(cx).dispatch(AuthCommand::CancelLogin);
                        })),
                )
                .when_some(self.link.clone(), |column, link| {
                    column.child(self.render_link(link, &tokens, cx))
                })
        } else {
            div().w_full().child(
                Self::primary_button("sign-in", "auth.login")
                    .track_focus(&self.action_focus)
                    .on_click(cx.listener(|this, _, _, cx| this.login(cx))),
            )
        };

        let offline_button = |id: &'static str, glyph: &str, label: &str, tip: &str| {
            crate::controls::button(id)
                .ghost()
                .w_full()
                .min_w_0()
                .h(px(32.))
                .border_1()
                .border_color(tokens.border)
                .font_weight(FontWeight::MEDIUM)
                .rounded(tokens.radius("md"))
                .icon(icon(glyph).size(px(15.0)))
                .label(t(label))
                .tooltip(t(tip))
                .disabled(busy)
        };
        let offline_row = div()
            .w_full()
            .flex()
            .gap(px(8.0))
            .child(
                div().flex_1().min_w_0().child(
                    offline_button(
                        "login-play-offline",
                        "play",
                        "auth.playOffline",
                        "auth.playOfflineTooltip",
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.launch_offline_game(cx))),
                ),
            )
            .child(
                div().flex_1().min_w_0().child(
                    offline_button(
                        "login-local-replays",
                        "replays",
                        "auth.localReplays",
                        "auth.localReplaysTooltip",
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.open_local_replays(cx))),
                ),
            );

        let divider_line = || div().flex_1().h(px(1.0)).bg(tokens.border);
        let error = self
            .error
            .clone()
            .filter(|_| self.status == AuthStatus::Failed);
        let retry = self.attempt;

        let card = div()
            .id("login-card")
            .flex_none()
            .w(px(360.0))
            .max_w_full()
            .my_auto()
            .pt(px(32.0))
            .px(px(28.0))
            .pb(px(28.0))
            .when(short, |card| card.p(px(24.)))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.border)
            .rounded(tokens.radius("lg"))
            .child(
                // The wordmark is about 2:1; the web client letterboxes it in a
                // 68 px square inside a 76 px slot.
                div()
                    .size(px(76.0))
                    .mb(if short { tokens.space(4) } else { px(28.) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        gpui_kit::component::Icon::default()
                            .data(BRAND_MARK)
                            .w(px(68.0))
                            .h(px(36.0))
                            .text_color(tokens.color("brand-mark")),
                    ),
            )
            .child(
                // Headings and status lines take their name from the label;
                // the text children stay out of the accessibility tree.
                div()
                    .id("login-heading")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(title.clone())
                    .mb(px(24.0))
                    .text_size(px(24.0))
                    .line_height(relative(1.45))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(actions)
            .child(
                div()
                    .mt(px(8.0))
                    .text_size(px(12.0))
                    .line_height(relative(1.45))
                    .text_color(tokens.muted)
                    .child(t("auth.hint")),
            )
            .child(
                div().mt(px(16.0)).child(
                    Checkbox::new("login-remember")
                        .accessibility_label(t("auth.staySignedIn"))
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(relative(1.45))
                                .text_color(tokens.muted)
                                .child(t("auth.staySignedIn")),
                        )
                        .checked(self.remember)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.remember = *checked;
                            this.save_remember(*checked, cx);
                            cx.notify();
                        })),
                ),
            )
            .child(
                // Everything the client can do without FAF, under a clear
                // account-free divider rather than behind a failed login.
                div()
                    .w_full()
                    .mt(px(22.))
                    .mb(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .text_size(px(12.0))
                    .line_height(relative(1.45))
                    .text_color(tokens.muted)
                    .child(divider_line())
                    .child(t("auth.noAccountNeeded"))
                    .child(divider_line()),
            )
            .child(offline_row)
            .when(self.game_missing, |card| {
                card.child(
                    div().w_full().mt(px(10.0)).child(
                        Self::notice(&tokens, false)
                            .child(icon("info").size(px(16.)).flex_none())
                            .child(div().flex_1().text_left().child(t(if self.game_pending {
                                "auth.offlineSetupPending"
                            } else {
                                "auth.offlineSetupMissing"
                            }))),
                    ),
                )
            })
            .when_some(error, |card, error| {
                // In a sentence a player can act on; the reason as it was
                // sent stays on hover, for whoever reads a bug report.
                let plain = plain_error(&error);
                let detail = error.clone();
                let detail_open = self.error_detail;
                card.child(
                    div().w_full().mt(px(18.0)).child(
                        Self::notice(&tokens, true)
                            .id("login-error")
                            .role(Role::Alert)
                            .aria_label(plain.clone())
                            .a11y_synthetic_children(|builder| live(builder, Live::Assertive))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(error.clone())
                                    .build(window, cx)
                            })
                            .child(
                                icon("alert")
                                    .size(px(16.))
                                    .flex_none()
                                    .text_color(tokens.color("error-text")),
                            )
                            .child(div().flex_1().min_w_0().text_left().child(plain))
                            .when_some(retry, |notice, attempt| {
                                notice.child(
                                    crate::controls::button("login-retry")
                                        .small()
                                        .h(px(28.0))
                                        .label(t("common.retry"))
                                        .on_click(cx.listener(
                                            move |this, _, _, cx| match attempt {
                                                Attempt::Login => this.login(cx),
                                                Attempt::OfflineGame => {
                                                    this.launch_offline_game(cx)
                                                }
                                            },
                                        )),
                                )
                            }),
                    ),
                )
                // The same reason behind a press, to read and copy whole.
                .child(
                    div()
                        .w_full()
                        .mt(px(6.))
                        .flex()
                        .flex_col()
                        .items_start()
                        .text_left()
                        .child(
                            Self::disclosure(
                                "login-error-detail",
                                t("auth.errorDetail"),
                                detail_open,
                                &tokens,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.error_detail = !this.error_detail;
                                cx.notify();
                            })),
                        )
                        .when(detail_open, |section| {
                            section.child(
                                div()
                                    .w_full()
                                    .mt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(tokens.muted)
                                    .child(SelectableText::new("login-error-reason", detail)),
                            )
                        }),
                )
            })
            .child(
                div()
                    .id("login-account-links")
                    .role(Role::Navigation)
                    .aria_label(t("auth.helpNav"))
                    .w_full()
                    .mt(px(22.0))
                    .pt(px(18.0))
                    .border_t_1()
                    .border_color(tokens.border)
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_x(px(16.0))
                    .gap_y(px(6.0))
                    .text_size(px(12.0))
                    .line_height(relative(1.45))
                    .children(ACCOUNT_LINKS.into_iter().map(|(key, url)| {
                        base::Button::new(SharedString::from(format!("login-link-{key}")))
                            .role(Role::Link)
                            .accessibility_label(t(key))
                            .text_color(tokens.muted)
                            .cursor_pointer()
                            .underline()
                            .hover(|link| link.text_color(tokens.text))
                            .on_click(move |_, _, cx| cx.open_url(url))
                            .child(t(key))
                    })),
            )
            .child(self.render_environment(busy, &tokens, cx))
            .when(self.offline_auth, |card| {
                // Development builds only, made to look like scaffolding
                // rather than a second way to sign in.
                card.child(
                    div()
                        .w_full()
                        .mt(px(20.0))
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .bg(tokens.surface_raised)
                        .border_1()
                        .border_dashed()
                        .border_color(tokens.border_strong)
                        .rounded(tokens.radius("md"))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .line_height(relative(1.45))
                                .font_weight(FontWeight(650.))
                                .mt(px(2.))
                                .mb(px(2.))
                                .text_color(tokens.color("warn-text"))
                                .child(t("auth.devBuild").to_uppercase()),
                        )
                        .child(
                            crate::controls::button("login-test-mode")
                                .ghost()
                                .w_full()
                                .h(px(32.0))
                                .border_1()
                                .border_color(tokens.border)
                                .font_weight(FontWeight::MEDIUM)
                                .label(t("auth.enterTestMode"))
                                .disabled(busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.read(cx).dispatch(AuthCommand::LoginTest);
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .line_height(relative(1.45))
                                .text_color(tokens.muted)
                                .child(t("auth.devHint")),
                        ),
                )
            });

        crate::scrollbars::panel(
            div()
                .id("login-screen")
                .size_full()
                .overflow_y_scroll()
                .bg(tokens.sidebar)
                .p(px(40.0))
                .when(short, |screen| screen.py(tokens.space(4)).px(px(24.)))
                .flex()
                .flex_col()
                .items_center()
                .child(card),
            None,
        )
    }
}
