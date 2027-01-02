use gpui_kit::component::scroll::ScrollableElement;
use std::rc::Rc;

use crate::checkbox::Checkbox;
use faf_domain::state::tourney::NewsPost;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::WindowExt;

use super::super::super::site::rich_document;
use super::*;
use crate::theme::tokens;

pub(super) fn render(
    event: &Tourney,
    state: &TourneyState,
    d: &DetailContext<'_>,
    organiser: bool,
) -> Div {
    let colors = d.colors;
    let busy = !ready_write(state);
    let base = &state.asset_base;
    let mut body = stack(colors).gap(colors.space(4)).when(organiser, |body| {
        body.child(
            page_panel(colors)
                .child(panel_label(
                    "tourney-news-heading",
                    t("tournaments.news.compose"),
                    colors,
                ))
                .child(NewsComposer {
                    core: d.core.clone(),
                    tournament_id: event.id.clone(),
                    base: base.to_owned(),
                }),
        )
    });
    if event.news.is_empty() {
        return body.child(page_panel(colors).child(muted(t("tournaments.news.none"), colors)));
    }
    let feed = stack(colors)
        .relative()
        .gap(colors.space(3))
        .child(
            div()
                .absolute()
                .left(px(4.))
                .top(px(22.))
                .bottom(px(20.))
                .w(px(1.))
                .bg(colors.border),
        )
        .children(event.news.iter().enumerate().map(|(index, post)| {
            let tone = if post.important {
                colors.warn
            } else if index == 0 {
                colors.accent
            } else {
                colors.border_strong
            };
            div()
                .relative()
                .pl(colors.space(3) * 2.)
                .child(
                    div()
                        .absolute()
                        .top(px(23.))
                        .left_0()
                        .size(px(9.))
                        .rounded_full()
                        .bg(tone),
                )
                .child(
                    page_panel(colors)
                        .when(post.important, |card| {
                            card.border_color(colors.warn.opacity(0.5))
                        })
                        .id((
                            ElementId::from("tourney-news-entry"),
                            SharedString::from(post.id.clone()),
                        ))
                        .child(
                            actions(colors)
                                .child(post_meta(post, colors).flex_1())
                                .when(organiser, |line| {
                                    line.child(editor_button(event, base, post, busy, d.core))
                                        .child(confirm(
                                            "remove",
                                            "tournaments.news.remove",
                                            t("tournaments.news.remove"),
                                            TourneyWrite::DeleteNews {
                                                tournament_id: event.id.clone(),
                                                news_id: post.id.clone(),
                                            },
                                            busy,
                                            d.core,
                                        ))
                                }),
                        )
                        .child(rich_document(
                            "tourney-news-rich",
                            &super::prose::as_typed(&post.body),
                            base,
                        )),
                )
        }));
    body = body.child(feed);
    body
}

fn post_meta(post: &NewsPost, colors: &Tokens) -> Div {
    actions(colors)
        .text_size(px(12.))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(13.))
                .child(post.by.clone()),
        )
        .children(
            post.at
                .map(|at| muted(present::date(Some(at), true), colors)),
        )
        .when(post.edited_at.is_some(), |p| {
            p.child(muted(t("tournaments.news.edited"), colors))
        })
        .when(post.important, |p| {
            p.child(present::badge(
                t("tournaments.news.importantBadge"),
                colors.warn,
                colors,
            ))
        })
}

#[derive(IntoElement)]
struct NewsComposer {
    core: Entity<Core>,
    tournament_id: String,
    base: String,
}

impl RenderOnce for NewsComposer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tournament_id = self.tournament_id;
        window.use_keyed_state(
            (
                ElementId::from("tourney-news-compose"),
                SharedString::from(tournament_id.clone()),
            ),
            cx,
            |window, cx| {
                Editor::new(
                    EditOptions {
                        title: t("tournaments.news.compose"),
                        placeholder: t("tournaments.news.placeholder"),
                        submit: t("tournaments.news.post"),
                        value: String::new(),
                        flags: vec![(t("tournaments.news.important"), false)],
                        limit: 1000,
                        required: true,
                        preview: Some(self.base),
                        help: Vec::new(),
                    },
                    self.core,
                    Some(tournament_id.clone()),
                    Rc::new(move |body, flags| TourneyWrite::PostNews {
                        tournament_id: tournament_id.clone(),
                        body,
                        important: flags[0],
                    }),
                    true,
                    window,
                    cx,
                )
            },
        )
    }
}

