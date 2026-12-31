//! The emoji of the FAF Discord the chat knows: their codes, their pictures
//! and the text element that draws them inside a line.
//!
//! A message carries only the code, such as `:uef:`. A client that does not
//! know it shows the code. The pictures are bundled, so showing one contacts
//! nobody and nobody can swap it later.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui_kit::base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::http::pictures::bundled_icon;

/// Heights at the default chat text of 13 px. Both grow with the setting.
const TEXT: f32 = 13.0;
const INLINE: f32 = 22.0;
const ALONE: f32 = 40.0;
/// How much larger the text of a message of nothing but emoji is set. Its
/// pictures follow the text size and so come out at `ALONE`.
pub(super) const ALONE_SCALE: f32 = ALONE / INLINE;
/// The line height, relative to the text, that an inline picture fits into.
pub(super) const LINE_HEIGHT: f32 = (INLINE + 1.0) / TEXT;
/// The widest a picture gets, relative to its height.
const WIDEST: f32 = 1.6;
/// The picture's height in its tooltip.
const PREVIEW: f32 = 64.0;

pub(super) struct FafEmoji {
    /// What a message carries, with its colons.
    pub code: &'static str,
    pub name: &'static str,
    pub keywords: &'static [&'static str],
    picture: &'static [u8],
    /// Clearly wider than high.
    wide: bool,
}

macro_rules! faf_emoji {
    ($($code:literal, $name:literal, $file:literal, $wide:literal, [$($keyword:literal),*];)*) => {
        pub(super) static FAF_EMOJI: &[FafEmoji] = &[$(FafEmoji {
            code: $code,
            name: $name,
            keywords: &[$($keyword),*],
            picture: include_bytes!(concat!("../../assets/chat-emoji/", $file)),
            wide: $wide,
        },)*];
    };
}

