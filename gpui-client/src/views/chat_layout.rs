use crate::checkbox::Checkbox;
use faf_domain::state::{ChatStatus, SocialCommand};
use gpui_kit::base::Disableable;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::{
    button::ButtonVariants,
    input::{IndentInline, Input, OutdentInline},
    Sizable,
};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::i18n::{t, t_args, t_count};
use crate::theme::{icon, tokens, Tokens};

use super::emoji::{self, EmojiEntry, EMOJI_COLUMNS};
use super::faf_emoji;
use super::people::clamp_roster_width;
use super::{now_seconds, ChatView};

/// Whether a channel's topic just repeats the channel's own name (`ChatView.tsx`).
fn topic_repeats_name(name: &str, topic: &str) -> bool {
    let bare = |value: &str| value.trim().trim_start_matches('#').to_lowercase();
    bare(topic) == bare(name)
}

impl ChatView {
    fn render_channels(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tokens(cx).clone();
        let tab_stop = self
            .model
            .channels
            .iter()
            .position(|channel| channel.name == self.model.active.name)
            .unwrap_or(0);
        div()
            .id("chat-channel-tabs")
            .role(Role::TabList)
            .aria_label(crate::i18n::label("chat.channels.aria"))
            .flex()
            .items_center()
            .flex_wrap()
            .flex_none()
            .gap(px(4.0))
            .mb(theme.space(3))
            .border_b_1()
            .border_color(theme.border)
            .children(
                self.model
                    .channels
                    .iter()
                    .enumerate()
                    .map(|(index, channel)| {
                        let name = channel.name.clone();
                        let active = channel.name == self.model.active.name;
                        let label = if channel.unread > 0 {
                            format!(
                                "{}, {}",
                                channel.name,
                                t_count("chat.channels.unread", i64::from(channel.unread))
                            )
                        } else {
                            channel.name.clone()
                        };
                        let focus = self.channel_focus[&name]
                            .clone()
                            .tab_stop(index == tab_stop);
                        let leave = t_args("chat.channels.leave", &[("channel", &name)]);
                        let private = !channel.name.starts_with('#');
                        div()
                            .id(("chat-channel", index))
                            .flex()
                            .items_center()
                            .max_w(px(230.0))
                            .h(px(42.0))
                            .mb(px(-1.0))
                            .border_b_2()
                            .border_color(if active {
                                theme.text
                            } else {
                                gpui_kit::transparent_black()
                            })
                            .child(
                                div()
                                    .id(SharedString::from(name.clone()))
                                    .role(Role::Tab)
                                    .aria_selected(active)
                                    .aria_label(label)
                                    .track_focus(&focus)
                                    .h_full()
                                    .min_w_0()
                                    .pl(px(14.0))
                                    .pr(px(if channel.pinned { 14.0 } else { 4.0 }))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight(550.0))
                                    .text_color(if active { theme.text } else { theme.muted })
                                    .cursor_pointer()
                                    .hover(|tab| tab.text_color(theme.text))
                                    .focus_visible(|tab| tab.bg(theme.surface_hover))
                                    .child(
                                        icon(if private { "users" } else { "chat" })
                                            .size(px(15.0))
                                            .flex_none(),
                                    )
                                    .on_key_down(cx.listener(
                                        move |this, event: &KeyDownEvent, window, cx| {
                                            if event.keystroke.modifiers.modified() {
                                                return;
                                            }
                                            let count = this.model.channels.len();
                                            let next = match event.keystroke.key.as_str() {
                                                "left" => (index + count - 1) % count,
                                                "right" => (index + 1) % count,
                                                "home" => 0,
                                                "end" => count - 1,
                                                "enter" | "space" => index,
                                                "delete" => {
                                                    this.leave_channel(index, window, cx);
                                                    cx.stop_propagation();
                                                    return;
                                                }
                                                _ => return,
                                            };
                                            let name = this.model.channels[next].name.clone();
                                            this.channel_focus[&name].focus(window, cx);
                                            this.select_channel(name, cx);
                                            cx.stop_propagation();
                                        },
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_channel(name.clone(), cx)
                                    }))
                                    .child(div().min_w_0().truncate().child(channel.name.clone()))
                                    .when(channel.unread > 0, |tab| {
                                        let mention = channel.mentions > 0;
                                        tab.child(
                                            div()
                                                .flex_none()
                                                .min_w(px(20.0))
                                                .h(px(18.0))
                                                .px(px(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded(theme.radius("sm") - px(2.0))
                                                .bg(if mention {
                                                    theme.accent
                                                } else {
                                                    theme.surface_raised
                                                })
                                                .text_color(if mention {
                                                    theme.accent_contrast
                                                } else {
                                                    theme.muted
                                                })
                                                .text_size(px(11.0))
                                                .child(channel.unread.to_string()),
                                        )
                                    }),
                            )
                            .when(!channel.pinned, |tab| {
                                tab.child(
                                    // The web client's micro-button (`.chat-tab-close`):
                                    // a muted cross that brightens on hover.
                                    div()
                                        .id("chat-channel-leave")
                                        .role(Role::Button)
                                        .aria_label(leave.clone())
                                        .flex_none()
                                        .size(px(22.0))
                                        .mr(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(theme.radius("sm"))
                                        .text_color(theme.muted)
                                        .cursor_pointer()
                                        .hover(|close| {
                                            close.text_color(theme.text).bg(theme.surface_hover)
                                        })
                                        .tooltip(move |window, cx| {
                                            gpui_kit::component::tooltip::Tooltip::new(
                                                leave.clone(),
                                            )
                                            .build(window, cx)
                                        })
                                        .child(icon("close").size(px(11.0)))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.leave_channel(index, window, cx);
                                        })),
                                )
                            })
                    }),
            )
            .child({
                // The web's `ChannelTabs`: the open field's button says the
                // whole action to a screen reader and just "Close" on hover.
                let (label, tooltip) = if self.join_open {
                    ("chat.channels.closeJoinField", "chat.channels.close")
                } else {
                    ("chat.channels.join", "chat.channels.join")
                };
                let toggle = crate::controls::button("chat-join-toggle")
                    .size(px(30.0))
                    .ml(px(4.0))
                    .icon(
                        icon(if self.join_open { "close" } else { "plus" })
                            .size(px(16.0))
                            .text_color(tokens(cx).muted),
                    )
                    .accessibility_label(t(label))
                    .tooltip(t(tooltip))
                    .disabled(self.model.status != ChatStatus::Connected);
                if self.join_open {
                    toggle.secondary()
                } else {
                    toggle.ghost()
                }
                .on_click(cx.listener(|this, _, window, cx| {
                    if this.join_open {
                        this.close_join(window, cx);
                        this.focus_composer(window, cx);
                    } else {
                        this.join_open = true;
                        this.join_input
                            .update(cx, |state, cx| state.focus(window, cx));
                        cx.notify();
                    }
                }))
            })
            .when(self.join_open, |tabs| {
                tabs.child(
                    div().w(px(190.0)).ml(px(4.0)).child(
                        Input::new(&self.join_input)
                            .small()
                            .min_h(px(28.0))
                            .bg(theme.surface)
                            .aria_label(crate::i18n::label("chat.channels.inputAria")),
                    ),
                )
            })
    }

    fn render_header(&self, hide_topic: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tokens(cx).clone();
        let channel = &self.model.active;
        let show_online_count = !channel.name.is_empty()
            && self.model.peer.is_none()
            && (channel.topic.is_empty() || topic_repeats_name(&channel.name, &channel.topic));

        let context_el: Option<AnyElement> = if hide_topic {
            None
        } else if show_online_count {
            let count_text = t_count("chat.header.online", self.model.present_users() as i64);
            Some(
                div()
                    .id("chat-topic-status")
                    .role(Role::Label)
                    .aria_value(count_text.clone())
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(icon("users").size(px(14.0)).text_color(theme.subtle))
                    .child(count_text)
                    .into_any_element(),
            )
        } else {
            let header = if channel.name.is_empty() {
                t(match self.model.status {
                    ChatStatus::Connected => "chat.status.connected",
                    ChatStatus::Connecting => "chat.status.connecting",
                    ChatStatus::Disconnected => "chat.status.disconnected",
                })
            } else if self.model.peer.is_some() {
                t_args("chat.header.privateWith", &[("name", &channel.name)])
            } else {
                channel.topic.clone()
            };
            Some(
                div()
                    .id("chat-topic-status")
                    .role(Role::Label)
                    .aria_value(header.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(header)
                    .into_any_element(),
            )
        };

        div()
            .flex()
            .items_center()
            .flex_wrap()
            .flex_none()
            .min_h(px(30.0))
            .gap(theme.space(2))
            .px(px(2.0))
            .mb(theme.space(2))
            .children(context_el)
            .when(hide_topic, |row| row.child(div().flex_1()))
            .when(self.model.may_edit_topic(), |row| {
                row.child(
                    crate::controls::button("chat-topic-edit")
                        // `.chat-head-button`: 30 px, 12 px text.
                        .xsmall()
                        .h(px(30.0))
                        .px(px(10.0))
                        .icon(icon("edit").size(px(14.0)))
                        .label(crate::i18n::label("chat.topic.edit"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let channel = &this.model.active;
                            crate::views::moderation::open_topic(
                                &this.core,
                                channel.name.clone(),
                                channel.topic.clone(),
                                window,
                                cx,
                            );
                        })),
                )
            })
            .child(
                crate::controls::button("chat-contacts")
                    // `.chat-head-button`: 30 px, 12 px text.
                    .xsmall()
                    .h(px(30.0))
                    .px(px(10.0))
                    .icon(icon("users").size(px(14.0)))
                    .label(crate::i18n::label("contacts.title"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.dispatch(cx, SocialCommand::SetContactsOpen { open: true });
                    })),
            )
            .child(
                crate::controls::button("chat-find")
                    // `.chat-head-button`: 30 px, 12 px text.
                    .xsmall()
                    .h(px(30.0))
                    .px(px(10.0))
                    .icon(icon("search").size(px(14.0)))
                    .label(crate::i18n::label("chat.search.open"))
                    .tooltip(crate::i18n::label("chat.search.shortcut"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_search(window, cx))),
            )
            .child(
                div().text_size(px(12.0)).text_color(theme.muted).child(
                    Checkbox::new("chat-joins-parts")
                        .text_label(cx, t("chat.joinsAndParts"))
                        .checked(self.model.preferences.show_joins_parts)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_joins(cx))),
                ),
            )
    }

    fn render_search(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tokens(cx).clone();
        let counter = if self.query.is_empty() {
            String::new()
        } else if self.matches.is_empty() {
            t("chat.search.noMatches")
        } else {
            t_args(
                "chat.search.counter",
                &[
                    ("current", &(self.match_index + 1).to_string()),
                    ("total", &self.matches.len().to_string()),
                ],
            )
        };
        let none = self.matches.is_empty();
        let tool = |id: &'static str, glyph: &'static str, size: f32| {
            crate::controls::button(id)
                .ghost()
                .size(px(28.))
                .icon(icon(glyph).size(px(size)))
                .text_color(theme.muted)
                .accessibility_label(t(id))
                .tooltip(t(id))
        };
        // A browser's find bar: a small box over the log's top right corner,
        // with the match count inside the field (`.chat-find`).
        div()
            .id("chat-search")
            .role(Role::Search)
            .absolute()
            .top(theme.space(2))
            .right(px(18.))
            .w(px(380.))
            .max_w(relative(0.94))
            .occlude()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(5.))
            .bg(theme.surface_raised)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius("md"))
            .shadow(theme.shadow_medium())
            .child(
                div().flex_1().min_w_0().mr(px(2.)).child(
                    Input::new(&self.search)
                        .small()
                        .min_h(px(30.))
                        .px(px(8.))
                        .gap(px(6.))
                        .bg(theme.bg)
                        .prefix(icon("search").size(px(14.0)).text_color(theme.subtle))
                        .suffix(
                            div()
                                .id("chat-search-count")
                                .role(Role::Status)
                                .aria_label(counter.clone())
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(theme.subtle)
                                .child(counter),
                        )
                        .aria_label(crate::i18n::label("chat.search.placeholder")),
                ),
            )
            // Up for the older match, down for the newer one, as the log runs.
            .child(
                tool("chat.search.previous", "chevronUp", 16.)
                    .disabled(none)
                    .on_click(cx.listener(|this, _, _, cx| this.step_match(true, cx))),
            )
            .child(
                tool("chat.search.next", "chevronDown", 16.)
                    .disabled(none)
                    .on_click(cx.listener(|this, _, _, cx| this.step_match(false, cx))),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(18.))
                    .mx(px(3.))
                    .bg(theme.border),
            )
            .child(
                tool("chat.search.close", "close", 14.)
                    .on_click(cx.listener(|this, _, window, cx| this.close_search(window, cx))),
            )
    }

    fn render_composer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tokens(cx).clone();
        let channel = &self.model.active.name;
        let typists = self
            .model
            .active
            .typists_at(now_seconds(), &self.model.username);
        let typing = match typists.as_slice() {
            [] => None,
            [name] => Some(t_args("chat.typing.one", &[("name", name)])),
            [first, second] => Some(t_args(
                "chat.typing.two",
                &[("first", first), ("second", second)],
            )),
            _ => Some(t_args(
                "chat.typing.many",
                &[("count", &typists.len().to_string())],
            )),
        };
        let emoji_btn = crate::controls::button("chat-emoji")
            .size(px(38.0))
            .icon(icon("smile").size(px(16.0)).text_color(tokens(cx).muted))
            .accessibility_label(crate::i18n::label("chat.emoji.open"))
            .tooltip(crate::i18n::label("chat.emoji.open"))
            .disabled(!self.model.can_send())
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_emoji_picker(window, cx);
                cx.stop_propagation();
            }));
        let emoji_btn = if self.emoji_open {
            emoji_btn.secondary()
        } else {
            emoji_btn
        };

        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(theme.space(1))
            .child(
                div()
                    .id("chat-typing")
                    .role(Role::Status)
                    .aria_label(typing.clone().unwrap_or_default())
                    .h(px(15.0))
                    .mt(px(1.0))
                    .px(theme.space(1))
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(theme.subtle)
                    .truncate()
                    .children(typing),
            )
            .when_some(self.reply.as_ref(), |layout, (_, sender)| {
                layout.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(theme.space(2))
                        .px(theme.space(2))
                        .py(theme.space(1))
                        .rounded(theme.radius("sm"))
                        .bg(theme.surface)
                        .border_l_2()
                        .border_color(theme.accent)
                        .text_size(px(11.0))
                        .text_color(theme.muted)
                        .child(t_args("chat.reply.banner", &[("name", sender)]))
                        .child(
                            crate::controls::button("chat-reply-cancel")
                                .ghost()
                                .small()
                                .label(crate::i18n::label("chat.reply.cancel"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.reply = None;
                                    this.focus_composer(window, cx);
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2))
                    .child(
                        // The input passes Tab on, and unhandled it moves the
                        // focus: taken here only while it completes a name.
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_action(cx.listener(|this, _: &IndentInline, window, cx| {
                                if !this.complete_nick(false, window, cx) {
                                    cx.propagate();
                                }
                            }))
                            .on_action(cx.listener(|this, _: &OutdentInline, window, cx| {
                                if !this.complete_nick(true, window, cx) {
                                    cx.propagate();
                                }
                            }))
                            .child(
                                Input::new(&self.composer)
                                    .min_h(px(38.0))
                                    .bg(theme.surface)
                                    .border_color(theme.border)
                                    .rounded(theme.radius("lg"))
                                    .aria_label(t_args(
                                        "chat.composer.aria",
                                        &[("channel", channel)],
                                    ))
                                    .disabled(!self.model.can_send())
                                    .text_size(px(f32::from(self.model.preferences.font_size))),
                            ),
                    )
                    .child(emoji_btn)
                    .child(
                        crate::controls::button("chat-send")
                            .primary()
                            .h(px(38.0))
                            .label(crate::i18n::label("chat.send"))
                            .disabled(
                                !self.model.can_send()
                                    || self.composer.read(cx).value().trim().is_empty(),
                            )
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }

    fn render_emoji_popover(
        &self,
        window: &Window,
        hide_roster: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.emoji_open {
            return None;
        }
        let theme = tokens(cx).clone();
        let results = emoji::shown_emoji(&self.emoji_query, &self.emoji_folded);
        let searching = !self.emoji_query.trim().is_empty();
        let selected = self.emoji_active.min(results.len().saturating_sub(1));
        let offsets = emoji::group_offsets(&self.emoji_folded);

        let body: AnyElement =
            if searching && results.is_empty() {
                div()
                    .py(theme.space(4))
                    .text_center()
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(crate::i18n::label("chat.emoji.noResults"))
                    .into_any_element()
            } else if searching {
                self.render_emoji_grid(&results, selected, 0, &theme, cx)
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(2))
                    .children(emoji::emoji_groups().iter().enumerate().map(|(ix, group)| {
                        let entries: Vec<&EmojiEntry> = group.emoji.iter().collect();
                        let label = t(group.label);
                        let id = group.id;
                        let folded = self.emoji_folded.contains(&id);
                        div()
                            .id(("chat-emoji-group", ix))
                            .role(Role::Group)
                            .aria_label(label.clone())
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id(("chat-emoji-group-fold", ix))
                                    .role(Role::Button)
                                    .aria_label(label.clone())
                                    .aria_expanded(!folded)
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .py(px(3.0))
                                    .rounded(theme.radius("sm"))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted)
                                    .cursor_pointer()
                                    .hover(|heading| {
                                        heading.text_color(theme.text).bg(theme.surface_hover)
                                    })
                                    .child(
                                        icon(if folded {
                                            "chevronRight"
                                        } else {
                                            "chevronDown"
                                        })
                                        .size(px(12.0))
                                        .text_color(theme.subtle)
                                        .flex_none(),
                                    )
                                    .child(label)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.fold_emoji_group(id, cx)
                                    })),
                            )
                            .when(!folded, |group| {
                                group.child(self.render_emoji_grid(
                                    &entries,
                                    selected,
                                    offsets[ix],
                                    &theme,
                                    cx,
                                ))
                            })
                    }))
                    .into_any_element()
            };

        let right_offset = if hide_roster || self.model.active.name.is_empty() {
            16.0
        } else {
            f32::from(self.roster_width) + 20.0
        };
        let popover_w = (f32::from(window.viewport_size().width) - 32.0).clamp(220.0, 332.0);

        Some(
            div()
                .id("chat-emoji-popover")
                .role(Role::Dialog)
                .aria_label(crate::i18n::label("chat.emoji.title"))
                .absolute()
                .bottom(px(56.0))
                .right(px(right_offset))
                .w(px(popover_w))
                .p(theme.space(2))
                .flex()
                .flex_col()
                .gap(theme.space(2))
                .bg(theme.surface_raised)
                .border_1()
                .border_color(theme.border_strong)
                .rounded(theme.radius("lg"))
                .shadow(theme.popover_shadow())
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let key = event.keystroke.key.as_str();
                    if key == "escape" {
                        this.close_emoji_picker(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    let results = emoji::shown_emoji(&this.emoji_query, &this.emoji_folded);
                    if results.is_empty() {
                        return;
                    }
                    match key {
                        "left" | "right" | "up" | "down" => {
                            let current = this.emoji_active.min(results.len().saturating_sub(1));
                            this.emoji_active = emoji::step_selection(current, key, results.len());
                            cx.notify();
                            cx.stop_propagation();
                        }
                        "enter" => {
                            let idx = this.emoji_active.min(results.len().saturating_sub(1));
                            this.pick_emoji(results[idx].ch, window, cx);
                            cx.stop_propagation();
                        }
                        _ => {}
                    }
                }))
                .child(
                    Input::new(&self.emoji_search)
                        .small()
                        .min_h(px(32.))
                        .px(px(10.))
                        .gap(px(8.))
                        .text_size(crate::text_scale::body())
                        .bg(theme.surface)
                        .border_color(theme.border)
                        .rounded(theme.radius("md"))
                        .prefix(icon("search").size(px(14.0)).text_color(theme.muted))
                        .cleanable(true)
                        .aria_label(crate::i18n::label("chat.emoji.search")),
                )
                .child(
                    div()
                        .id("chat-emoji-scroll")
                        .max_h(px(280.0))
                        .overflow_y_scrollbar()
                        .pr(px(2.0))
                        .child(body),
                )
                .into_any_element(),
        )
    }

    fn render_emoji_grid(
        &self,
        entries: &[&'static EmojiEntry],
        selected: usize,
        offset: usize,
        theme: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div().flex().flex_col().gap(px(2.0)).children(
            entries
                .chunks(EMOJI_COLUMNS)
                .enumerate()
                .map(|(row_ix, chunk)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .children(chunk.iter().enumerate().map(|(col_ix, entry)| {
                            let flat = offset + row_ix * EMOJI_COLUMNS + col_ix;
                            let active = flat == selected;
                            let glyph = entry.ch;
                            let name = entry.name;
                            div()
                                .id(SharedString::from(format!("emoji-tile-{flat}")))
                                .role(Role::Button)
                                .aria_label(name)
                                .w(px(36.0))
                                .h(px(34.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(theme.radius("sm"))
                                .border_1()
                                .border_color(if active {
                                    theme.accent
                                } else {
                                    gpui_kit::transparent_black()
                                })
                                .when(active, |tile| tile.bg(theme.surface_raised))
                                .hover(|tile| tile.bg(theme.surface_hover))
                                .cursor_pointer()
                                .text_size(px(18.0))
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(name)
                                        .build(window, cx)
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.emoji_active = flat;
                                    this.pick_emoji(glyph, window, cx);
                                }))
                                .map(|tile| match faf_emoji::by_code(glyph) {
                                    Some(faf) => tile.child(faf_emoji::picture(faf, 20.0)),
                                    None => tile.child(glyph),
                                })
                        }))
                }),
        )
    }

    fn render_log(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tokens(cx).clone();
        let channel = self.model.active.name.as_str();
        let label = if channel.is_empty() {
            t("chat.messages.log")
        } else {
            t_args("chat.messages.logNamed", &[("channel", channel)])
        };
        let remaining_local = self
            .model
            .visible_messages
            .len()
            .saturating_sub(self.rows.len());
        let has_older = !self.is_filtered() && remaining_local > 0;
        let loading_earlier = self.history_task.is_some() && !self.model.active.history_exhausted;
        let can_load_server = !self.is_filtered() && self.can_load_server_earlier();
        let at_top = self.log.logical_scroll_top().item_ix == 0 || self.rows.is_empty();

        let top_banner: Option<AnyElement> = if !at_top {
            None
        } else if has_older {
            Some(
                older_pill(
                    "chat-load-older",
                    t_args("chat.loadOlder", &[("count", &remaining_local.to_string())]),
                    &theme,
                )
                .on_click(cx.listener(|this, _, window, cx| this.load_earlier(window, cx)))
                .into_any_element(),
            )
        } else if loading_earlier {
            Some(
                div()
                    .id("chat-loading-earlier")
                    .role(Role::Status)
                    .aria_label(crate::i18n::label("chat.loadingEarlier"))
                    .px(theme.space(3))
                    .py(theme.space(1))
                    .rounded(theme.radius("md"))
                    .bg(theme.surface_raised)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.0))
                    .text_color(theme.muted)
                    .child(crate::i18n::label("chat.loadingEarlier"))
                    .into_any_element(),
            )
        } else if can_load_server {
            Some(
                older_pill("chat-load-earlier", t("chat.loadEarlier"), &theme)
                    .on_click(cx.listener(|this, _, window, cx| this.load_earlier(window, cx)))
                    .into_any_element(),
            )
        } else {
            None
        };

        div()
            .id("chat-message-log")
            .role(Role::List)
            .aria_label(label)
            .focusable()
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            // Room under the find box, so it never lies over the first lines
            // (`.chat-messages.is-finding`).
            .pt(px(if self.search_open { 56.0 } else { 14.0 }))
            .pb(px(14.0))
            .px(px(12.0))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius("lg"))
            .overflow_hidden()
            .when_some(top_banner, |log, banner| {
                log.child(
                    div()
                        .flex_none()
                        .flex()
                        .justify_center()
                        .pt(px(8.0))
                        .pb(px(16.0))
                        .child(banner),
                )
            })
            .when(self.rows.is_empty(), |log| {
                log.child(
                    div()
                        .px(theme.space(3))
                        .py(theme.space(2))
                        .text_color(theme.muted)
                        .child(t(if self.model.can_send() {
                            "chat.empty.live"
                        } else {
                            "chat.empty.offline"
                        })),
                )
            })
            .child(
                list(self.log.clone(), cx.processor(Self::render_message))
                    .flex_1()
                    .min_h_0(),
            )
            // The web log shows the browser's scrollbar; GPUI's list has none
            // of its own, and sizes one from the rows it has laid out only.
            .vertical_scrollbar(&self.log_scrollbar)
            .when(self.search_open, |log| log.child(self.render_search(cx)))
            .when(
                !self.log.is_following_tail() && !self.rows.is_empty(),
                |log| {
                    log.child(
                        div()
                            .absolute()
                            .right(theme.space(2))
                            .bottom(theme.space(2))
                            .child(
                                crate::controls::button("chat-jump")
                                    .small()
                                    .label(crate::i18n::label("chat.jumpToLatest"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.log.set_follow_mode(FollowMode::Tail);
                                        cx.notify();
                                    })),
                            ),
                    )
                },
            )
    }
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = tokens(cx).clone();
        let viewport_w = f32::from(window.viewport_size().width);
        // Match `@media (max-width: 900px)` in `shell.css` and `@media (max-width: 700px)`
        // in `chat.css`: tighten page padding below 900 px and hide the roster and topic
        // below 700 px so the conversation keeps the viewport.
        let narrow_window = viewport_w <= 900.0;
        let hide_roster = viewport_w <= 700.0;
        let has_active = !self.model.active.name.is_empty();
        let show_aside = has_active && !hide_roster;
        let emoji_popover = self.render_emoji_popover(window, hide_roster, cx);
        let game_popover = self.render_game_popover(window, cx);
        let rating_popover = self.render_rating_popover(window, cx);
        let map_preview = self.render_map_preview_dialog(window, cx);
        let aside = show_aside.then(|| self.render_aside(cx));
        let resizer = show_aside.then(|| self.render_resize_handle(cx));

        div()
            .relative()
            .size_full()
            .flex()
            .when(narrow_window, |page| page.p(px(22.0)))
            .when(!narrow_window, |page| {
                page.pt(px(28.0)).px(px(28.0)).pb(px(18.0))
            })
            .text_size(px(f32::from(self.model.preferences.font_size)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if this.emoji_open {
                        this.close_emoji_picker(window, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some((origin_x, origin_width)) = this.roster_drag else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.roster_drag = None;
                    let width = this.roster_width;
                    this.commit_roster_width(width, cx);
                    cx.notify();
                    return;
                }
                let next = clamp_roster_width(
                    f32::from(origin_width) + origin_x - f32::from(event.position.x),
                );
                if this.roster_width != next {
                    this.roster_width = next;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.roster_drag.take().is_some() {
                        let width = this.roster_width;
                        this.commit_roster_width(width, cx);
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "f" && (key.modifiers.control || key.modifiers.platform) {
                    this.open_search(window, cx);
                } else if key.key == "escape" && this.map_preview.is_some() {
                    this.close_map_preview(cx);
                } else if key.key == "escape" && this.emoji_open {
                    this.close_emoji_picker(window, cx);
                } else if key.key == "escape" && this.password_game.is_some() {
                    this.close_password(window, cx);
                    this.focus_composer(window, cx);
                    cx.notify();
                } else if key.key == "escape" && this.search_open {
                    this.close_search(window, cx);
                } else if key.key == "escape" && this.join_open {
                    this.close_join(window, cx);
                    this.focus_composer(window, cx);
                } else if key.key == "escape" && this.roster.options_open {
                    this.roster.options_open = false;
                    cx.notify();
                } else {
                    return;
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(self.render_channels(cx))
                            .child(self.render_header(hide_roster, cx))
                            .when(self.password_game.is_some(), |chat| {
                                chat.child(self.render_password(cx))
                            })
                            .when(self.game_notice, |chat| {
                                chat.child(
                                    div()
                                        .id("chat-game-notice")
                                        .role(Role::Status)
                                        .px(theme.space(3))
                                        .py(theme.space(1))
                                        .aria_label(crate::i18n::label("chat.gameLink.unavailable"))
                                        .text_color(theme.color("warn-text"))
                                        .child(crate::i18n::label("chat.gameLink.unavailable")),
                                )
                            })
                            .child(self.render_log(cx))
                            .child(self.render_composer(cx)),
                    )
                    .children(resizer)
                    .children(aside),
            )
            .children(emoji_popover)
            .children(game_popover)
            .children(rating_popover)
            .children(map_preview)
    }
}

/// The earlier-messages control as the web client draws it (its
/// `.chat-older-btn`): a small pill, not a full button.
fn older_pill(id: &'static str, label: String, theme: &Tokens) -> Stateful<Div> {
    let hover = theme.text;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .px(px(12.0))
        .py(px(4.0))
        .rounded(theme.radius("pill"))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.subtle)
        .cursor_pointer()
        .hover(move |pill| pill.text_color(hover))
        .child(label)
}