fn editor_button(
    event: &Tourney,
    base: &str,
    post: &NewsPost,
    busy: bool,
    core: &Entity<Core>,
) -> Button {
    let tournament_id = event.id.clone();
    let post = post.clone();
    let base = base.to_owned();
    let core = core.clone();
    crate::controls::button("edit")
        .ghost()
        .size(px(30.))
        .icon(crate::theme::icon("edit").size(px(14.)))
        .accessibility_label(t("tournaments.news.edit"))
        .tooltip(t("tournaments.news.edit"))
        .disabled(busy)
        .on_click(move |_, window, cx| {
            let core = core.clone();
            let tournament_id = tournament_id.clone();
            let news_id = post.id.clone();
            open_editor(
                EditOptions {
                    title: t("tournaments.news.edit"),
                    placeholder: t("tournaments.news.placeholder"),
                    submit: t("tournaments.news.save"),
                    value: post.body.clone(),
                    flags: vec![(t("tournaments.news.important"), post.important)],
                    limit: 1000,
                    required: true,
                    preview: Some(base.clone()),
                    help: vec![],
                },
                core,
                window,
                cx,
                move |body, flags| TourneyWrite::EditNews {
                    tournament_id: tournament_id.clone(),
                    news_id: news_id.clone(),
                    body,
                    important: flags[0],
                },
            );
        })
}

pub(super) struct EditOptions {
    pub title: String,
    pub placeholder: String,
    pub submit: String,
    pub value: String,
    pub flags: Vec<(String, bool)>,
    pub limit: usize,
    pub required: bool,
    pub preview: Option<String>,
    pub help: Vec<String>,
}

type WriteEditor = Rc<dyn Fn(String, &[bool]) -> TourneyWrite>;

pub(super) fn open_editor(
    options: EditOptions,
    core: Entity<Core>,
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(String, &[bool]) -> TourneyWrite + 'static,
) {
    let event_id = core
        .read(cx)
        .read(|state| state.tourney.selected_id.clone());
    let title = options.title.clone();
    let editor =
        cx.new(|cx| Editor::new(options, core, event_id, Rc::new(build), false, window, cx));
    window.open_dialog(cx, move |dialog, window, cx| {
        crate::controls::dialog_frame(dialog, cx)
            .title(title.clone())
            .width(px(560.).min(window.viewport_size().width - px(32.)))
            .child(editor.clone())
    });
}

struct Editor {
    options: EditOptions,
    input: Entity<TextareaState>,
    core: Entity<Core>,
    event_id: Option<String>,
    build: WriteEditor,
    inline: bool,
    submitted: bool,
    _changes: Subscription,
}

impl Editor {
    fn new(
        options: EditOptions,
        core: Entity<Core>,
        event_id: Option<String>,
        build: WriteEditor,
        inline: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(options.value.clone())
                .auto_grow(3, 8)
                .placeholder(options.placeholder.clone())
        });
        let changes = cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify());
        Self {
            options,
            input,
            core,
            event_id,
            build,
            inline,
            submitted: false,
            _changes: changes,
        }
    }

    fn allowed(&self, cx: &App) -> bool {
        !self.submitted
            && self.core.read(cx).read(|state| {
                state.tourney.selected_id == self.event_id && ready_write(&state.tourney)
            })
    }
}