// The codes are the names on the FAF Discord, its moving pictures left out.
// The game's own come first.
faf_emoji! {
    ":uef:", "UEF", "uef.png", false, ["faction"];
    ":cybran:", "Cybran", "cybran.png", false, ["faction"];
    ":aeon:", "Aeon", "aeon.png", false, ["faction"];
    ":seraphim:", "Seraphim", "seraphim.png", false, ["faction", "sera"];
    ":mass:", "mass", "mass.png", false, ["eco", "resource"];
    ":energy:", "energy", "energy.png", false, ["eco", "power", "resource"];
    ":Reclaim:", "reclaim", "reclaim.png", false, ["eco", "wreck"];
    ":Overcharge:", "overcharge", "overcharge.png", false, ["acu", "commander"];
    ":attack:", "attack", "attack.png", false, ["order", "target"];
    ":nuke:", "nuke", "nuke.png", false, ["explosion", "boom"];
    ":mapgen:", "map generator", "mapgen.png", false, ["neroxis"];
    ":salute:", "salute", "salute.png", false, ["soldier", "respect"];
    ":Yes:", "yes", "yes.png", true, ["agree"];
    ":No:", "no", "no.png", true, ["disagree"];
    // `:scream:` is already the face every client draws, and the Discord has two
    // called `pepethink`, so these two are named apart.
    ":doge:", "doge", "doge.png", false, [];
    ":DansGame:", "DansGame", "dansgame.png", false, [];
    ":4Head:", "4Head", "4head.png", false, [];
    ":PogChamp:", "PogChamp", "pogchamp.png", false, [];
    ":Kappa:", "Kappa", "kappa.png", false, [];
    ":WutFace:", "WutFace", "wutface.png", false, [];
    ":LUL:", "LUL", "lul.png", false, [];
    ":Kreygasm:", "Kreygasm", "kreygasm.png", false, [];
    ":PJSalt:", "PJSalt", "pjsalt.png", false, [];
    ":BabyRage:", "BabyRage", "babyrage.png", false, [];
    ":Yoba:", "Yoba", "yoba.png", false, [];
    ":towel_boy:", "towel boy", "towel_boy.png", false, [];
    ":facepalm:", "facepalm", "facepalm.png", true, [];
    ":ResidentSleeper:", "ResidentSleeper", "residentsleeper.png", false, [];
    ":Jebaited:", "Jebaited", "jebaited.png", false, [];
    ":owo:", "owo", "owo.png", false, [];
    ":okbeast:", "okbeast", "okbeast.png", false, [];
    ":bigbrain:", "bigbrain", "bigbrain.png", false, [];
    ":brain:", "brain", "brain.png", false, [];
    ":rollsafe:", "rollsafe", "rollsafe.png", false, [];
    ":putin_call:", "putin call", "putin_call.png", false, [];
    ":zthuee:", "zthuee", "zthuee.png", false, [];
    ":diseased_ape:", "diseased ape", "diseased_ape.png", false, [];
    ":pikachu:", "pikachu", "pikachu.png", false, [];
    ":fafscream:", "fafscream", "fafscream.png", false, [];
    ":hnnng:", "hnnng", "hnnng.png", false, [];
    ":its_a_secret:", "its a secret", "its_a_secret.png", false, [];
    ":enlightening:", "enlightening", "enlightening.png", false, [];
    ":come_on_now:", "come on now", "come_on_now.png", false, [];
    ":very_humorous:", "very humorous", "very_humorous.png", false, [];
    ":is_this_how_you_intend_to_die:", "is this how you intend to die", "is_this_how_you_intend_to_die.png", false, [];
    ":meatball:", "meatball", "meatball.png", true, [];
    ":imfine:", "imfine", "imfine.png", false, [];
    ":thistbh:", "thistbh", "thistbh.png", false, [];
    ":grug:", "grug", "grug.png", false, [];
    ":sad_cowboy:", "sad cowboy", "sad_cowboy.png", false, [];
    ":this_saddens_me:", "this saddens me", "this_saddens_me.png", false, [];
    ":guessilldie:", "guessilldie", "guessilldie.png", false, [];
    ":what_have_i_witnessed:", "what have i witnessed", "what_have_i_witnessed.png", false, [];
    ":aktchually:", "aktchually", "aktchually.png", false, [];
    ":notlikethis:", "notlikethis", "notlikethis.png", false, [];
    ":confusion:", "confusion", "confusion.png", true, [];
    ":LMFAO:", "LMFAO", "lmfao.png", false, [];
    ":good_job:", "good job", "good_job.png", false, [];
    ":puzzling:", "puzzling", "puzzling.png", false, [];
    ":shrek:", "shrek", "shrek.png", true, [];
    ":thonk:", "thonk", "thonk.png", false, [];
    ":doubt:", "doubt", "doubt.png", false, [];
    ":janus:", "janus", "janus.png", false, [];
    ":pinkkirbyblob:", "pinkkirbyblob", "pinkkirbyblob.png", false, [];
    ":blobyes:", "blobyes", "blobyes.png", false, [];
    ":simp:", "simp", "simp.png", false, [];
    ":blobstop:", "blobstop", "blobstop.png", false, [];
    ":blobthinking:", "blobthinking", "blobthinking.png", false, [];
    ":blobdiamondaxe:", "blobdiamondaxe", "blobdiamondaxe.png", false, [];
    ":blobpopcorn:", "blobpopcorn", "blobpopcorn.png", false, [];
    ":blobcookie:", "blobcookie", "blobcookie.png", false, [];
    ":blobflushed:", "blobflushed", "blobflushed.png", false, [];
    ":blobcatdrink:", "blobcatdrink", "blobcatdrink.png", false, [];
    ":1490blobgasp:", "1490blobgasp", "1490blobgasp.png", false, [];
    ":whatthefuck:", "whatthefuck", "whatthefuck.png", false, [];
    ":strongdoge:", "strongdoge", "strongdoge.png", false, [];
    ":bonk:", "bonk", "bonk.png", false, [];
    ":joeysurprised:", "joeysurprised", "joeysurprised.png", false, [];
    ":crycat2:", "crycat2", "crycat2.png", false, [];
    ":pepebanned:", "pepebanned", "pepebanned.png", false, [];
    ":pepes:", "pepes", "pepes.png", false, [];
    ":pepeboost:", "pepeboost", "pepeboost.png", false, [];
    ":twitch:", "twitch", "twitch.png", false, [];
    ":discordnew:", "discordnew", "discordnew.png", false, [];
    ":patrickmoney:", "patrickmoney", "patrickmoney.png", false, [];
    ":squidwardasleep:", "squidwardasleep", "squidwardasleep.png", false, [];
    ":waitwhat:", "waitwhat", "waitwhat.png", false, [];
    ":squidwardawake:", "squidwardawake", "squidwardawake.png", false, [];
    ":spongebobbruh:", "spongebobbruh", "spongebobbruh.png", false, [];
    ":patriksterile:", "patriksterile", "patriksterile.png", false, [];
    ":patrikaww:", "patrikaww", "patrikaww.png", false, [];
    ":patrickwow:", "patrickwow", "patrickwow.png", false, [];
    ":squidwtf:", "squidwtf", "squidwtf.png", false, [];
    ":spongewtf:", "spongewtf", "spongewtf.png", false, [];
    ":spongesmirk:", "spongesmirk", "spongesmirk.png", false, [];
    ":patrickboo:", "patrickboo", "patrickboo.png", false, [];
    ":hyperpinged:", "hyperpinged", "hyperpinged.png", false, [];
    ":kekw:", "kekw", "kekw.png", false, [];
    ":pepeno:", "pepeno", "pepeno.png", false, [];
    ":pressf:", "pressf", "pressf.png", false, [];
    ":stonks:", "stonks", "stonks.png", false, [];
    ":sus:", "sus", "sus.png", false, [];
    ":weirdchamp:", "weirdchamp", "weirdchamp.png", false, [];
    ":pog:", "pog", "pog.png", false, [];
    ":monkas:", "monkas", "monkas.png", false, [];
    ":lulw:", "lulw", "lulw.png", false, [];
    ":pogu:", "pogu", "pogu.png", false, [];
    ":omegalul:", "omegalul", "omegalul.png", false, [];
    ":sadabomination:", "sadabomination", "sadabomination.png", false, [];
    ":psycho:", "psycho", "psycho.png", false, [];
    ":sadge:", "sadge", "sadge.png", false, [];
    ":poggers:", "poggers", "poggers.png", false, [];
    ":greenman:", "greenman", "greenman.png", false, [];
    ":thinkpsycho:", "thinkpsycho", "thinkpsycho.png", false, [];
    ":fry:", "fry", "fry.png", false, [];
    ":kekwtf:", "kekwtf", "kekwtf.png", false, [];
    ":take_my_money:", "take my money", "take_my_money.png", false, [];
    ":pepehands:", "pepehands", "pepehands.png", false, [];
    ":wazowski:", "wazowski", "wazowski.png", false, [];
    ":itdepends:", "itdepends", "itdepends.png", false, [];
    ":sheesh:", "sheesh", "sheesh.png", true, [];
    ":yikes:", "yikes", "yikes.png", false, [];
    ":i_see:", "i see", "i_see.png", false, [];
    ":starebusiness:", "starebusiness", "starebusiness.png", false, [];
    ":turtest:", "turtest", "turtest.png", true, [];
    ":approved:", "approved", "approved.png", false, [];
    ":cube_dude:", "cube dude", "cube_dude.png", false, [];
    ":happy_cube_dude:", "happy cube dude", "happy_cube_dude.png", false, [];
    ":dual_gap_sucks:", "dual gap sucks", "dual_gap_sucks.png", false, [];
    ":chad:", "chad", "chad.png", false, [];
    ":come_on_now_2:", "come on now 2", "come_on_now_2.png", false, [];
    ":Soyjack:", "Soyjack", "soyjack.png", false, [];
    ":YesChad:", "YesChad", "yeschad.png", false, [];
    ":NoFAF:", "NoFAF", "nofaf.png", false, [];
    ":Mercy:", "Mercy", "mercy.png", false, [];
    ":Bluepill:", "Bluepill", "bluepill.png", false, [];
    ":Redpill:", "Redpill", "redpill.png", false, [];
    ":YungCat:", "YungCat", "yungcat.png", false, [];
    ":skill_issue:", "skill issue", "skill_issue.png", false, [];
    ":4realtho:", "4realtho", "4realtho.png", false, [];
    ":banham:", "banham", "banham.png", false, [];
    ":pepesearching:", "pepesearching", "pepesearching.png", false, [];
    ":pepethink:", "pepethink", "pepethink.png", false, [];
    ":PepeMoney:", "PepeMoney", "pepemoney.png", false, [];
    ":pepe_sad:", "pepe sad", "pepe_sad.png", false, [];
    ":pepethink2:", "pepethink2", "pepethink2.png", false, [];
    ":f_pepe_fat:", "f pepe fat", "f_pepe_fat.png", false, [];
    ":pepevillain:", "pepevillain", "pepevillain.png", false, [];
    ":this:", "this", "this.png", false, [];
}

