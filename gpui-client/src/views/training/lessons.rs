//! Lessons the catalogue holds, started from here with the player's best run
//! kept (`LessonLauncher.tsx`), and the training team as tiles
//! (`TrainerTiles.tsx`).

use faf_domain::state::training::{LessonLaunch, TrainingCommand};
use faf_domain::state::PlayerCardCommand;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{Disableable, Sizable};

use super::model;
use super::*;
use crate::theme::Tokens;

impl TrainingView {
    /// Start, cancel, the outcome of the last run, and the record.
    pub(super) fn lesson_launcher(
        &self,
        resource: &TrainingResource,
        colors: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let launch = &self.training.lesson_launch;
        let mine = model::launch_for(launch, &resource.id);
        let busy = model::lesson_busy(launch);
        let record = self.training.lesson_records.get(&resource.id);
        let id = resource.id.clone();
        let actions = match mine {
            Some(LessonLaunch::Preparing { detail, .. }) => div()
                .id(SharedString::from(format!("training-lesson-status-{id}")))
                .role(Role::Status)
                .flex()
                .flex_wrap()
                .items_center()
                .gap(colors.space(2))
                .child(ui::icon("hourglass", 15.))
                .child(crate::i18n::label("training.lesson.preparing"))
                .when(!detail.is_empty(), |line| {
                    line.child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(detail.clone()),
                    )
                })
                .child(
                    ui::button(
                        SharedString::from(format!("training-lesson-cancel-{id}")),
                        t("common.cancel"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send(TrainingCommand::CancelLessonLaunch, cx)
                    })),
                ),
            _ => div()
                .id(SharedString::from(format!("training-lesson-actions-{id}")))
                .child(
                    ui::button(
                        SharedString::from(format!("training-lesson-start-{id}")),
                        t(if record.is_some() {
                            "training.lesson.again"
                        } else {
                            "training.lesson.start"
                        }),
                    )
                    .primary()
                    .icon(ui::glyph("play"))
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            TrainingCommand::LaunchLesson {
                                resource_id: id.clone(),
                            },
                            cx,
                        )
                    })),
                ),
        };
        let note: Option<(String, bool)> = match mine {
            Some(LessonLaunch::Playing { .. }) => Some((t("training.lesson.playing"), false)),
            Some(LessonLaunch::Failed { reason, .. }) => Some((
                t_args("training.lesson.failed", &[("reason", reason)]),
                true,
            )),
            Some(LessonLaunch::Finished { score: None, .. }) => {
                Some((t("training.lesson.quit"), false))
            }
            _ => None,
        };
        let record_lines: Vec<(String, bool)> = match record {
            None => vec![(t("training.lesson.notPlayed"), true)],
            Some(record) => {
                let line = |key: &str, score: &faf_domain::state::training::LessonScore| {
                    t_args(
                        key,
                        &[
                            ("stars", &score.stars.to_string()),
                            ("max", &score.max_stars.to_string()),
                            ("time", &model::lesson_time(score.seconds)),
                        ],
                    )
                };
                let mut lines = vec![(line("training.lesson.best", &record.best), false)];
                if record.best != record.last {
                    lines.push((line("training.lesson.last", &record.last), true));
                }
                lines.push((
                    t_count("training.lesson.runs", i64::from(record.runs)),
                    true,
                ));
                lines
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .min_w(px(200.))
            .child(actions)
            .when_some(note, |launcher, (note, error)| {
                launcher.child(
                    div()
                        .id(SharedString::from(format!(
                            "training-lesson-note-{}",
                            resource.id
                        )))
                        .role(if error { Role::Alert } else { Role::Status })
                        .text_size(px(12.))
                        .text_color(if error {
                            colors.color("error-text")
                        } else {
                            colors.muted
                        })
                        .child(note),
                )
            })
            .children(record_lines.into_iter().map(|(line, secondary)| {
                div()
                    .text_size(px(12.))
                    .text_color(if secondary { colors.muted } else { colors.text })
                    .child(line)
            }))
    }

    pub(super) fn lessons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let lessons: Vec<TrainingResource> = self
            .training
            .resources
            .iter()
            .filter(|entry| entry.lesson_package().is_some())
            .cloned()
            .collect();
        if lessons.is_empty() {
            let mut actions = vec![ui::button(
                "training-lessons-library",
                t("training.lessons.soonLibrary"),
            )
            .primary()
            .on_click(
                cx.listener(|this, _, window, cx| this.set_section(Section::Library, window, cx)),
            )
            .into_any_element()];
            let wiki = self.training.links.wiki_url.clone();
            if !wiki.is_empty() {
                actions.push(
                    ui::button("training-lessons-wiki", t("training.lessons.wiki"))
                        .icon(ui::glyph("external"))
                        .on_click(move |_, _, cx| Self::open_url(&wiki, cx))
                        .into_any_element(),
                );
            }
            return ui::empty_panel(
                "training-lessons-soon",
                "play",
                t("training.lessons.soon"),
                Some(t("training.lessons.soonLead")),
                actions,
                &colors,
            )
            .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(colors.muted)
                    .child(crate::i18n::label("training.lessons.lead")),
            )
            .children(lessons.iter().map(|lesson| {
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(colors.space(4))
                    .p(colors.space(3))
                    .bg(colors.surface)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("lg"))
                    .child(div().w(px(200.)).flex_none().child(cards::art(
                        SharedString::from(format!("training-lesson-art-{}", lesson.id)),
                        lesson,
                        false,
                        None,
                        &self.clipped_art,
                        &colors,
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(colors.space(2))
                            .flex_1()
                            .min_w(px(200.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(lesson.title.clone()),
                            )
                            .when(!lesson.summary.is_empty(), |copy| {
                                copy.child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(colors.muted)
                                        .child(lesson.summary.clone()),
                                )
                            })
                            .child(
                                ui::button(
                                    SharedString::from(format!(
                                        "training-lesson-details-{}",
                                        lesson.id
                                    )),
                                    t("training.lesson.details"),
                                )
                                .icon(ui::glyph("info"))
                                .on_click({
                                    let select = self.select(lesson);
                                    move |_, window, cx| select(window, cx)
                                }),
                            ),
                    )
                    .child(self.lesson_launcher(lesson, &colors, cx))
            }))
            .into_any_element()
    }

    pub(super) fn trainers(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let discord = self.training.links.discord_url.clone();
        let discord_button = |id: &'static str| {
            let discord = discord.clone();
            ui::button(id, t("training.trainers.openDiscord"))
                .icon(ui::glyph("discord"))
                .on_click(move |_, _, cx| Self::open_url(&discord, cx))
        };
        if self.training.trainers.is_empty() {
            let loading = self.loading();
            let actions = if !loading && !discord.is_empty() {
                vec![discord_button("training-trainers-discord")
                    .primary()
                    .into_any_element()]
            } else {
                Vec::new()
            };
            return ui::empty_panel(
                "training-trainers-empty",
                "users",
                if loading {
                    t("training.loading")
                } else {
                    t("training.trainers.emptyTitle")
                },
                (!loading).then(|| {
                    t(if discord.is_empty() {
                        "training.trainers.empty"
                    } else {
                        "training.trainers.emptyDiscord"
                    })
                }),
                actions,
                &colors,
            )
            .into_any_element();
        }
        // As many as fit at the web client's 280 px track, on any window.
        let columns = (((Self::workspace_width(window, cx) + 12.) / 292.) as usize).max(1);
        let tiles = self
            .training
            .trainers
            .iter()
            .map(|trainer| {
                let band =
                    model::band(trainer.rating_min, trainer.rating_max).map(|band| match band {
                        model::Band::UpTo(max) => {
                            t_args("training.trainers.band.upTo", &[("max", &max.to_string())])
                        }
                        model::Band::From(min) => {
                            t_args("training.trainers.band.from", &[("min", &min.to_string())])
                        }
                        model::Band::Between(min, max) => t_args(
                            "training.trainers.band.between",
                            &[("min", &min.to_string()), ("max", &max.to_string())],
                        ),
                    });
                let focus = if trainer.focus.is_empty() {
                    band
                } else {
                    Some(trainer.focus.clone())
                };
                let mut meta = Vec::new();
                if !trainer.topics.is_empty() {
                    meta.push((
                        t("training.trainers.topics"),
                        trainer
                            .topics
                            .iter()
                            .map(|topic| t(&model::topic_key(*topic)))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ));
                }
                if !trainer.game_modes.is_empty() {
                    meta.push((t("training.trainers.modes"), trainer.game_modes.join(", ")));
                }
                if !trainer.languages.is_empty() {
                    meta.push((
                        t("training.trainers.languages"),
                        trainer.languages.join(", "),
                    ));
                }
                // The labels as wide as the longest of them, the values in line.
                let label_width = meta
                    .iter()
                    .map(|(label, _)| label.chars().count())
                    .max()
                    .unwrap_or_default() as f32
                    * 9.;
                let avatar = model::https_url(&trainer.avatar_url);
                let copied = self.copied_handle.as_deref() == Some(trainer.id.as_str());
                let handle_label = t_args(
                    "training.trainers.copyHandle",
                    &[("handle", &trainer.discord)],
                );
                let (id, handle) = (trainer.id.clone(), trainer.discord.clone());
                let profile = (trainer.faf_id, trainer.name.clone());
                div()
                    .id(SharedString::from(format!(
                        "training-trainer-{}",
                        trainer.id
                    )))
                    .flex()
                    .flex_col()
                    .gap(colors.space(3))
                    .min_w_0()
                    .px(colors.space(4))
                    .pt(px(18.))
                    .pb(px(14.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(
                            colors.surface.blend(colors.surface_raised.opacity(0.65)),
                            0.,
                        ),
                        linear_color_stop(colors.surface, 0.7),
                    ))
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("lg"))
                    .hover(|tile| {
                        tile.border_color(colors.border_strong)
                            .shadow(colors.shadow_medium())
                    })
                    .when(!trainer.accepting, |tile| tile.opacity(0.72))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(3))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(52.))
                                    .h(px(32.))
                                    .p(px(5.))
                                    .bg(colors.surface_raised)
                                    .border_1()
                                    .border_color(colors.border)
                                    .when(avatar.is_none(), |plate| plate.border_dashed())
                                    .rounded(colors.radius("sm"))
                                    .when_some(avatar, |plate, url| {
                                        plate.child(crate::avatar::avatar(url, 40., 20.))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight(650.))
                                            .line_height(relative(1.25))
                                            .child(trainer.name.clone()),
                                    )
                                    .when(!trainer.role.is_empty(), |ident| {
                                        ident.child(
                                            div()
                                                .text_size(px(11.))
                                                .font_weight(FontWeight(650.))
                                                .text_color(colors.color("rating"))
                                                .child(trainer.role.to_uppercase()),
                                        )
                                    }),
                            ),
                    )
                    .when_some(focus, |tile, focus| {
                        tile.child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(focus),
                        )
                    })
                    .when(!trainer.note.is_empty(), |tile| {
                        tile.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(colors.muted)
                                .child(trainer.note.clone()),
                        )
                    })
                    .when(!meta.is_empty(), |tile| {
                        tile.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.))
                                .pt(colors.space(3))
                                .border_t_1()
                                .border_color(colors.border)
                                .children(meta.into_iter().map(|(label, value)| {
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap(colors.space(3))
                                        .text_size(px(12.))
                                        .child(
                                            div()
                                                .w(px(label_width))
                                                .flex_none()
                                                .whitespace_nowrap()
                                                .text_size(px(11.))
                                                .font_weight(FontWeight(650.))
                                                .text_color(colors.subtle)
                                                .child(label.to_uppercase()),
                                        )
                                        .child(div().flex_1().min_w_0().child(value))
                                })),
                        )
                    })
                    .when(!trainer.accepting, |tile| {
                        tile.child(
                            div()
                                .text_size(px(11.))
                                .text_color(colors.muted)
                                .child(crate::i18n::label("training.trainers.paused")),
                        )
                    })
                    .child(
                        div()
                            .mt_auto()
                            .pt(colors.space(3))
                            .border_t_1()
                            .border_color(colors.border)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(colors.space(2))
                            .when(profile.0.is_some(), |footer| {
                                let (player_id, login) = profile.clone();
                                footer.child(
                                    ui::button(
                                        SharedString::from(format!(
                                            "training-trainer-profile-{}",
                                            trainer.id
                                        )),
                                        t("training.trainers.profile"),
                                    )
                                    .icon(ui::glyph("users"))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.send(
                                                PlayerCardCommand::Open {
                                                    player_id,
                                                    login: login.clone(),
                                                },
                                                cx,
                                            )
                                        },
                                    )),
                                )
                            })
                            .when(!handle.is_empty(), |footer| {
                                // Kept together when the footer wraps.
                                let discord = div()
                                    .flex()
                                    .items_center()
                                    .gap(colors.space(1))
                                    .min_w_0()
                                    .child(ui::icon("chat", 13.).text_color(colors.muted))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "training-trainer-handle-{id}"
                                            )))
                                            .aria_label(crate::i18n::label(
                                                "training.trainers.discordHandle",
                                            ))
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.))
                                            .text_color(colors.muted)
                                            .child(handle.clone()),
                                    )
                                    .child(
                                        ui::icon_button(
                                            SharedString::from(format!(
                                                "training-trainer-copy-{id}"
                                            )),
                                            if copied { "check" } else { "copy" },
                                            handle_label,
                                        )
                                        .small()
                                        .size(px(26.))
                                        .on_click(
                                            cx.listener({
                                                let (id, handle) = (id.clone(), handle.clone());
                                                move |this, _, _, cx| {
                                                    this.copy_handle(id.clone(), handle.clone(), cx)
                                                }
                                            }),
                                        ),
                                    )
                                    .when(copied, |footer| {
                                        footer.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "training-trainer-copied-{id}"
                                                )))
                                                .role(Role::Status)
                                                .text_size(px(12.))
                                                .text_color(colors.color("ok-text"))
                                                .child(crate::i18n::label(
                                                    "training.trainers.copied",
                                                )),
                                        )
                                    });
                                footer.child(discord)
                            }),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                ui::section_head(t("training.trainers.title"), &colors)
                    .when(!discord.is_empty(), |head| {
                        head.child(discord_button("training-trainers-open-discord"))
                    }),
            )
            .child(Self::grid(columns, tiles, &colors))
            .into_any_element()
    }
}
