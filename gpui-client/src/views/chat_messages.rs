use crate::menu::AccessibleMenu;
use std::{cell::OnceCell, collections::HashMap, ops::Range, rc::Rc, sync::LazyLock};

use faf_domain::protocol::{deep_link::parse_deep_link, markup};
use faf_domain::state::{ChatCommand, ChatMessage, ChatMessageKind, NavCommand};
use gpui_kit::base::Disableable;
use gpui_kit::base::SelectableText;
use gpui_kit::component::{
    button::ButtonVariants,
    menu::{ContextMenuExt, PopupMenuItem},
    Sizable,
};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::datetime;
use crate::i18n::{t, t_args};
use crate::theme::{icon, tokens, Tokens};

use super::faf_emoji::{self, EmojiLine, EmojiText};
use super::model::{now_seconds, ChatModel};
use super::people::{configured_color, nickname_color, player_menu};
use super::ChatView;

const EMOTICONS: &str = include_str!("../../../ui/src/shared/chatEmoticons.ts");

/// The height of a FAF emoji on a reaction, as the web client draws a faction.
const REACTION: f32 = 18.0;

/// Five minutes, matching `CONTINUATION_SECONDS` in `messageFilters.ts`.
const CONTINUATION_SECONDS: i64 = 5 * 60;

static ALIASES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    // The quoted literals in each group start with its display glyph.
    let Some((_, groups)) = EMOTICONS.split_once("const GROUPS:") else {
        return HashMap::new();
    };
    let Some((groups, _)) = groups.split_once("const GLYPHS") else {
        return HashMap::new();
    };
    groups
        .split("],")
        .flat_map(|group| {
            let mut fields = literals(group);
            let glyph = fields.next().unwrap_or_default();
            fields.map(move |alias| (alias, glyph))
        })
        .collect()
});

static QUICK_REACTIONS: LazyLock<Vec<&str>> = LazyLock::new(|| {
    EMOTICONS
        .lines()
        .find(|line| line.starts_with("export const QUICK_REACTIONS"))
        .map(|line| literals(line).collect())
        .unwrap_or_default()
});

fn literals(input: &str) -> impl Iterator<Item = &str> {
    input.split('"').skip(1).step_by(2)
}

fn glyph(alias: &str) -> &str {
    if alias.is_empty() {
        return alias;
    }
    ALIASES.get(alias).copied().unwrap_or(alias)
}

fn contains_anchor(text: &str) -> bool {
    text.contains("<a ") || text.contains("<A ")
}

pub(super) fn body_text(message: &ChatMessage) -> String {
    let content = if contains_anchor(&message.content) {
        markup::to_plain_text(&message.content)
    } else {
        message.content.clone()
    };
    let mut display = if message.kind == ChatMessageKind::Action {
        format!("* {} ", message.sender)
    } else {
        String::with_capacity(content.len())
    };
    // Retain whitespace when replacing whole-word emoticons.
    let mut start = 0;
    for (ix, ch) in content.char_indices() {
        if ch.is_whitespace() {
            display.push_str(glyph(&content[start..ix]));
            display.push(ch);
            start = ix + ch.len_utf8();
        }
    }
    display.push_str(glyph(&content[start..]));
    display
}

// Search only needs plain text. Defer the rest until a row enters the viewport.
// The active channel bounds storage and evictions move the cells with the rows.
#[derive(Default)]
pub(super) struct Line {
    body: OnceCell<SharedString>,
    search: OnceCell<(String, String)>,
    layout: OnceCell<Box<Layout>>,
    time: OnceCell<Box<Time>>,
}

struct Layout {
    links: Vec<(Range<usize>, Link)>,
    candidates: Vec<Range<usize>>,
    emoji: Option<Rc<EmojiLine>>,
    row_group: SharedString,
    react: SharedString,
    reply: SharedString,
    actions: SharedString,
}

type Day = (i64, u32, u32);
struct Time {
    seconds: Option<i64>,
    day: Option<Day>,
    clock: SharedString,
    tooltip: OnceCell<SharedString>,
    label: OnceCell<SharedString>,
    actions_label: OnceCell<SharedString>,
}

impl Line {
    pub fn reset_time(&mut self) {
        self.time.take();
    }

    fn body(&self, message: &ChatMessage) -> &SharedString {
        self.body.get_or_init(|| body_text(message).into())
    }

    pub fn matches(&self, message: &ChatMessage, query: &str) -> bool {
        let (body, sender) = self.search.get_or_init(|| {
            (
                self.body(message).to_lowercase(),
                message.sender.to_lowercase(),
            )
        });
        body.contains(query) || sender.contains(query)
    }