/// The emoji a code stands for, however its letters are written.
pub(super) fn by_code(code: &str) -> Option<&'static FafEmoji> {
    FAF_EMOJI
        .iter()
        .find(|emoji| emoji.code.eq_ignore_ascii_case(code))
}

/// The codes in `text`, first to last.
fn codes(text: &str) -> Vec<(Range<usize>, &'static FafEmoji)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find(':').map(|ix| from + ix) {
        let Some(end) = text[start + 1..].find(':').map(|ix| start + ix + 2) else {
            break;
        };
        if let Some(emoji) = by_code(&text[start..end]) {
            found.push((start..end, emoji));
            from = end;
        } else {
            // The second colon may open the next code.
            from = end - 1;
        }
    }
    found
}

/// A picture that fits `height`, in a box as wide as it may get.
pub(super) fn picture(emoji: &FafEmoji, height: f32) -> Div {
    let width = if emoji.wide { height * WIDEST } else { height };
    div()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .child(bundled_icon(emoji.picture, width).flex_none().h(px(height)))
}

struct Spot {
    /// Where the code is in the message.
    source: Range<usize>,
    /// Where the characters that keep its place are in the drawn text.
    drawn: Range<usize>,
    emoji: &'static FafEmoji,
}

/// A message with emoji in it. Each code is replaced by a few characters that
/// are laid out but not visible, and its picture is drawn over them.
pub(super) struct EmojiLine {
    source: SharedString,
    drawn: SharedString,
    spots: Vec<Spot>,
    /// Nothing but emoji, which are then drawn larger.
    pub alone: bool,
}

