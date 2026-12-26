//! Every replay tag in one place, to rename or delete: a port of
//! `ui/src/features/replays/ReplayTagsDialog.tsx`.
//!
//! Tags are written one replay at a time and go wrong the same way (a typo, a
//! tag that outlived its use), so each tag is one row with the number of
//! replays carrying it, and a rename or delete applies to all of them.

use faf_domain::state::settings::REPLAY_TAG_CHARACTER_LIMIT;

use super::*;
use crate::i18n::t_plural;

/// Opens the dialog over the replays view.
pub(super) fn open(core: Entity<Core>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| TagsDialog::new(core, window, cx));
    window.open_dialog(cx, move |dialog, window, _| {
        // `.replay-tags`: `min(560px, 90vw)` inside 24 px of padding.
        let width = (f32::from(window.viewport_size().width) * 0.9).min(560.) + 48.;
        dialog
            .p(px(24.))
            .title(t("replays.tags.title"))
            .width(px(width))
            .footer(
                vault::button("close-replay-tags", "replays.tags.close")
                    .on_click(move |_, window, cx| window.close_dialog(cx)),
            )
            .child(view.clone())
    });
}

/// Each tag once, case-insensitively, in the spelling first seen, sorted;
/// with how many notes carry it. `allReplayTags` in `replayNotes.ts`.
fn tags_with_counts(notes: &[faf_domain::state::settings::ReplayNote]) -> Vec<(String, usize)> {
    let mut by_key: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    for note in notes {
        for tag in &note.tags {
            by_key
                .entry(tag.to_lowercase())
                .or_insert_with(|| (tag.clone(), 0))
                .1 += 1;
        }
    }
    let mut tags: Vec<(String, usize)> = by_key.into_values().collect();
    tags.sort_by_key(|(tag, _)| tag.to_lowercase());
    tags
}

struct TagsDialog {
    core: Entity<Core>,
    tags: Vec<(String, usize)>,
    /// The tag being renamed, and its input.
    editing: Option<String>,
    draft: Entity<InputState>,
    /// The tag whose deletion waits for an answer.
    deleting: Option<String>,
    _subscriptions: [Subscription; 2],
}

impl TagsDialog {
    fn new(core: Entity<Core>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.new(|cx| InputState::new(window, cx));
        let state = cx.subscribe(&core, |this, _, event: &StateChanged, cx| {
            if event.touches(Slice::Settings) {
                this.refresh(cx);
            }
        });
        let enter = cx.subscribe_in(&draft, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.commit(cx);
            }
        });
        let mut dialog = Self {
            core,
            tags: Vec::new(),
            editing: None,
            draft,
            deleting: None,
            _subscriptions: [state, enter],
        };
        dialog.refresh(cx);
        dialog
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.tags = self
            .core
            .read(cx)
            .read(|state| tags_with_counts(&state.settings.social.replay_notes));
        cx.notify();
    }

    fn rename(&self, from: &str, to: &str, cx: &App) {
        self.core
            .read(cx)
            .dispatch(SettingsCommand::RenameReplayTag {
                from: from.to_owned(),
                to: to.to_owned(),
            });
    }

    fn start_editing(&mut self, tag: String, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.update(cx, |input, cx| {
            input.set_value(tag.clone(), window, cx);
            input.focus(window, cx);
        });
        self.editing = Some(tag);
        cx.notify();
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        let Some(from) = self.editing.take() else {
            return;
        };
        let to: String = self
            .draft
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(REPLAY_TAG_CHARACTER_LIMIT)
            .collect();
        if !to.is_empty() && to != from {
            self.rename(&from, &to, cx);
        }
        cx.notify();
    }

    fn count_of(&self, tag: &str) -> usize {
        self.tags
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(tag))
            .map_or(0, |(_, count)| *count)
    }

    /// Asked first, with the number of replays it touches: there is no undo.
    fn delete_prompt(&self, tag: &str, cx: &mut Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let count = self.count_of(tag);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .p(colors.space(3))
            .rounded(colors.radius("md"))
            .border_1()
            .border_color(colors.error.opacity(0.5))
            .bg(colors.surface_raised)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t_args("replays.tags.deleteConfirmTitle", &[("tag", tag)])),
            )
            .child(t_plural(
                "replays.tags.deleteConfirmBody",
                count as i64,
                &[("tag", tag)],
            ))
            .child(
                div()
                    .text_color(colors.color("error-text"))
                    .child(t("replays.tags.deleteConfirmWarning")),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(colors.space(2))
                    .child(
                        vault::button("cancel-tag-delete", "common.cancel").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.deleting = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        vault::button("confirm-tag-delete", "replays.tags.delete")
                            .danger()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(tag) = this.deleting.take() {
                                    // An empty new name removes the tag.
                                    this.rename(&tag, "", cx);
                                }
                                cx.notify();
                            })),
                    ),
            )
    }
}