    fn layout(&self, message: &ChatMessage) -> &Layout {
        self.layout.get_or_init(|| {
            let text = self.body(message);
            let mut actions: Vec<_> = links(text).collect();
            if contains_anchor(&message.content) {
                if let Some(link) = Link::parse(&markup::first_link_url(&message.content)) {
                    if !actions.iter().any(|(_, existing)| existing == &link) {
                        actions.push((0..0, link));
                    }
                }
            }
            let emoji = EmojiLine::new(text, actions.iter().map(|(range, _)| range)).map(Rc::new);
            Box::new(Layout {
                links: actions,
                emoji,
                candidates: mention_candidates(text),
                row_group: format!("chat-row-{}", message.id).into(),
                react: format!("chat-react-{}", message.id).into(),
                reply: format!("chat-reply-{}", message.id).into(),
                actions: format!("chat-actions-{}", message.id).into(),
            })
        })
    }

    fn time(&self, timestamp: &str, use_24_hours: bool) -> &Time {
        self.time.get_or_init(|| {
            let seconds = datetime::parse_instant(timestamp);
            Box::new(Time {
                seconds,
                day: seconds.map(|s| {
                    let local = datetime::local(s);
                    (local.year, local.month, local.day)
                }),
                clock: seconds
                    .map_or_else(
                        || timestamp.to_owned(),
                        |s| datetime::clock(s, use_24_hours),
                    )
                    .into(),
                tooltip: OnceCell::new(),
                label: OnceCell::new(),
                actions_label: OnceCell::new(),
            })
        })
    }
}

// Store only word boundaries. A join, part or change to the user's own nick
// can change the meaning of an existing mention at any time.
fn mention_candidates(text: &str) -> Vec<Range<usize>> {
    let mut candidates = Vec::new();
    let is_nick = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '[' | ']');
    let is_word = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '[' | ']');
    let mut start = 0;
    for token in text.split_inclusive(|ch| !is_nick(ch)) {
        let nick = token.trim_end_matches(|ch| !is_nick(ch));
        let end = start + nick.len();
        if !nick.is_empty()
            && text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !is_word(c))
            && text[end..].chars().next().is_none_or(|c| !is_word(c))
        {
            candidates.push(start..end);
        }
        start += token.len();
    }
    candidates
}

/// Local calendar date of right now.
pub(super) fn today_key() -> (i64, u32, u32) {
    let local = datetime::local(i64::from(now_seconds()));
    (local.year, local.month, local.day)
}

/// Whether `timestamp` opens a new calendar day in the log and gets a divider
/// above it, matching `startsNewDay` in `chatFormat.tsx`.
fn new_day(day: Option<Day>, previous: Option<Option<Day>>, today: Day) -> bool {
    day.is_some_and(|day| {
        previous
            .unwrap_or(Some(today))
            .is_some_and(|before| before != day)
    })
}

#[cfg(test)]
fn starts_new_day(timestamp: &str, previous: Option<&str>, today: Day) -> bool {
    let day = |s: &str| Line::default().time(s, true).day;
    new_day(day(timestamp), previous.map(day), today)
}

/// What a day divider says: Today, Yesterday, or the weekday and full date
/// in the client's active language (`chatFormat.tsx`).
pub(super) fn day_label(timestamp: &str, today: (i64, u32, u32)) -> String {
    let Some(seconds) = datetime::parse_instant(timestamp) else {
        return String::new();
    };
    let local = datetime::local(seconds);
    let day = (local.year, local.month, local.day);
    if day == today {
        return t("chat.day.today");
    }
    let yesterday =
        datetime::civil_from_days(datetime::days_from_civil(today.0, today.1, today.2) - 1);
    if day == yesterday {
        return t("chat.day.yesterday");
    }
    datetime::full_date(&local)
}

/// Whether `message` continues the one immediately before it and omits its
/// repeated sender name, matching `continuesPrevious` in `messageFilters.ts`.
#[cfg(test)]
fn continues_previous(message: &ChatMessage, previous: Option<&ChatMessage>) -> bool {
    continues(
        message,
        previous,
        datetime::parse_instant(&message.timestamp),
        previous.and_then(|m| datetime::parse_instant(&m.timestamp)),
    )
}

fn continues(
    message: &ChatMessage,
    previous: Option<&ChatMessage>,
    at: Option<i64>,
    before: Option<i64>,
) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    if message.kind != ChatMessageKind::Message || previous.kind != ChatMessageKind::Message {
        return false;
    }
    if !message.reply_to.is_empty() {
        return false;
    }
    if message.sender != previous.sender {
        return false;
    }
    let (Some(at), Some(before)) = (at, before) else {
        return false;
    };
    let gap = at - before;
    (0..=CONTINUATION_SECONDS).contains(&gap)
}