impl EmojiLine {
    /// `None` when `text` has no emoji. Codes inside one of `links` belong to
    /// the address.
    pub fn new<'a>(
        text: &SharedString,
        links: impl Iterator<Item = &'a Range<usize>> + Clone,
    ) -> Option<Self> {
        let mut drawn = String::new();
        let mut spots = Vec::new();
        let mut at = 0;
        let mut alone = true;
        for (source, emoji) in codes(text) {
            if links
                .clone()
                .any(|link| link.start < source.end && source.start < link.end)
            {
                continue;
            }
            let before = &text[at..source.start];
            alone &= before.trim().is_empty();
            drawn.push_str(before);
            let start = drawn.len();
            // About as wide as the text is high, and never broken over two
            // lines the way spaces are.
            drawn.push_str(if emoji.wide { "@@@" } else { "@@" });
            at = source.end;
            spots.push(Spot {
                source,
                drawn: start..drawn.len(),
                emoji,
            });
        }
        if spots.is_empty() {
            return None;
        }
        alone &= text[at..].trim().is_empty();
        drawn.push_str(&text[at..]);
        Some(Self {
            source: text.clone(),
            drawn: drawn.into(),
            spots,
            alone,
        })
    }

    /// A place in the message outside every code, in the drawn text.
    fn to_drawn(&self, ix: usize) -> usize {
        self.spots
            .iter()
            .rev()
            .find(|spot| spot.source.end <= ix)
            .map_or(ix, |spot| spot.drawn.end + (ix - spot.source.end))
    }

    /// A place in the drawn text outside every picture, in the message.
    fn to_source(&self, ix: usize) -> usize {
        self.spots
            .iter()
            .rev()
            .find(|spot| spot.drawn.end <= ix)
            .map_or(ix, |spot| spot.source.end + (ix - spot.drawn.end))
    }

    /// The message's highlights on the drawn text, with the characters under
    /// the pictures hidden. `highlights` are in order and do not overlap.
    fn styles(
        &self,
        highlights: &[(Range<usize>, HighlightStyle)],
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut styles = Vec::new();
        for spot in &self.spots {
            let background_color = highlights
                .iter()
                .find(|(range, _)| range.start < spot.source.end && spot.source.start < range.end)
                .and_then(|(_, style)| style.background_color);
            styles.push((
                spot.drawn.clone(),
                HighlightStyle {
                    background_color,
                    fade_out: Some(1.0),
                    ..Default::default()
                },
            ));
        }
        for (range, style) in highlights {
            let mut at = range.start;
            for spot in &self.spots {
                if spot.source.end <= at || range.end <= spot.source.start {
                    continue;
                }
                if at < spot.source.start {
                    styles.push((self.to_drawn(at)..self.to_drawn(spot.source.start), *style));
                }
                at = spot.source.end;
            }
            if at < range.end {
                styles.push((self.to_drawn(at)..self.to_drawn(range.end), *style));
            }
        }
        styles.sort_by_key(|(range, _)| range.start);
        styles
    }

    /// What copying `selected`, a range of the drawn text, gives: the message
    /// as it was sent, with a whole code for a picture touched anywhere.
    fn copied(&self, selected: &Range<usize>) -> String {
        let mut text = String::new();
        let mut at = selected.start;
        for spot in &self.spots {
            if spot.drawn.end <= at || selected.end <= spot.drawn.start {
                continue;
            }
            if at < spot.drawn.start {
                text.push_str(&self.source[self.to_source(at)..spot.source.start]);
            }
            text.push_str(&self.source[spot.source.clone()]);
            at = spot.drawn.end;
        }
        if at < selected.end {
            text.push_str(&self.source[self.to_source(at)..self.to_source(selected.end)]);
        }
        text
    }
}

