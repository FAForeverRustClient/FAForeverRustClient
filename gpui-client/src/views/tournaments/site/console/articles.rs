//! The console's FAQ / Rules article list and Markdown editor.

use crate::menu::AccessibleMenu;
use gpui_kit::component::scroll::ScrollableElement;
use std::io::Read;
use std::time::Duration;

use faf_domain::state::tourney::AdminArticle;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::menu::PopupMenuItem;

use super::*;

const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

impl SitePages {
    pub(super) fn console_articles(
        &self,
        data: &SiteAdminData,
        base: &str,
        busy: bool,
        cx: &App,
    ) -> Div {
        let colors = tokens(cx);
        let articles = Rc::new(data.articles.clone());
        let active: Vec<_> = articles
            .iter()
            .filter(|article| !article.archived)
            .collect();
        let archived: Vec<_> = articles.iter().filter(|article| article.archived).collect();
        let top: Vec<_> = active
            .iter()
            .filter(|article| article.parent_id.is_none())
            .copied()
            .collect();
        let ordered = top
            .iter()
            .flat_map(|article| {
                std::iter::once(*article).chain(
                    active
                        .iter()
                        .filter(|child| child.parent_id.as_deref() == Some(article.id.as_str()))
                        .copied(),
                )
            })
            .chain(
                active
                    .iter()
                    .filter(|article| {
                        article
                            .parent_id
                            .as_ref()
                            .is_some_and(|id| !top.iter().any(|top| &top.id == id))
                    })
                    .copied(),
            );
        let new = article_button(
            "tournament-article-new",
            "tournaments.console.newArticle",
            None,
            &articles,
            base,
            &self.core,
        )
        .primary();
        column(colors)
            .child(
                panel(colors)
                    .child(
                        actions(colors)
                            .child(heading(t("tournaments.console.articlesTitle")))
                            .child(badge(active.len().to_string(), colors))
                            .child(div().flex_1())
                            .child(new),
                    )
                    .when(active.is_empty(), |panel| {
                        panel.child(muted(t("tournaments.console.articlesNone"), colors))
                    })
                    .children(
                        ordered.map(|article| {
                            self.article_row(article, &articles, base, busy, colors)
                        }),
                    ),
            )
            .when(!archived.is_empty(), |page| {
                page.child(
                    panel(colors)
                        .child(
                            actions(colors)
                                .child(heading(t("tournaments.console.archivedArticles")))
                                .child(badge(archived.len().to_string(), colors)),
                        )
                        .child(muted(t("tournaments.console.archivedArticlesHint"), colors))
                        .children(archived.into_iter().map(|article| {
                            self.article_row(article, &articles, base, busy, colors)
                        })),
                )
            })
    }

    fn article_row(
        &self,
        article: &AdminArticle,
        articles: &Rc<Vec<AdminArticle>>,
        base: &str,
        busy: bool,
        colors: &Tokens,
    ) -> Div {
        let id = article.id.clone();
        row(colors)
            .when(article.parent_id.is_some(), |row| row.pl(colors.space(3)))
            .child(
                column(colors)
                    .gap(colors.space(1))
                    .min_w(px(180.))
                    .flex_1()
                    .child(
                        actions(colors)
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(article.title.clone()),
                            )
                            .when(article.parent_id.is_some(), |row| {
                                row.child(badge(t("tournaments.console.subPage"), colors))
                            }),
                    )
                    .child(muted(
                        t_args(
                            "tournaments.console.updated",
                            &[("when", &date(article.updated_at, true)), ("id", &id)],
                        ),
                        colors,
                    )),
            )
            .child(article_button(
                scoped_id("tournament-article-edit", &id),
                "tournaments.maps.edit",
                Some(article.clone()),
                articles,
                base,
                &self.core,
            ))
            .child(if article.archived {
                let core = self.core.clone();
                button(
                    scoped_id("tournament-article-restore", &id),
                    t("tournaments.console.restore"),
                )
                .disabled(busy)
                .on_click(move |_, _, cx| {
                    site_write(
                        &core,
                        SiteWrite::ArticleArchive {
                            id: id.clone(),
                            restore: true,
                        },
                        cx,
                    )
                })
            } else {
                confirmation(
                    scoped_id("tournament-article-archive", &id),
                    "tournaments.console.archive",
                    t("tournaments.console.archiveArticleConfirm"),
                    SiteWrite::ArticleArchive { id, restore: false },
                    busy,
                    &self.core,
                )
            })
    }
}