/// Whether a right-click on a message starts a reply, matching
/// `repliesOnRightClick` in `MessageList.tsx`.
pub(super) fn replies_on_right_click(
    kind: ChatMessageKind,
    msgid: &str,
    replying_offered: bool,
) -> bool {
    replying_offered
        && !msgid.is_empty()
        && kind != ChatMessageKind::Info
        && kind != ChatMessageKind::Error
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Link {
    Https {
        url: SharedString,
        host: SharedString,
        kind: &'static str,
    },
    InClient(String),
    Game {
        uid: i32,
        live: bool,
    },
}

impl Link {
    fn parse(value: &str) -> Option<Self> {
        if value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\')
        {
            return None;
        }
        let (scheme, rest) = value.split_once("://")?;
        match scheme.to_ascii_lowercase().as_str() {
            "https" => {
                let authority = rest.split(['/', '?', '#']).next()?;
                if authority.is_empty() || authority.contains(['@', '%']) {
                    return None;
                }
                // Build the preview once, with the line's layout. Never contact
                // a sender-selected host or pass its URL to the image loader.
                let parsed = reqwest::Url::parse(value).ok()?;
                let mut host = parsed.host_str()?.to_owned();
                if let Some(port) = parsed.port() {
                    host.push_str(&format!(":{port}"));
                }
                let file = parsed.path().rsplit('/').next().unwrap_or_default();
                let extension = file
                    .rsplit_once('.')
                    .map(|(_, ext)| ext.to_ascii_lowercase());
                let kind = match extension.as_deref() {
                    Some("jpg" | "jpeg" | "png" | "gif" | "webp" | "avif") => "chat.link.image",
                    Some("mp4" | "webm" | "mov" | "mkv") => "chat.link.video",
                    Some("mp3" | "ogg" | "wav" | "flac") => "chat.link.audio",
                    Some("fafreplay" | "scfareplay") => "chat.link.replay",
                    Some("zip" | "7z" | "rar" | "gz") => "chat.link.archive",
                    Some("pdf") => "chat.link.pdf",
                    _ => "chat.link.website",
                };
                Some(Self::Https {
                    url: value.to_owned().into(),
                    host: host.into(),
                    kind,
                })
            }
            "faf" => parse_deep_link(value)
                .ok()
                .map(|_| Self::InClient(value.to_owned())),
            "fafgame" | "faflive" => {
                let live = scheme.eq_ignore_ascii_case("faflive");
                let (authority, path) = rest.split_once('/')?;
                let (host, port) = authority.split_once(':').unwrap_or((authority, ""));
                if host != "127.0.0.1" || (authority.contains(':') && port.parse::<u16>().is_err())
                {
                    return None;
                }
                let (path, query) = path.split_once('?')?;
                let params: Vec<_> = query
                    .split('#')
                    .next()?
                    .split('&')
                    .filter_map(|pair| pair.split_once('='))
                    .collect();
                if !params.iter().any(|(key, _)| *key == "map")
                    || !params.iter().any(|(key, _)| *key == "mod")
                {
                    return None;
                }
                let segments: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
                let uid = match (live, segments.as_slice()) {
                    (true, [uid, player])
                        if player
                            .strip_suffix(".SCFAreplay")
                            .is_some_and(|name| !name.is_empty()) =>
                    {
                        *uid
                    }
                    (false, [_]) => params.iter().find(|(key, _)| *key == "uid")?.1,
                    _ => return None,
                };
                if !uid.bytes().all(|byte| byte.is_ascii_digit()) {
                    return None;
                }
                let uid = uid.parse::<i32>().ok().filter(|id| *id > 0)?;
                Some(Self::Game { uid, live })
            }
            _ => None,
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Https { host, kind, .. } => format!("{host} · {}", t(kind)),
            Self::InClient(_) => t("chat.link.openInClient"),
            Self::Game { live: true, .. } => t("chat.link.watchLive"),
            Self::Game { live: false, .. } => t("chat.link.joinGame"),
        }
    }

    fn open(&self, chat: &mut ChatView, window: &mut Window, cx: &mut Context<ChatView>) {
        match self {
            Self::Https { url, .. } => cx.open_url(url),
            Self::InClient(url) => chat.dispatch(cx, NavCommand::OpenLink { url: url.clone() }),
            Self::Game { uid, live } => chat.open_game(*uid, *live, window, cx),
        }
    }
}

fn links(text: &str) -> impl Iterator<Item = (Range<usize>, Link)> + '_ {
    let mut offset = 0;
    std::iter::from_fn(move || loop {
        let start = offset + text.get(offset..)?.find("://")?;
        let word = text[..start]
            .rsplit(|ch: char| !ch.is_ascii_alphabetic())
            .next()?;
        let begin = start - word.len();
        let end = text[start + 3..]
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '\''))
            .map_or(text.len(), |ix| start + 3 + ix);
        offset = end;
        let value = text[begin..end].trim_end_matches(['.', ',', ')', ']', '!', ';']);
        if let Some(link) = Link::parse(value) {
            return Some((begin..begin + value.len(), link));
        }
    })
}