/// An [`EmojiLine`] as text that can be selected and copied like the kit's
/// `SelectableText`, which has no room for pictures.
pub(super) struct EmojiText {
    line: Rc<EmojiLine>,
    text: StyledText,
    order: u64,
    selection: Hsla,
}

impl EmojiText {
    pub fn new(
        line: Rc<EmojiLine>,
        highlights: &[(Range<usize>, HighlightStyle)],
        order: u64,
        selection: Hsla,
    ) -> Self {
        let text = StyledText::new(line.drawn.clone()).with_highlights(line.styles(highlights));
        Self {
            line,
            text,
            order,
            selection,
        }
    }
}

/// What the element keeps between frames.
pub(super) struct Retained {
    handle: TextSelectionHandle,
    copied: Rc<RefCell<String>>,
    // A drag changes the selection without a frame of its own.
    _refresh: Subscription,
}

impl Element for EmojiText {
    type RequestLayoutState = (TextSelectionHandle, Rc<RefCell<String>>);
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some("chat-message-emoji".into())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let state = window.with_element_state(
            id.expect("the element has an id"),
            |retained: Option<Retained>, window| {
                let retained = retained.unwrap_or_else(|| {
                    let handle = TextSelectionHandle::new("", cx);
                    let copied = Rc::new(RefCell::new(String::new()));
                    let source = copied.clone();
                    handle.copy_with(move |_| source.borrow().clone(), cx);
                    Retained {
                        _refresh: handle.refresh_window_on_change(window, cx),
                        handle,
                        copied,
                    }
                });
                ((retained.handle.clone(), retained.copied.clone()), retained)
            },
        );
        let (layout, ()) = self.text.request_layout(id, inspector, window, cx);
        (layout, state)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (handle, _): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        self.text
            .prepaint(id, inspector, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox, bounds)
            .with_document_order(self.order)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx);
        handle.register(registration, window, cx);

        let layout = self.text.layout();
        let line_height = layout.line_height();
        // The line height was made for the pictures: see `LINE_HEIGHT`.
        let height = f32::from(line_height) / LINE_HEIGHT * INLINE / TEXT;
        let mut pictures = Vec::with_capacity(self.line.spots.len());
        for (ix, spot) in self.line.spots.iter().enumerate() {
            // Between its characters, because the place before the first can
            // also be the end of the line above.
            let (Some(first), Some(last)) = (
                layout.position_for_index(spot.drawn.start + 1),
                layout.position_for_index(spot.drawn.end - 1),
            ) else {
                continue;
            };
            let emoji = spot.emoji;
            let width = if emoji.wide { height * WIDEST } else { height };
            let origin = point(
                (first.x + last.x) / 2. - px(width / 2.),
                first.y + (line_height - px(height)) / 2.,
            );
            let mut picture = picture(emoji, height)
                .id(("chat-faf-emoji", ix))
                .tooltip(move |window, cx| {
                    Tooltip::element(move |_, _| {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(self::picture(emoji, PREVIEW))
                            .child(emoji.code)
                    })
                    .build(window, cx)
                })
                .into_any_element();
            picture.prepaint_as_root(
                origin,
                size(
                    AvailableSpace::Definite(px(width)),
                    AvailableSpace::Definite(px(height)),
                ),
                window,
                cx,
            );
            pictures.push(picture);
        }
        pictures
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (handle, copied): &mut Self::RequestLayoutState,
        pictures: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.text.layout().clone();
        let run = TextSelectionRun::new(self.line.drawn.clone(), layout.clone(), bounds)
            .with_document_order(self.order);
        let projection = handle.update_runs(&[run], cx);
        let selected = projection.ranges().iter().flatten().next();
        let text = selected.map_or_else(String::new, |range| self.line.copied(range));
        if *copied.borrow() != text {
            *copied.borrow_mut() = text;
            window.refresh();
        }
        if let Some(range) = selected {
            paint_selection(&layout, range, self.selection, window);
        }
        self.text
            .paint(id, inspector, bounds, &mut (), &mut (), window, cx);
        for picture in pictures {
            picture.paint(window, cx);
        }
    }
}