fn article_button(
    id: impl Into<ElementId>,
    label: &'static str,
    article: Option<AdminArticle>,
    articles: &Rc<Vec<AdminArticle>>,
    base: &str,
    core: &Entity<Core>,
) -> Button {
    let (articles, base, core) = (articles.clone(), base.to_owned(), core.clone());
    button(id, t(label)).on_click(move |_, window, cx| {
        let form = cx.new(|cx| {
            ArticleForm::new(
                article.as_ref(),
                articles.clone(),
                base.clone(),
                core.clone(),
                window,
                cx,
            )
        });
        let title = t(if article.is_some() {
            "tournaments.console.editArticle"
        } else {
            "tournaments.console.newArticle"
        });
        window.open_dialog(cx, move |dialog, window, cx| {
            crate::controls::dialog_frame(dialog, cx)
                .title(title.clone())
                .width(window.viewport_size().width.min(px(1120.)) - px(32.))
                .child(form.clone())
        });
    })
}

struct ArticleForm {
    core: Entity<Core>,
    base: String,
    id: Option<String>,
    parent: Option<String>,
    parents: Vec<(String, String)>,
    has_children: bool,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    upload: Option<Option<String>>,
    upload_deadline: Task<()>,
    upload_failed: bool,
    selecting_file: bool,
    file_task: Task<()>,
    _subscriptions: [Subscription; 3],
}