fn search_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    // Map case-insensitive matches back to byte offsets in the displayed text.
    let mut lower = String::new();
    let mut boundaries = Vec::new();
    for (at, ch) in text.char_indices() {
        boundaries.push((lower.len(), at));
        lower.extend(ch.to_lowercase());
    }
    boundaries.push((lower.len(), text.len()));
    lower
        .match_indices(query)
        .filter_map(|(start, piece)| {
            let begin = boundaries
                .binary_search_by_key(&start, |(lower, _)| *lower)
                .ok()?;
            let end = boundaries
                .binary_search_by_key(&(start + piece.len()), |(lower, _)| *lower)
                .ok()?;
            Some(boundaries[begin].1..boundaries[end].1)
        })
        .collect()
}

fn highlight(
    model: &ChatModel,
    sender: &str,
    text: &str,
    query: &str,
    layout: &Layout,
    current: bool,
    theme: &Tokens,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut spans = Vec::new();
    for range in search_ranges(text, query) {
        spans.push((
            range,
            HighlightStyle {
                background_color: Some(if current {
                    theme.accent
                } else {
                    theme.surface_hover
                }),
                color: current.then_some(theme.accent_contrast),
                ..Default::default()
            },
        ));
    }
    for (range, _) in &layout.links {
        if !range.is_empty() {
            push_highlight(&mut spans, range.clone(), theme.accent);
        }
    }
    let color = configured_color(&model.preferences.name_colors.pings)
        .unwrap_or_else(|| theme.color("warn-text"));
    if !sender.is_empty() {
        let own = sender.eq_ignore_ascii_case(&model.username);
        for range in &layout.candidates {
            let nick = &text[range.clone()];
            let ping = if own {
                !nick.eq_ignore_ascii_case(&model.username)
                    && (model.user(nick).is_some()
                        || (model.active.is_private()
                            && nick.eq_ignore_ascii_case(&model.active.name)))
            } else {
                nick.eq_ignore_ascii_case(&model.username)
            };
            if ping {
                let begin = range.start - usize::from(text[..range.start].ends_with('@'));
                push_highlight(&mut spans, begin..range.end, color);
            }
        }
    }
    spans.sort_by_key(|(range, _)| range.start);
    spans
}

fn push_highlight(
    spans: &mut Vec<(Range<usize>, HighlightStyle)>,
    range: Range<usize>,
    color: Hsla,
) {
    if !spans
        .iter()
        .any(|(existing, _)| existing.start < range.end && range.start < existing.end)
    {
        spans.push((
            range,
            HighlightStyle {
                color: Some(color),
                ..Default::default()
            },
        ));
    }
}