fn paint_selection(layout: &TextLayout, range: &Range<usize>, color: Hsla, window: &mut Window) {
    let (Some(start), Some(end)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return;
    };
    let (bounds, height) = (layout.bounds(), layout.line_height());
    let mut paint = |from: Point<Pixels>, to: Point<Pixels>| {
        window.paint_quad(fill(Bounds::from_corners(from, to), color));
    };
    if start.y == end.y {
        paint(start, point(end.x, end.y + height));
        return;
    }
    paint(start, point(bounds.right(), start.y + height));
    if end.y > start.y + height {
        paint(
            point(bounds.left(), start.y + height),
            point(bounds.right(), end.y),
        );
    }
    paint(point(bounds.left(), end.y), point(end.x, end.y + height));
}

#[cfg(test)]
mod tests {
    // By name: `gpui_kit` has a `test` attribute of its own.
    use super::{codes, EmojiLine, FAF_EMOJI};
    use gpui_kit::{black, HighlightStyle, SharedString};

    fn line(text: &'static str) -> Option<EmojiLine> {
        EmojiLine::new(&text.into(), std::iter::empty())
    }

    #[test]
    fn codes_are_unique_and_their_pictures_are_pngs() {
        for (ix, emoji) in FAF_EMOJI.iter().enumerate() {
            assert!(emoji.code.starts_with(':') && emoji.code.ends_with(':'));
            assert!(emoji.picture.starts_with(b"\x89PNG"), "{}", emoji.code);
            assert!(FAF_EMOJI[..ix]
                .iter()
                .all(|other| !other.code.eq_ignore_ascii_case(emoji.code)));
        }
    }

    #[test]
    fn codes_are_found_in_any_case_and_next_to_other_text() {
        let found = |text| -> Vec<&str> {
            codes(text)
                .into_iter()
                .map(|(_, emoji)| emoji.code)
                .collect()
        };
        assert_eq!(
            found("gg :uef::MASS: ok:nuke:!"),
            [":uef:", ":mass:", ":nuke:"]
        );
        assert_eq!(found("at 12:30:45 :unknown: :aeon:"), [":aeon:"]);
        assert!(found("uef: : :uef").is_empty());
    }

    #[test]
    fn only_messages_with_emoji_get_a_line_and_links_keep_theirs() {
        assert!(line("plain text").is_none());
        let text: SharedString = "https://example.org/:uef: :aeon:".into();
        let link = 0..25;
        let line = EmojiLine::new(&text, [&link].into_iter()).unwrap();
        assert_eq!(line.drawn.as_ref(), "https://example.org/:uef: @@");
    }

    #[test]
    fn a_message_of_nothing_but_emoji_is_told_apart() {
        assert!(line(" :uef: :nuke:").unwrap().alone);
        assert!(!line("gg :uef:").unwrap().alone);
        assert!(!line(":uef: gg").unwrap().alone);
    }

    #[test]
    fn copying_gives_the_message_as_it_was_sent() {
        let line = line("\u{e9} :uef: vs :Yes: ok").unwrap();
        assert_eq!(line.drawn.as_ref(), "\u{e9} @@ vs @@@ ok");
        assert_eq!(line.copied(&(0..line.drawn.len())), line.source.as_ref());
        // Half a picture is the whole code.
        assert_eq!(line.copied(&(4..7)), ":uef: v");
        assert_eq!(line.copied(&(6..8)), "vs");
        assert_eq!(line.copied(&(10..15)), ":Yes: ok");
    }

    #[test]
    fn highlights_move_with_the_text_and_leave_the_pictures_out() {
        let line = line("a :uef: b :aeon: c").unwrap();
        assert_eq!(line.drawn.as_ref(), "a @@ b @@ c");
        let mark = HighlightStyle {
            background_color: Some(black()),
            ..Default::default()
        };
        // From "uef" to "b".
        let styles = line.styles(&[(3..9, mark)]);
        let ranges: Vec<_> = styles.iter().map(|(range, _)| range.clone()).collect();
        assert_eq!(ranges, [2..4, 4..6, 7..9]);
        assert_eq!(styles[0].1.fade_out, Some(1.0));
        assert!(styles[0].1.background_color.is_some());
        assert!(styles[2].1.background_color.is_none());
    }
}