impl Render for TagsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let rows: Vec<AnyElement> = self
            .tags
            .clone()
            .into_iter()
            .enumerate()
            .map(|(ix, (tag, count))| {
                let editing = self.editing.as_deref() == Some(tag.as_str());
                let name: AnyElement = if editing {
                    Input::new(&self.draft)
                        .small()
                        .min_h(px(32.))
                        .bg(colors.bg)
                        .text_size(crate::text_scale::body())
                        .aria_label(t_args("replays.tags.renameAria", &[("tag", &tag)]))
                        .into_any_element()
                } else {
                    div().truncate().child(tag.clone()).into_any_element()
                };
                let action = if editing {
                    vault::button(("save-tag", ix), "replays.tags.save")
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| this.commit(cx)))
                } else {
                    let edit = tag.clone();
                    vault::button(("rename-tag", ix), "replays.tags.rename").on_click(cx.listener(
                        move |this, _, window, cx| this.start_editing(edit.clone(), window, cx),
                    ))
                };
                let delete = tag.clone();
                div()
                    .id(("replay-tag-row", ix))
                    .role(Role::ListItem)
                    // `.replay-tags-row`: a bordered row, 8 by 12 px inside.
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .py(colors.space(2))
                    .px(colors.space(3))
                    .border_1()
                    .border_color(colors.border)
                    .rounded(colors.radius("md"))
                    .child(div().flex_1().min_w_0().child(name))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(colors.muted)
                            .child(t_plural("replays.tags.games", count as i64, &[])),
                    )
                    .child(action)
                    .child(
                        vault::button(("delete-tag", ix), "replays.tags.delete")
                            .accessibility_label(t_args(
                                "replays.tags.deleteAria",
                                &[("tag", &tag)],
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.deleting = Some(delete.clone());
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        let deleting = self.deleting.clone();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(colors.muted)
                    .child(t("replays.tags.hint")),
            )
            .child(if rows.is_empty() {
                div()
                    .text_color(colors.muted)
                    .child(t("replays.tags.empty"))
                    .into_any_element()
            } else {
                div()
                    .id("replay-tags-list")
                    .role(Role::List)
                    .pr(crate::scrollbars::GUTTER)
                    .flex()
                    .flex_col()
                    .gap(colors.space(1))
                    .children(rows)
                    .into_any_element()
            })
            .when_some(deleting, |node, tag| {
                node.child(self.delete_prompt(&tag, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::tags_with_counts;
    use faf_domain::state::settings::ReplayNote;

    #[test]
    fn tags_are_listed_once_with_their_replay_counts() {
        let note = |tags: &[&str]| ReplayNote {
            replay_id: 1,
            path: None,
            comment: String::new(),
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        };
        let tags = tags_with_counts(&[
            note(&["Lots finals", "casts"]),
            note(&["lots finals"]),
            note(&["Builds"]),
        ]);
        assert_eq!(
            tags,
            vec![
                ("Builds".to_owned(), 1),
                ("casts".to_owned(), 1),
                ("Lots finals".to_owned(), 2),
            ]
        );
    }
}