impl ChatView {
    pub(super) fn start_reply(
        &mut self,
        msgid: String,
        sender: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reply = Some((msgid, sender));
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub(super) fn render_message(
        &mut self,
        row: usize,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(&ix) = self.rows.get(row) else {
            return div().into_any_element();
        };
        let message = &self.model.active.messages[ix];
        let line = &self.model.prepared[ix];
        let clock = |i: usize| {
            self.model.prepared[i].time(
                &self.model.active.messages[i].timestamp,
                self.model.preferences.use_24_hour_time,
            )
        };
        let time = clock(ix);
        let previous_ix = row.checked_sub(1).and_then(|i| self.rows.get(i)).copied();
        let previous = previous_ix.map(|i| &self.model.active.messages[i]);
        let before = previous_ix.map(clock);
        let new_day = new_day(time.day, before.map(|t| t.day), self.today);
        let continued = !new_day
            && continues(
                message,
                previous,
                time.seconds,
                before.and_then(|t| t.seconds),
            );
        let theme = tokens(cx).clone();
        let content = line.body(message).clone();
        let layout = line.layout(message);
        let raw_time = &time.clock;
        let show_time = self.model.preferences.show_timestamps
            && (row == 0
                || new_day
                || (!raw_time.is_empty() && before.is_none_or(|t| t.clock != time.clock)));

        let is_info_or_error =
            matches!(message.kind, ChatMessageKind::Info | ChatMessageKind::Error);
        let show_sender_text =
            !continued && !is_info_or_error && message.kind != ChatMessageKind::Action;
        let nick_color = (!message.sender.is_empty()
            && (show_sender_text || message.kind == ChatMessageKind::Message))
            .then(|| nickname_color(&self.model, &message.sender, &theme));
        let color = match message.kind {
            ChatMessageKind::Action | ChatMessageKind::Info => theme.muted,
            ChatMessageKind::Notice => theme.text,
            ChatMessageKind::Error => theme.color("error-text"),
            ChatMessageKind::Message if message.sender.is_empty() => theme.text,
            ChatMessageKind::Message => nick_color.unwrap_or(theme.text),
        };
        let current = self.matches.get(self.match_index) == Some(&ix);
        let link_actions = &layout.links;
        let styles = highlight(
            &self.model,
            &message.sender,
            &content,
            &self.query,
            layout,
            current,
            &theme,
        );
        let label = time
            .label
            .get_or_init(|| {
                [raw_time.as_ref(), &message.sender, &content]
                    .into_iter()
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into()
            })
            .clone();

        let name = message.sender.clone();
        let view = cx.weak_entity();

        let sender_width = px(f32::from(self.model.preferences.sender_width).max(64.0));
        let avatar_owner = (show_sender_text && !name.is_empty())
            .then(|| self.model.person(&name))
            .flatten()
            .filter(|person| !person.avatar_url.is_empty());
        let avatar = div()
            .id("chat-avatar")
            .flex_none()
            .w(px(32.0))
            .h(px(18.0))
            .mt(px(1.0))
            .overflow_hidden()
            .when_some(avatar_owner, |slot, person| {
                slot.child(crate::avatar::avatar(person.avatar_url.clone(), 32., 18.))
                    .when(!person.avatar_tooltip.trim().is_empty(), |slot| {
                        let tip = SharedString::from(person.avatar_tooltip.clone());
                        slot.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                .build(window, cx)
                        })
                    })
            });
        let sender = if show_sender_text && !name.is_empty() {
            let login = name.clone();
            let menu_name = name.clone();
            let open_tip = t_args("chat.message.openConversation", &[("name", &name)]);
            div()
                .id(SharedString::from(format!("chat-sender-{}", message.id)))
                .flex_none()
                .w(sender_width)
                .flex()
                .justify_end()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(nick_color.unwrap_or(theme.text))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(open_tip.clone()).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_conversation(login.clone(), window, cx);
                }))
                .child(
                    div()
                        .id("text")
                        .min_w_0()
                        .truncate()
                        .hover(|sender| sender.underline())
                        .child(format!("{name}:")),
                )
                // The menu takes the right click before the row's reply does. A
                // listener here that stops it would keep it from the menu too.
                .context_menu(move |menu, _, cx| player_menu(menu, &view, &menu_name, cx))
                .into_any_element()
        } else if message.kind == ChatMessageKind::Action && !continued {
            div()
                .flex_none()
                .w(sender_width)
                .flex()
                .justify_end()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.subtle)
                .child("*")
                .into_any_element()
        } else {
            div().flex_none().w(sender_width).into_any_element()
        };

        let quote = self
            .model
            .message_by_msgid(&message.reply_to)
            .map(|(index, original)| {
                let excerpt: String = original
                    .content
                    .chars()
                    .take(120)
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                (index, original.sender.clone(), excerpt)
            });

        let can_act = !is_info_or_error && !message.msgid.is_empty() && self.model.can_send();
        let can_right_click_reply =
            replies_on_right_click(message.kind, &message.msgid, self.model.can_send());
        let reply_id_rc = message.msgid.clone();
        let reply_sender_rc = message.sender.clone();

        let selection = gpui_kit::base::Theme::global(cx).tokens.colors.selection;
        let body = div()
            .id(SharedString::from(format!("chat-body-{}", message.id)))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .text_color(color)
            .child(match &layout.emoji {
                Some(line) => {
                    let text = EmojiText::new(line.clone(), &styles, row as u64, selection);
                    let size = f32::from(self.model.preferences.font_size);
                    div()
                        .when(line.alone, |line| {
                            line.text_size(px(size * faf_emoji::ALONE_SCALE))
                        })
                        .child(text)
                        .into_any_element()
                }
                None => SelectableText::new("chat-message-body", content)
                    .document_order(row as u64)
                    .highlights(styles)
                    .into_any_element(),
            })
            .when(!link_actions.is_empty(), |body| {
                body.child(
                    div().flex().flex_wrap().gap(theme.space(1)).children(
                        link_actions
                            .iter()
                            .cloned()
                            .enumerate()
                            .map(|(index, (_, link))| {
                                crate::controls::button(("chat-message-link", index))
                                    .ghost()
                                    .small()
                                    .max_w_full()
                                    .when(matches!(link, Link::Https { .. }), |button| {
                                        button
                                            .icon(icon("external"))
                                            .tooltip(t("chat.link.privacy"))
                                    })
                                    .label(link.label())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        link.open(this, window, cx)
                                    }))
                            }),
                    ),
                )
            })
            .children(self.render_reactions(message, cx));

        // `.chat-quote`: the answered line above the answer, in the body and
        // time columns, muted and two pixels under the chat text size.
        let quote_size = (f32::from(self.model.preferences.font_size) - 2.0).max(11.0);
        let quote_el = quote.map(|(index, quoted_sender, excerpt)| {
            div()
                .id(SharedString::from(format!("chat-quote-{}", message.id)))
                .role(Role::Button)
                .aria_label(SharedString::from(format!("{quoted_sender}: {excerpt}")))
                .flex()
                .items_start()
                .gap(theme.space(2))
                .min_w_0()
                .ml(px(32.0 + 6.0 + 6.0) + sender_width)
                .mt(px(5.0))
                .pl(theme.space(2))
                .border_l_2()
                .border_color(theme.border_strong)
                .text_size(px(quote_size))
                .text_color(theme.subtle)
                .cursor_pointer()
                .hover(|quote| quote.text_color(theme.muted))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.reveal_message(index);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(quoted_sender),
                )
                .child(div().min_w_0().truncate().child(excerpt))
        });

        let line = div()
            .flex()
            .items_start()
            .gap(px(6.0))
            // The whole row, so that the name stays level with the text.
            .when(layout.emoji.is_some(), |row| {
                row.line_height(relative(faf_emoji::LINE_HEIGHT))
            })
            .child(avatar)
            .child(sender)
            .child(body)
            .when(self.model.preferences.show_timestamps, |row| {
                let mut cell = div()
                    .id(SharedString::from(format!("chat-time-{}", message.id)))
                    .flex_none()
                    .w(px(if self.model.preferences.use_24_hour_time {
                        44.0
                    } else {
                        64.0
                    }))
                    .flex()
                    .justify_end()
                    .text_size(px(11.0))
                    .text_color(theme.subtle);
                if show_time {
                    cell = cell.child(raw_time.clone());
                    let full_time = time.tooltip.get_or_init(|| {
                        time.seconds
                            .map(datetime::short_date_time)
                            .unwrap_or_default()
                            .into()
                    });
                    if !full_time.is_empty() {
                        let tip = full_time.clone();
                        cell = cell.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                .build(window, cx)
                        });
                    }
                }
                row.child(cell)
            });

        let row_group = layout.row_group.clone();
        let row_el = div()
            .id(SharedString::from(format!("chat-message-{}", message.id)))
            .w_full()
            .group(row_group.clone())
            .role(Role::ListItem)
            .aria_label(label)
            .relative()
            .flex()
            .flex_col()
            .min_h(px(if continued { 0.0 } else { 24.0 }))
            .px(px(7.0))
            .pt(px(if continued { 0.0 } else { 2.0 }))
            .pb(px(2.0))
            .rounded(theme.radius("sm"))
            .line_height(relative(1.45))
            .hover(|row| row.bg(theme.surface_hover))
            .when(current, |row| row.bg(theme.surface_raised))
            .when(can_right_click_reply, |row| {
                row.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, window, cx| {
                        this.start_reply(reply_id_rc.clone(), reply_sender_rc.clone(), window, cx);
                        cx.stop_propagation();
                    }),
                )
            })
            .when_some(quote_el, |row, quote| row.child(quote))
            .child(line)
            .when(can_act, |row| {
                let msgid_react = message.msgid.clone();
                let msgid_reply = message.msgid.clone();
                let sender_reply = message.sender.clone();
                let view = cx.weak_entity();
                let actions_label = time
                    .actions_label
                    .get_or_init(|| {
                        t_args("chat.message.actions", &[("name", &message.sender)]).into()
                    })
                    .clone();
                row.child(
                    div()
                        .id(layout.actions.clone())
                        .role(Role::Group)
                        .aria_label(actions_label)
                        .absolute()
                        .top(px(-8.0))
                        .right(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .p(px(2.0))
                        .bg(theme.surface_raised)
                        .border_1()
                        .border_color(theme.border)
                        .rounded(theme.radius("md"))
                        .shadow(theme.shadow_small())
                        .opacity(0.0)
                        .group_hover(row_group.clone(), |bar| bar.opacity(1.0))
                        .child(
                            crate::controls::button(layout.react.clone())
                                .ghost()
                                .small()
                                .size(px(22.0))
                                .icon(icon("smile").size(px(13.0)))
                                .accessibility_label(crate::i18n::label("chat.reaction.add"))
                                .tooltip(crate::i18n::label("chat.reaction.add"))
                                .accessible_menu(move |menu, _, _| {
                                    QUICK_REACTIONS.iter().fold(menu, |menu, &emoji| {
                                        let view = view.clone();
                                        let id = msgid_react.clone();
                                        let item = match faf_emoji::by_code(emoji) {
                                            Some(faf) => PopupMenuItem::element(move |_, _| {
                                                faf_emoji::picture(faf, REACTION)
                                                    .id(faf.code)
                                                    .role(Role::Image)
                                                    .aria_label(faf.name)
                                            }),
                                            None => PopupMenuItem::new(glyph(emoji)),
                                        };
                                        menu.item(item.on_click(move |_, _, cx| {
                                            let _ = view.update(cx, |chat, cx| {
                                                chat.react(id.clone(), emoji.to_owned(), false, cx)
                                            });
                                        }))
                                    })
                                }),
                        )
                        .child(
                            crate::controls::button(layout.reply.clone())
                                .ghost()
                                .small()
                                .size(px(22.0))
                                .icon(icon("reply").size(px(13.0)))
                                .accessibility_label(crate::i18n::label("chat.reply.start"))
                                .tooltip(crate::i18n::label("chat.reply.hint"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.start_reply(
                                        msgid_reply.clone(),
                                        sender_reply.clone(),
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                )
            });

        if !new_day {
            return row_el.into_any_element();
        }

        let divider_text = day_label(&message.timestamp, self.today);
        // The list sizes each direct child independently. Keep the date
        // divider and first timestamp on the same grid as every row.
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(SharedString::from(format!("chat-day-{}", message.id)))
                    .role(Role::Label)
                    .aria_value(divider_text.clone())
                    .flex()
                    .items_center()
                    .gap(theme.space(2))
                    .mt(theme.space(3))
                    .mb(theme.space(2))
                    .child(div().flex_1().h(px(1.0)).bg(theme.border))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.subtle)
                            .child(divider_text),
                    )
                    .child(div().flex_1().h(px(1.0)).bg(theme.border)),
            )
            .child(row_el)
            .into_any_element()
    }

    fn render_reactions(&self, message: &ChatMessage, cx: &Context<Self>) -> Option<AnyElement> {
        if message.msgid.is_empty() || self.model.active.reactions.is_empty() {
            return None;
        }
        let reactions = self.model.active.reactions_for(&message.msgid);
        if reactions.is_empty() {
            return None;
        }
        let spacing = tokens(cx).space(1);
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(spacing)
                .children(reactions.iter().enumerate().map(|(ix, reaction)| {
                    let msgid = message.msgid.clone();
                    let emoji = reaction.emoji.clone();
                    let display = glyph(&emoji);
                    let own = reaction
                        .senders
                        .iter()
                        .any(|sender| sender.eq_ignore_ascii_case(&self.model.username));
                    let label = if own {
                        t_args("chat.reaction.remove", &[("emoji", display)])
                    } else {
                        t_args(
                            "chat.reaction.by",
                            &[("emoji", display), ("people", &reaction.senders.join(", "))],
                        )
                    };
                    let button = crate::controls::button(("chat-reaction", ix)).small();
                    let count = reaction.senders.len();
                    let button = match faf_emoji::by_code(&emoji) {
                        Some(faf) => button
                            .accessibility_label(format!("{} {count}", faf.name))
                            .child(faf_emoji::picture(faf, REACTION))
                            .child(count.to_string()),
                        None => button.label(format!("{display} {count}")),
                    };
                    let button = button
                        .tooltip(label)
                        .disabled(!self.model.can_send())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.react(msgid.clone(), emoji.clone(), own, cx)
                        }));
                    if own {
                        button.secondary()
                    } else {
                        button.ghost()
                    }
                }))
                .into_any_element(),
        )
    }

    fn react(&self, msgid: String, emoji: String, remove: bool, cx: &App) {
        let channel = self.model.active.name.clone();
        self.dispatch(
            cx,
            if remove {
                ChatCommand::Unreact {
                    channel,
                    msgid,
                    emoji,
                }
            } else {
                ChatCommand::React {
                    channel,
                    msgid,
                    emoji,
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use faf_domain::state::{ChatMessage, ChatMessageKind};

    use super::{continues_previous, day_label, replies_on_right_click, starts_new_day};

    fn message(id: &str, sender: &str, timestamp: &str) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            sender: sender.into(),
            content: "just a test ping".into(),
            timestamp: timestamp.into(),
            kind: ChatMessageKind::Message,
            msgid: String::new(),
            reply_to: String::new(),
        }
    }

    #[test]
    fn chat_link_previews_use_the_destination_without_queries_or_fragments() {
        use super::Link;
        for (addr, destination, expected) in [
            (
                "https://Example.org:8443/path/a.PNG?key=private#hash",
                "example.org:8443",
                "chat.link.image",
            ),
            (
                "https://example.org/download?name=fake.jpg",
                "example.org",
                "chat.link.website",
            ),
            (
                "https://example.org/a.fafreplay",
                "example.org",
                "chat.link.replay",
            ),
            (
                "https://example.org.mp4/",
                "example.org.mp4",
                "chat.link.website",
            ),
        ] {
            let Some(Link::Https { url, host, kind }) = Link::parse(addr) else {
                panic!("missing link")
            };
            assert_eq!(url.as_ref(), addr);
            assert_eq!(host.as_ref(), destination);
            assert_eq!(kind, expected);
        }
        for value in [
            "https://example.org@other.org/image.jpg",
            "https://a%40b.com",
            "https://host:invalid",
            "http://example.org/a.jpg",
        ] {
            assert!(Link::parse(value).is_none());
        }
    }

    #[test]
    fn chat_link_previews_do_not_repeat_the_same_anchor_destination() {
        let line = super::Line::default();
        let mut msg = message("1", "Hawk", "2026-11-03T09:30:00Z");
        msg.content = r#"<a href="https://example.org/a.png">https://example.org/a.png</a>"#.into();
        assert_eq!(line.layout(&msg).links.len(), 1);
        let line = super::Line::default();
        msg.content = r#"<a href="https://example.org/a.png">Open picture</a>"#.into();
        let links = &line.layout(&msg).links;
        assert_eq!(links.len(), 1);
        assert!(
            matches!(&links[0].1, super::Link::Https { host, kind: "chat.link.image", .. } if host.as_ref() == "example.org")
        );
    }

    #[test]
    fn search_is_lazy_and_layout_keeps_links_and_unicode_boundaries() {
        let line = super::Line::default();
        let mut msg = message("1", "Hawk", "2026-11-03T09:30:00Z");
        msg.content = "@Guest, \u{00e9}Ann Bob\u{00e9} https://example.org/a.".into();
        assert!(line.matches(&msg, "guest"));
        assert!(line.matches(&msg, "hawk"));
        assert!(line.layout.get().is_none());
        let layout = line.layout(&msg);
        assert!(std::ptr::eq(layout, line.layout(&msg)));
        let body = line.body(&msg);
        let tokens: Vec<_> = layout
            .candidates
            .iter()
            .map(|range| &body[range.clone()])
            .collect();
        assert!(tokens.contains(&"Guest"));
        assert!(!tokens.contains(&"Ann") && !tokens.contains(&"Bob"));
        assert_eq!(&body[layout.links[0].0.clone()], "https://example.org/a");
        assert_eq!(layout.links.len(), 1);
        assert!(line.time.get().is_none());
    }

    #[test]
    fn day_dividers_mark_boundaries_and_name_today_yesterday_and_older() {
        let _guard = crate::i18n::lock_language();
        crate::i18n::set_language("en");

        let today = (2026, 11, 3);
        assert!(!starts_new_day(
            "2026-11-03T09:30:00Z",
            Some("2026-11-03T08:30:00Z"),
            today
        ));
        assert!(starts_new_day(
            "2026-11-03T00:30:00Z",
            Some("2026-11-02T23:30:00Z"),
            today
        ));
        assert!(!starts_new_day("2026-11-03T09:30:00Z", None, today));
        assert!(starts_new_day("2026-11-01T09:30:00Z", None, today));
        assert!(!starts_new_day("", Some("2026-11-02T09:30:00Z"), today));
        assert!(!starts_new_day("2026-11-03T09:30:00Z", Some(""), today));

        assert_eq!(day_label("2026-11-03T09:30:00Z", today), "Today");
        assert_eq!(day_label("2026-11-02T09:30:00Z", today), "Yesterday");
        assert!(day_label("2026-11-01T09:30:00Z", today).contains("2026"));

        let dec_first = (2026, 12, 1);
        assert_eq!(day_label("2026-11-30T20:00:00Z", dec_first), "Yesterday");
    }

    #[test]
    fn continues_previous_groups_runs_from_one_person_within_five_minutes() {
        let first = message("1", "Seraphim-Noob", "2026-09-12T10:00:00Z");
        let second = message("2", "Seraphim-Noob", "2026-09-12T10:00:20Z");
        assert!(continues_previous(&second, Some(&first)));

        let other = message("1", "Nuggets", "2026-09-12T10:00:00Z");
        assert!(!continues_previous(&second, Some(&other)));

        let later = message("2", "Seraphim-Noob", "2026-09-12T10:30:00Z");
        assert!(!continues_previous(&later, Some(&first)));

        assert!(!continues_previous(&first, None));

        let mut action = second.clone();
        action.kind = ChatMessageKind::Action;
        assert!(!continues_previous(&action, Some(&first)));

        let mut info = second.clone();
        info.kind = ChatMessageKind::Info;
        assert!(!continues_previous(&info, Some(&first)));

        let mut reply = second.clone();
        reply.reply_to = "abc".into();
        assert!(!continues_previous(&reply, Some(&first)));

        let bad_ts = message("1", "Seraphim-Noob", "not a time");
        assert!(!continues_previous(&second, Some(&bad_ts)));
    }

    #[test]
    fn replies_on_right_click_excludes_info_error_and_missing_msgid() {
        assert!(replies_on_right_click(ChatMessageKind::Message, "m1", true));
        assert!(replies_on_right_click(ChatMessageKind::Action, "m1", true));
        assert!(!replies_on_right_click(ChatMessageKind::Info, "m1", true));
        assert!(!replies_on_right_click(ChatMessageKind::Error, "m1", true));
        assert!(!replies_on_right_click(ChatMessageKind::Message, "", true));
        assert!(!replies_on_right_click(
            ChatMessageKind::Message,
            "m1",
            false
        ));
    }
}