/// "Mark as important" on the composer: a small outlined button that stays
/// pressed in the warning colour (`.tournament-news-flag-toggle`).
fn flag_toggle(index: usize, label: &str, on: bool, colors: &Tokens) -> Button {
    crate::controls::button(("tourney-editor-toggle", index))
        .h(px(28.))
        .px(px(10.))
        .rounded(colors.radius("sm"))
        .border_color(if on {
            colors.warn.opacity(0.6)
        } else {
            colors.border_strong
        })
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if on {
            colors.color("warn-text")
        } else {
            colors.muted
        })
        .icon(crate::theme::icon("alert").size(px(14.)))
        .label(label.to_owned())
        .toggled(on)
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx);
        let value = self.input.read(cx).value();
        let trimmed = value.trim();
        let len = value.encode_utf16().count();
        let enabled = self.allowed(cx)
            && (!self.options.required || !trimmed.is_empty())
            && len <= self.options.limit;
        let submit = button("tourney-editor-submit", self.options.submit.clone())
            .primary()
            .when(self.inline, |submit| {
                submit.icon(crate::theme::icon("check").size(px(14.)))
            })
            .disabled(!enabled)
            .on_click(cx.listener(|this, _, window, cx| {
                if !this.allowed(cx) {
                    return;
                }
                let text = this.input.read(cx).value().trim().to_owned();
                if (this.options.required && text.is_empty())
                    || text.encode_utf16().count() > this.options.limit
                {
                    return;
                }
                let flags = this
                    .options
                    .flags
                    .iter()
                    .map(|(_, on)| *on)
                    .collect::<Vec<_>>();
                this.core.read(cx).dispatch((this.build)(text, &flags));
                if this.inline {
                    for (_, checked) in &mut this.options.flags {
                        *checked = false;
                    }
                    this.input.update(cx, |input, cx| {
                        input.set_value("", window, cx);
                    });
                    cx.notify();
                } else {
                    this.submitted = true;
                    window.close_dialog(cx);
                }
            }));
        let (inline_submit, dialog_submit) = if self.inline {
            (Some(submit), None)
        } else {
            (None, Some(submit))
        };
        let editor =
            div()
                .flex()
                .flex_col()
                .when(self.inline, |editor| {
                    editor
                        .rounded(colors.radius("md"))
                        .border_1()
                        .border_color(colors.border_strong)
                        .overflow_hidden()
                })
                .child(
                    Textarea::new(&self.input)
                        .aria_label(self.options.placeholder.clone())
                        .when(self.inline, |input| {
                            input
                                .bordered(false)
                                .py(px(12.))
                                .px(px(5.))
                                .min_h(px(112.))
                                .bg(colors.surface)
                        }),
                )
                .child(
                    actions(colors)
                        .when(self.inline, |toolbar| {
                            toolbar
                                .border_t_1()
                                .border_color(colors.border)
                                .bg(colors.surface_raised)
                                .gap_x(px(12.))
                                .py(px(8.))
                                .px(px(10.))
                        })
                        .children(self.options.flags.iter().enumerate().map(
                            |(i, (label, checked))| {
                                if self.inline {
                                    return flag_toggle(i, label, *checked, colors)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.options.flags[i].1 ^= true;
                                            cx.notify();
                                        }))
                                        .into_any_element();
                                }
                                Checkbox::new(("tourney-editor-flag", i))
                                    .text_label(cx, label.clone())
                                    .checked(*checked)
                                    .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                        this.options.flags[i].1 = *checked;
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            },
                        ))
                        .child(
                            muted(format!("{len} / {}", self.options.limit), colors)
                                .text_size(px(11.))
                                .flex_1(),
                        )
                        .children(inline_submit),
                );
        stack(colors)
            .children(
                self.options
                    .help
                    .iter()
                    .map(|help| muted(help.clone(), colors)),
            )
            .child(editor)
            .children(
                self.options
                    .preview
                    .as_ref()
                    .filter(|_| !trimmed.is_empty())
                    .map(|base| {
                        div()
                            .id("tourney-news-editor-preview")
                            .pr(crate::scrollbars::GUTTER)
                            .overflow_y_scrollbar()
                            .max_h(px(192.))
                            .child(
                                panel(colors)
                                    .child(heading(
                                        "preview-heading",
                                        t("tournaments.news.preview"),
                                    ))
                                    .child(rich_document(
                                        "tourney-news-preview-document",
                                        &super::prose::as_typed(trimmed),
                                        base,
                                    )),
                            )
                    }),
            )
            .when(!self.inline, |form| {
                form.child(
                    actions(colors)
                        .justify_end()
                        .child(
                            button(
                                "tourney-editor-close",
                                t(if self.options.preview.is_some() {
                                    "tournaments.news.cancel"
                                } else {
                                    "common.cancel"
                                }),
                            )
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .children(dialog_submit),
                )
            })
    }
}