impl ArticleForm {
    fn new(
        article: Option<&AdminArticle>,
        articles: Rc<Vec<AdminArticle>>,
        base: String,
        core: Entity<Core>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = article.map(|article| article.id.clone());
        let has_children = id.as_ref().is_some_and(|id| {
            articles
                .iter()
                .any(|article| article.parent_id.as_ref() == Some(id))
        });
        let parents = articles
            .iter()
            .filter(|article| {
                article.parent_id.is_none() && !article.archived && Some(&article.id) != id.as_ref()
            })
            .map(|article| (article.id.clone(), article.title.clone()))
            .collect();
        let parent = article.and_then(|article| article.parent_id.clone());
        let title = line(
            article.map_or("", |article| &article.title),
            None,
            window,
            cx,
        );
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(12)
                .placeholder(t("tournaments.console.bodyPlaceholder"))
                .default_value(article.map_or("", |article| &article.body))
        });
        let title_changed = cx.subscribe_in(&title, window, |_, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let body_changed = cx.subscribe_in(&body, window, |_, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let state = cx.subscribe_in(
            &core,
            window,
            |this, _, event: &StateChanged, window, cx| {
                if event.touches(Slice::Tourney) {
                    this.receive_upload(window, cx);
                    cx.notify();
                }
            },
        );
        Self {
            core,
            base,
            id,
            parent,
            parents,
            has_children,
            title,
            body,
            upload: None,
            upload_deadline: Task::ready(()),
            upload_failed: false,
            selecting_file: false,
            file_task: Task::ready(()),
            _subscriptions: [title_changed, body_changed, state],
        }
    }

    fn wrap(&self, before: &str, after: &str, window: &mut Window, cx: &mut App) {
        self.body.update(cx, |body, cx| {
            let selection = body.selected_text();
            let insert = format!("{before}{selection}{after}");
            body.replace(insert, window, cx);
            body.focus(window, cx);
        });
    }

    fn upload(&mut self, format: ImageFormat, bytes: &[u8], cx: &mut Context<Self>) {
        if self.upload.is_some() || busy(&self.core, cx) {
            return;
        }
        if bytes.is_empty()
            || bytes.len() > MAX_IMAGE_BYTES
            || !(matches!(
                format,
                ImageFormat::Png
                    | ImageFormat::Jpeg
                    | ImageFormat::Webp
                    | ImageFormat::Gif
                    | ImageFormat::Bmp
            ))
        {
            self.upload_failed = true;
            cx.notify();
            return;
        }
        self.upload_failed = false;
        self.upload = Some(
            self.core
                .read(cx)
                .read(|state| state.tourney.site.article_image.clone()),
        );
        self.upload_deadline = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(25))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.upload.take().is_some() {
                    this.upload_failed = true;
                    cx.notify();
                }
            });
        });
        site_write(
            &self.core,
            SiteWrite::ArticleImage {
                data_url: format!(
                    "data:{};base64,{}",
                    format.mime_type(),
                    encode_base64(bytes)
                ),
            },
            cx,
        );
        cx.notify();
    }

    fn receive_upload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(previous) = &self.upload else {
            return;
        };
        let (path, failed) = self.core.read(cx).read(|state| {
            let tourney = &state.tourney;
            (
                tourney
                    .site
                    .article_image
                    .as_ref()
                    .filter(|next| Some(*next) != previous.as_ref())
                    .cloned(),
                tourney.action_error.as_ref().is_some_and(|failure| {
                    matches!(
                        failure.action,
                        faf_domain::state::tourney::TourneyAction::SiteWriting
                    )
                }),
            )
        });
        if let Some(path) = path {
            self.upload = None;
            self.upload_deadline = Task::ready(());
            self.body.update(cx, |body, cx| {
                body.insert(format!("\n![image]({path})\n"), window, cx);
            });
        } else if failed {
            self.upload = None;
            self.upload_deadline = Task::ready(());
            self.upload_failed = true;
        }
    }

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("tournaments.console.image").into()),
        });
        self.selecting_file = true;
        cx.notify();
        self.file_task = cx.spawn_in(window, async move |this, cx| {
            let path = selected
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|mut files| files.pop());
            let image = match path {
                Some(path) => Some(
                    cx.background_executor()
                        .spawn(async move { load_image(&path) })
                        .await,
                ),
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                this.selecting_file = false;
                match image {
                    Some(Some((format, bytes))) => this.upload(format, &bytes, cx),
                    Some(None) => this.upload_failed = true,
                    None => {}
                }
                cx.notify();
            });
        });
    }
}

