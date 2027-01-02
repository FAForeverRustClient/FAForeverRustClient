use super::*;

/// Picks a friend to search for, beside the choice of whose replays to show.
pub(super) fn trigger(cx: &mut Context<ReplaysView>) -> AnyElement {
    vault::button("replays-friends", "replays.search.friends")
        .h(vault::FIELD_HEIGHT)
        .icon(crate::theme::icon("users").size(px(15.)))
        .tooltip(t("replays.search.friendsHint"))
        .on_click(cx.listener(|view, _, window, cx| Picker::open(view, window, cx)))
        .into_any_element()
}

struct Picker {
    core: Entity<Core>,
    parent: WeakEntity<ReplaysView>,
    current: String,
    search: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

impl Picker {
    fn open(view: &ReplaysView, window: &mut Window, cx: &mut Context<ReplaysView>) {
        let parent = cx.weak_entity();
        let core = view.core.clone();
        let current = view.online_form.player(cx);
        let picker = cx.new(|cx| {
            let search = vault::input(window, cx, "replays.search.friendsFilter", "");
            let input = cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify());
            let social = cx.subscribe(&core, |_, _, event: &StateChanged, cx| {
                if event.touches(Slice::Social) {
                    cx.notify();
                }
            });
            Self {
                core,
                parent,
                current,
                search,
                _subscriptions: [input, social],
            }
        });
        window.open_dialog(cx, move |dialog, window, _| {
            let picker = picker.clone();
            dialog
                .title(t("replays.search.friends"))
                .width((window.viewport_size().width - px(32.)).clamp(px(240.), px(420.)))
                .content(move |body, _, _| body.child(picker.clone()))
        });
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut names = self
            .core
            .read(cx)
            .read(|state| state.social.friends.clone());
        let count = names.len();
        let query = self.search.read(cx).value().trim().to_lowercase();
        names.retain(|name| name.to_lowercase().contains(&query));
        names.sort_by_cached_key(|name| name.to_lowercase());
        let parent = self.parent.clone();
        let current = self.current.to_lowercase();
        let theme = tokens(cx);
        let len = names.len();
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2))
            .when(count > 8, |node| {
                node.child(
                    Input::new(&self.search)
                        .small()
                        .min_h(px(32.))
                        .bg(theme.bg)
                        .aria_label(t("replays.search.friendsFilter")),
                )
            })
            .child(if len == 0 {
                div()
                    .text_color(theme.muted)
                    .child(t(if count == 0 {
                        "replays.search.friendsEmpty"
                    } else {
                        "replays.search.friendsNoMatch"
                    }))
                    .into_any_element()
            } else {
                crate::scrollbars::uniform(
                    uniform_list("replays-friend-options", len, move |range, _, _| {
                        names[range]
                            .iter()
                            .map(|name| {
                                let name = name.clone();
                                let parent = parent.clone();
                                crate::controls::button(SharedString::from(name.clone()))
                                    .h(px(36.))
                                    .w_full()
                                    .label(name.clone())
                                    .selected(name.to_lowercase() == current)
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        let _ = parent.update(cx, |view, cx| {
                                            if !view.ensure_valid_online_search(cx) {
                                                return;
                                            }
                                            let mut query = view.online_draft(cx);
                                            query.player.clone_from(&name);
                                            query.exact_player = true;
                                            query.after = filters::near_date(365);
                                            view.online_form.sync_online(&query, window, cx);
                                            view.run_search(cx);
                                        });
                                    })
                            })
                            .collect::<Vec<_>>()
                    })
                    .h(px(36. * len.min(8) as f32)),
                    None,
                )
                .with_gutter()
                .into_any_element()
            })
    }
}