impl Render for ArticleForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let label = t("tournaments.console.parent");
        let current = self
            .parent
            .as_ref()
            .and_then(|id| self.parents.iter().find(|(key, _)| key == id))
            .map_or_else(
                || t("tournaments.console.topLevel"),
                |(_, title)| title.clone(),
            );
        let options = std::iter::once((None, t("tournaments.console.topLevel")))
            .chain(
                self.parents
                    .iter()
                    .map(|(id, title)| (Some(id.clone()), title.clone())),
            )
            .collect::<Vec<_>>();
        let weak = cx.weak_entity();
        let parent = button("tournament-article-parent", current)
            .disabled(self.has_children)
            .accessible_menu(move |mut menu, _, _| {
                for (parent, title) in &options {
                    let (weak, parent) = (weak.clone(), parent.clone());
                    menu =
                        menu.item(PopupMenuItem::new(title.clone()).on_click(move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.parent = parent.clone();
                                cx.notify();
                            });
                        }));
                }
                menu
            });
        let body = self.body.read(cx).value().to_string();
        let disabled = busy(&self.core, cx) || self.upload.is_some() || self.selecting_file;
        let paste = cx.weak_entity();
        let article_editor = column(&colors)
            .gap(colors.space(2))
            .min_w_0()
            .flex_1()
            .child(heading(t("tournaments.console.body")))
            .child(
                actions(&colors)
                    .children(
                        [
                            ("B", "**", "**"),
                            ("I", "*", "*"),
                            ("U", "__", "__"),
                            ("H1", "# ", ""),
                            ("H2", "## ", ""),
                            ("tournaments.console.list", "- ", ""),
                            ("tournaments.console.link", "[", "](https://)"),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(index, (label, before, after))| {
                            button(
                                ("tournament-article-format", index),
                                if label.contains('.') {
                                    t(label)
                                } else {
                                    label.to_owned()
                                },
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.wrap(before, after, window, cx);
                                },
                            ))
                        }),
                    )
                    .child(
                        button("tournament-article-image", t("tournaments.console.image"))
                            .disabled(disabled)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.pick_file(window, cx)),
                            ),
                    ),
            )
            .child(
                Textarea::new(&self.body)
                    .bg(colors.bg)
                    .aria_label(t("tournaments.console.body"))
                    .on_paste(move |clipboard, _, cx| {
                        let Some(image) =
                            clipboard.entries().iter().find_map(|entry| match entry {
                                ClipboardEntry::Image(image) => Some(image),
                                _ => None,
                            })
                        else {
                            return false;
                        };
                        let _ = paste
                            .update(cx, |this, cx| this.upload(image.format, &image.bytes, cx));
                        true
                    }),
            )
            .child(muted(t("tournaments.console.bodyHint"), &colors))
            .when(self.upload_failed, |column| {
                column.child(
                    div()
                        .text_color(colors.color("error-text"))
                        .child(crate::i18n::t_count("tournaments.form.imagesFailed", 1)),
                )
            });
        let preview = panel(&colors)
            .flex_1()
            .min_w_0()
            .child(heading(t("tournaments.console.preview")))
            .child(
                div()
                    .id("tournament-article-preview-scroll")
                    .pr(crate::scrollbars::GUTTER)
                    .max_h(px(360.))
                    .overflow_y_scrollbar()
                    .child(rich_document(
                        "tournament-article-preview",
                        &body,
                        &self.base,
                    )),
            );
        div()
            .id("tournament-article-editor")
            .overflow_y_scrollbar()
            .max_h((window.viewport_size().height - px(158.)).max(px(120.)))
            .child(
                column(&colors)
                    .child(field(
                        t("tournaments.console.articleTitle"),
                        Input::new(&self.title)
                            .bg(colors.bg)
                            .aria_label(t("tournaments.console.articleTitle")),
                        &colors,
                    ))
                    .child(field(label, parent, &colors))
                    .child(
                        div()
                            .flex()
                            .when(window.viewport_size().width < px(850.), |body| {
                                body.flex_col()
                            })
                            .gap(colors.space(3))
                            .child(article_editor)
                            .child(preview),
                    )
                    .child(
                        actions(&colors)
                            .justify_end()
                            .child(
                                button("tournament-article-cancel", t("common.cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                button("tournament-article-save", t("tournaments.ffa.save"))
                                    .primary()
                                    .disabled(
                                        disabled || self.title.read(cx).value().trim().is_empty(),
                                    )
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let title: String = this
                                            .title
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .chars()
                                            .take(120)
                                            .collect();
                                        if title.is_empty()
                                            || this.upload.is_some()
                                            || busy(&this.core, cx)
                                        {
                                            return;
                                        }
                                        site_write(
                                            &this.core,
                                            SiteWrite::ArticleSave {
                                                id: this.id.clone(),
                                                title,
                                                body: this
                                                    .body
                                                    .read(cx)
                                                    .value()
                                                    .chars()
                                                    .take(20_000)
                                                    .collect(),
                                                parent_id: this.parent.clone(),
                                            },
                                            cx,
                                        );
                                        window.close_dialog(cx);
                                    })),
                            ),
                    ),
            )
    }
}

fn load_image(path: &std::path::Path) -> Option<(ImageFormat, Vec<u8>)> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take((MAX_IMAGE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return None;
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
        return None;
    };
    Some((format, bytes))
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let [first, second, third] = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let write = |bits| char::from(TABLE[usize::from(bits)]);
        encoded.push(write(first >> 2));
        encoded.push(write((first & 3) << 4 | second >> 4));
        encoded.push(if chunk.len() > 1 {
            write((second & 15) << 2 | third >> 6)
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            write(third & 63)
        } else {
            '='
        });
    }
    encoded
}
