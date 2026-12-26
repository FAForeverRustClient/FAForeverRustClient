//! The reading surface the game patches and the client releases share: the
//! note's blocks as a virtual list, its sections as a contents column beside
//! it (or a row of jump links above it when narrow), and the scrolling that
//! ties the two together. Ported from `noteReader.tsx` and the block renderer
//! in `ui/src/shared/components/ChangelogBlocks.tsx`.
//!
//! The notes are not Markdown or HTML by the time they reach a view: the core
//! parses them into `ChangelogBlock`s, so this draws exactly those blocks
//! rather than going through a general rich-text view.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use faf_domain::protocol::changelog::{
    ChangelogBlock, ChangelogChange, ChangelogListItem, ChangelogSpan,
};
use faf_domain::state::ChangelogCommand;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::text::openable_link;
use super::verdict::{changelog_verdict, Verdict};
use crate::core::Core;
use crate::i18n::t;
use crate::theme::{icon, tokens, Tokens};

/// The reading measure of the note's text, without its side padding: the
/// web's `86ch` at 14 px.
pub const NOTE_MEASURE: f32 = 649.;
/// The contents column's width.
pub const CONTENTS_WIDTH: f32 = 220.;
/// The note surface's width from which the contents column fits beside it.
pub const CONTENTS_FROM: f32 = 900.;

/// A section of the open note, as the contents and the jump row name it.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The block it starts at: an index, then indices inside an original
    /// balance section.
    pub path: Vec<u32>,
    pub text: String,
    /// Section, tier, unit group and unit; deeper levels share the last.
    pub depth: u8,
    /// A unit section's icon, its first unit's.
    pub icon_url: Option<String>,
}

fn contents_depth(depth: i32) -> u8 {
    depth.clamp(1, 4) as u8
}

/// Lower case, letters and digits only, to compare names.
fn compact(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A heading that only names a faction, as 3775 labels each faction's units.
fn faction_label(text: &str) -> bool {
    matches!(
        text.trim().to_lowercase().as_str(),
        "aeon" | "uef" | "cybran" | "seraphim" | "sera" | "nomad" | "nomads"
    )
}

fn date_label(text: &str) -> bool {
    text.trim_start()
        .get(..4)
        .is_some_and(|word| word.eq_ignore_ascii_case("date"))
        && text.trim_start()[4..].trim_start().starts_with(':')
}

/// The sections of a note: its section, tier and group headings and its
/// units. `skip_first` leaves out the first block when it has become the page
/// title. Inside an original balance section the cutoff follows the source
/// hierarchy; a faction label, a source date, and a label naming one unit of
/// the header it sits under are left out.
pub fn note_sections(
    blocks: &[ChangelogBlock],
    skip_first: bool,
    historical_label: &str,
) -> Vec<Section> {
    let mut sections = Vec::new();
    sections_into(blocks, skip_first, historical_label, 0, &[], &mut sections);
    sections
}

fn sections_into(
    blocks: &[ChangelogBlock],
    skip_first: bool,
    historical_label: &str,
    offset: i32,
    prefix: &[u32],
    out: &mut Vec<Section>,
) {
    let mut unit_name = String::new();
    let mut group_depth = offset;
    for (index, block) in blocks.iter().enumerate() {
        if skip_first && index == 0 {
            continue;
        }
        let mut path = prefix.to_vec();
        path.push(index as u32);
        match block {
            ChangelogBlock::HistoricalBalance { blocks, .. } => {
                out.push(Section {
                    path: path.clone(),
                    text: historical_label.to_string(),
                    depth: contents_depth(offset + 1),
                    icon_url: None,
                });
                sections_into(blocks, false, historical_label, offset + 1, &path, out);
            }
            ChangelogBlock::Heading { level, text } => {
                let level = i32::from(*level);
                if level <= 2 {
                    unit_name.clear();
                }
                let name = compact(text);
                let label = offset > 0
                    && (date_label(text)
                        || faction_label(text)
                        || (!unit_name.is_empty()
                            && !name.is_empty()
                            && unit_name.contains(&name)));
                if level <= 4 && !label {
                    unit_name.clear();
                    group_depth = (level + offset - 1).max(1);
                    out.push(Section {
                        path,
                        text: text.clone(),
                        depth: contents_depth(group_depth),
                        icon_url: None,
                    });
                }
            }
            ChangelogBlock::Unit { units, name } => {
                unit_name = compact(name);
                out.push(Section {
                    path,
                    text: name.clone(),
                    depth: contents_depth((group_depth + 1).max(2)),
                    icon_url: units.first().map(|unit| unit.icon_url.clone()),
                });
            }
            _ => {}
        }
    }
}

/// A contents column is worth its width from two entries.
pub fn shows_contents(sections: &[Section]) -> bool {
    sections.len() > 1
}

/// One row of the note's list.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// What the panel shows above the note: the jump row, loading and
    /// failure notices.
    Lead,
    Block {
        path: Vec<u32>,
        offset: u8,
    },
    /// The heading, source link and status of an original balance section.
    HistoricalHead {
        path: Vec<u32>,
    },
}

/// The rows of a note, original balance sections opened into their blocks.
pub fn note_rows(blocks: &[ChangelogBlock], skip_first: bool) -> Vec<Row> {
    let mut rows = vec![Row::Lead];
    rows_into(blocks, skip_first, 0, &[], &mut rows);
    rows
}

fn rows_into(
    blocks: &[ChangelogBlock],
    skip_first: bool,
    offset: u8,
    prefix: &[u32],
    out: &mut Vec<Row>,
) {
    for (index, block) in blocks.iter().enumerate() {
        if skip_first && index == 0 {
            continue;
        }
        let mut path = prefix.to_vec();
        path.push(index as u32);
        match block {
            ChangelogBlock::HistoricalBalance {
                blocks,
                unavailable,
                ..
            } => {
                out.push(Row::HistoricalHead { path: path.clone() });
                if !unavailable {
                    rows_into(blocks, false, offset + 1, &path, out);
                }
            }
            _ => out.push(Row::Block { path, offset }),
        }
    }
}

/// The block a path names.
pub fn block_at<'a>(blocks: &'a [ChangelogBlock], path: &[u32]) -> Option<&'a ChangelogBlock> {
    let (first, rest) = path.split_first()?;
    let block = blocks.get(*first as usize)?;
    if rest.is_empty() {
        return Some(block);
    }
    match block {
        ChangelogBlock::HistoricalBalance { blocks, .. } => block_at(blocks, rest),
        _ => None,
    }
}

/// The note with its headings moved up so the shallowest is a section. A
/// client release writes its categories as `###`, a level below where a game
/// patch puts its sections.
pub fn as_sections(blocks: &[ChangelogBlock]) -> Vec<ChangelogBlock> {
    let shallowest = blocks
        .iter()
        .filter_map(|block| match block {
            ChangelogBlock::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .min();
    let shift = shallowest.map_or(0, |level| level.saturating_sub(2));
    if shift == 0 {
        return blocks.to_vec();
    }
    blocks
        .iter()
        .map(|block| match block {
            ChangelogBlock::Heading { level, text } => ChangelogBlock::Heading {
                level: level - shift,
                text: text.clone(),
            },
            other => other.clone(),
        })
        .collect()
}

pub fn span_text(span: &ChangelogSpan) -> String {
    match span {
        ChangelogSpan::Text(text) | ChangelogSpan::Strong(text) | ChangelogSpan::Code(text) => {
            text.clone()
        }
        ChangelogSpan::Link { text, .. } => text.clone(),
        ChangelogSpan::Issue { number, label, .. } => {
            label.clone().unwrap_or_else(|| format!("#{number}"))
        }
    }
}

fn spans_text(spans: &[ChangelogSpan]) -> String {
    spans.iter().map(span_text).collect()
}

/// Every word of a note, for a search box.
pub fn note_text(blocks: &[ChangelogBlock]) -> String {
    fn items(list: &[ChangelogListItem], out: &mut Vec<String>) {
        for item in list {
            out.push(spans_text(&item.spans));
            if let Some(change) = &item.change {
                out.push(format!("{}: {} {}", change.label, change.old, change.new));
            }
            items(&item.children, out);
        }
    }
    let mut out = Vec::new();
    for block in blocks {
        match block {
            ChangelogBlock::Heading { text, .. } | ChangelogBlock::CodeBlock { text } => {
                out.push(text.clone())
            }
            ChangelogBlock::Unit { name, .. } => out.push(name.clone()),
            ChangelogBlock::List { items: list } => items(list, &mut out),
            ChangelogBlock::HistoricalBalance { blocks, .. } => out.push(note_text(blocks)),
            ChangelogBlock::Provenance { .. } => {}
            ChangelogBlock::Paragraph { spans } => out.push(spans_text(spans)),
        }
    }
    out.join("\n")
}

/// A list item that only captions its children ("Water speed:"), naming the
/// stat its children's value lines are about.
fn stat_caption(item: &ChangelogListItem) -> Option<String> {
    if item.change.is_some() || item.spans.is_empty() {
        return None;
    }
    let mut text = String::new();
    for span in &item.spans {
        match span {
            ChangelogSpan::Text(part) | ChangelogSpan::Strong(part) => text.push_str(part),
            _ => return None,
        }
    }
    let text = text.trim();
    text.ends_with(':').then(|| text.to_string())
}

/// What a panel with a note reader gives the shared rendering.
pub trait ReaderHost: Sized + 'static {
    fn reader(&self) -> &NoteReader;
    fn reader_mut(&mut self) -> &mut NoteReader;
    fn core(&self) -> &Entity<Core>;
    /// The first row of the note's list: the jump row and the panel's notices.
    fn render_lead(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement;
}

/// One note on screen: its rows, sections and scroll positions.
pub struct NoteReader {
    prefix: &'static str,
    pub list: ListState,
    toc: ListState,
    toc_focus: Rc<[FocusHandle]>,
    blocks: Rc<Vec<ChangelogBlock>>,
    skip_first: bool,
    rows: Vec<Row>,
    row_of: HashMap<Vec<u32>, usize>,
    sections: Vec<Section>,
    section_rows: Vec<usize>,
    selection: String,
    /// A section chosen in the contents, current until the reader scrolls.
    pinned: Option<usize>,
    scrolled: Rc<Cell<bool>>,
    shown_active: Option<usize>,
    copied: Option<usize>,
    copied_timer: Option<Task<()>>,
}

impl NoteReader {
    pub fn new(prefix: &'static str) -> Self {
        // A note is a finite document. Measure its blocks once per content or
        // width change, then keep painting only the visible rows.
        let list = ListState::new(1, ListAlignment::Top, px(800.)).measure_all();
        let scrolled = Rc::new(Cell::new(false));
        let flag = scrolled.clone();
        list.set_scroll_handler(move |_, _, _| flag.set(true));
        Self {
            prefix,
            list,
            toc: ListState::new(0, ListAlignment::Top, px(200.)),
            toc_focus: Rc::default(),
            blocks: Rc::new(Vec::new()),
            skip_first: false,
            rows: vec![Row::Lead],
            row_of: HashMap::new(),
            sections: Vec::new(),
            section_rows: Vec::new(),
            selection: String::new(),
            pinned: None,
            scrolled,
            shown_active: None,
            copied: None,
            copied_timer: None,
        }
    }

    /// Show a note. A different selection opens at its top; the same one
    /// refreshed keeps its place.
    pub fn set_note<V>(
        &mut self,
        selection: &str,
        blocks: Vec<ChangelogBlock>,
        skip_first: bool,
        historical_label: &str,
        cx: &mut Context<V>,
    ) {
        let same_selection = self.selection == selection;
        if same_selection && *self.blocks == blocks && self.skip_first == skip_first {
            self.list.remeasure_items(0..1);
            return;
        }
        let rows = note_rows(&blocks, skip_first);
        let sections = note_sections(&blocks, skip_first, historical_label);
        let row_of: HashMap<Vec<u32>, usize> = rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| match row {
                Row::Block { path, .. } | Row::HistoricalHead { path } => {
                    Some((path.clone(), index))
                }
                Row::Lead => None,
            })
            .collect();
        self.section_rows = sections
            .iter()
            .map(|section| row_of.get(&section.path).copied().unwrap_or(0))
            .collect();
        self.toc_focus = sections.iter().map(|_| cx.focus_handle()).collect();
        // Reset invalidates all cached heights, including on a branch refresh.
        let top = self.list.logical_scroll_top();
        let toc_top = self.toc.logical_scroll_top();
        self.list.reset(rows.len());
        self.toc.reset(sections.len());
        if same_selection {
            self.list.scroll_to(top);
            if toc_top.item_ix < sections.len() {
                self.toc.scroll_to(toc_top);
            }
        } else {
            self.pinned = None;
            self.shown_active = None;
            self.copied = None;
            self.copied_timer = None;
        }
        self.rows = rows;
        self.row_of = row_of;
        self.sections = sections;
        self.blocks = Rc::new(blocks);
        self.skip_first = skip_first;
        self.selection = selection.to_string();
    }

    /// Nothing to read: only the lead row stays.
    pub fn clear(&mut self, selection: &str) {
        if self.rows.len() == 1 && self.selection == selection {
            self.list.remeasure_items(0..1);
            return;
        }
        self.list.reset(1);
        self.toc.reset(0);
        self.rows = vec![Row::Lead];
        self.row_of.clear();
        self.sections.clear();
        self.section_rows.clear();
        self.toc_focus = Rc::default();
        self.blocks = Rc::new(Vec::new());
        self.selection = selection.to_string();
        self.pinned = None;
        self.copied = None;
        self.copied_timer = None;
    }

    /// The lead row's content changed.
    pub fn remeasure_lead(&self) {
        self.list.remeasure_items(0..1);
    }

    /// Scroll to a section, and keep it current until the reader scrolls.
    pub fn jump_to(&mut self, section: usize) {
        let Some(row) = self.section_rows.get(section).copied() else {
            return;
        };
        self.pinned = Some(section);
        self.scrolled.set(false);
        self.list.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: px(0.),
        });
    }

    /// Scroll to a block by its path, or the nearest enclosing one.
    pub fn jump_to_path(&mut self, path: &[u32]) -> bool {
        let mut path = path.to_vec();
        while !path.is_empty() {
            if let Some(row) = self.row_of.get(&path).copied() {
                self.pinned = self.section_rows.iter().rposition(|start| *start <= row);
                self.scrolled.set(false);
                self.list.scroll_to(ListOffset {
                    item_ix: row,
                    offset_in_item: px(0.),
                });
                return true;
            }
            path.pop();
        }
        false
    }

    /// The section the reader is in, from the scroll position: the last
    /// section whose start has passed a line a little below the top.
    pub fn active_section(&mut self) -> Option<usize> {
        if self.scrolled.replace(false) {
            self.pinned = None;
        }
        if self.pinned.is_some() {
            return self.pinned;
        }
        if self.sections.is_empty() {
            return None;
        }
        let top = self.list.logical_scroll_top();
        let moved = top.item_ix > 0 || top.offset_in_item > px(0.);
        if moved && self.list.is_scrolled_to_end() == Some(true) {
            return Some(self.sections.len() - 1);
        }
        let mut current = 0;
        for (index, row) in self.section_rows.iter().enumerate() {
            if *row <= top.item_ix {
                current = index;
            } else {
                let viewport = self.list.viewport_bounds();
                let near = self
                    .list
                    .bounds_for_item(*row)
                    .is_some_and(|bounds| bounds.top() - viewport.top() <= px(72.));
                if near {
                    current = index;
                }
                break;
            }
        }
        Some(current)
    }

    fn keep_contents_in_view(&mut self, active: Option<usize>) {
        if active != self.shown_active {
            if let Some(index) = active {
                self.toc.scroll_to_reveal_item(index);
            }
            self.shown_active = active;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrevKind {
    None,
    Heading,
    List,
    Other,
}

fn prev_block_kind(rows: &[Row], blocks: &[ChangelogBlock], ix: usize) -> PrevKind {
    let Some(prev) = ix.checked_sub(1).and_then(|i| rows.get(i)) else {
        return PrevKind::None;
    };
    match prev {
        Row::Lead => PrevKind::None,
        Row::HistoricalHead { .. } => PrevKind::Heading,
        Row::Block { path, .. } => match block_at(blocks, path) {
            Some(ChangelogBlock::Heading { .. }) => PrevKind::Heading,
            Some(ChangelogBlock::List { .. }) => PrevKind::List,
            Some(_) => PrevKind::Other,
            None => PrevKind::None,
        },
    }
}

/// The note's list, filling its column. Its scrollbar lives on the outer
/// `note_body` so it sits on the panel's right edge, past the contents column.
pub fn note_list<V: ReaderHost>(this: &V, cx: &mut Context<V>) -> impl IntoElement {
    let prefix = this.reader().prefix;
    div()
        .id(SharedString::from(format!("{prefix}-note-list")))
        .role(Role::Document)
        .flex_1()
        .min_w_0()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            list(this.reader().list.clone(), cx.processor(render_row::<V>))
                .flex_1()
                .min_h_0()
                .w_full(),
        )
}

fn note_padding(window: &Window, cx: &App) -> (f32, f32, f32) {
    if super::widgets::is_compact_height(window) {
        (12., 14., 24.)
    } else if super::widgets::note_width(window, cx) <= 560. {
        (18., 18., 32.)
    } else {
        (24., 28., 48.)
    }
}

fn render_row<V: ReaderHost>(
    this: &mut V,
    ix: usize,
    window: &mut Window,
    cx: &mut Context<V>,
) -> AnyElement {
    let (pad_top, pad_x, pad_bottom) = note_padding(window, cx);
    if ix == 0 {
        return div()
            .w_full()
            .max_w(px(NOTE_MEASURE + 2. * pad_x))
            .px(px(pad_x))
            .pt(px(pad_top))
            .child(this.render_lead(window, cx))
            .into_any_element();
    }
    let reader = this.reader();
    let Some(row) = reader.rows.get(ix).cloned() else {
        return div().into_any_element();
    };
    let blocks = reader.blocks.clone();
    let prev = prev_block_kind(&reader.rows, &blocks, ix);
    let colors = tokens(cx).clone();
    let first = ix == 1;
    let body = match &row {
        Row::Lead => div().into_any_element(),
        Row::HistoricalHead { path } => match block_at(&blocks, path) {
            Some(ChangelogBlock::HistoricalBalance {
                patch_id,
                source_url,
                unavailable,
                ..
            }) => historical_head(
                ix,
                patch_id,
                source_url,
                *unavailable,
                first,
                this.core().clone(),
                &colors,
            ),
            _ => div().into_any_element(),
        },
        Row::Block { path, offset } => match block_at(&blocks, path) {
            Some(block) => render_block(this, ix, block, *offset, first, prev, &colors, cx),
            None => div().into_any_element(),
        },
    };
    let last = ix + 1 == this.reader().rows.len();
    div()
        .w_full()
        .max_w(px(NOTE_MEASURE + 2. * pad_x))
        .px(px(pad_x))
        .when(last, |row| row.pb(px(pad_bottom)))
        .child(body)
        .into_any_element()
}

fn heading_size(level: u8) -> f32 {
    match level {
        2 => 20.,
        3 => 17.,
        _ => 14.,
    }
}

fn heading(level: u8, text: String, first: bool, colors: &Tokens) -> Div {
    let top = if first {
        0.
    } else {
        match level {
            2 => 32.,
            3 => 24.,
            _ => 20.,
        }
    };
    div()
        .pt(px(top))
        .pb(px(10.))
        .text_size(px(heading_size(level)))
        .font_weight(FontWeight(650.))
        .text_color(if level >= 4 {
            colors.muted
        } else {
            colors.text
        })
        .child(text)
}

#[allow(clippy::too_many_arguments)]
fn render_block<V: ReaderHost>(
    this: &mut V,
    ix: usize,
    block: &ChangelogBlock,
    offset: u8,
    first: bool,
    prev: PrevKind,
    colors: &Tokens,
    cx: &mut Context<V>,
) -> AnyElement {
    let id = |part: &str| SharedString::from(format!("note-{ix}-{part}"));
    match block {
        ChangelogBlock::Heading { level, text } => {
            // The page title is the one level 1; the note's sections start at 2.
            let level = (level + offset).clamp(2, 6);
            div()
                .id(id("heading"))
                .role(Role::Heading)
                .aria_level(level as usize)
                .aria_label(text.clone())
                .child(heading(level, text.clone(), first, colors))
                .into_any_element()
        }
        ChangelogBlock::Paragraph { spans } => div()
            .id(id("paragraph"))
            .role(Role::Paragraph)
            .aria_label(spans_text(spans))
            .pb(px(12.))
            .text_size(px(14.))
            .line_height(px(23.))
            .text_color(colors.text)
            .child(rich_text(id("text"), spans, colors))
            .into_any_element(),
        ChangelogBlock::Unit { units, name } => {
            // `.changelog-unit`: separated from a previous unit's list by a
            // top hairline; directly after a heading or jump bar, no rule.
            let after_heading = first || prev == PrevKind::Heading;
            div()
                .id(id("unit"))
                .role(Role::Heading)
                .aria_level((4 + offset).min(6) as usize)
                .aria_label(name.clone())
                .when(after_heading, |row| row.pt(px(if first { 0. } else { 8. })))
                .when(!after_heading, |row| {
                    row.mt(px(24.))
                        .pt(px(16.))
                        .border_t_1()
                        .border_color(colors.border)
                })
                .pb(px(8.))
                .flex()
                .items_center()
                .gap(colors.space(3))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .gap(colors.space(1))
                        .children(units.iter().enumerate().filter_map(|(index, unit)| {
                            openable_link(&unit.icon_url).map(|url| unit_icon(url, index, colors))
                        })),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(17.))
                        .font_weight(FontWeight(650.))
                        .text_color(colors.text)
                        .child(name.clone()),
                )
                .into_any_element()
        }
        ChangelogBlock::List { items } => div()
            .id(id("list"))
            .role(Role::List)
            .when(prev == PrevKind::List, |el| {
                el.mt(px(12.))
                    .pt(colors.space(4))
                    .border_t_1()
                    .border_color(colors.border)
            })
            .pb(px(12.))
            .pl(px(4.))
            .text_size(px(14.))
            .line_height(px(23.))
            .text_color(colors.text)
            .child(list_items(&format!("note-{ix}"), items, None, colors))
            .into_any_element(),
        ChangelogBlock::CodeBlock { text } => code_block(this, ix, text, colors, cx),
        ChangelogBlock::Provenance {
            source_url,
            evidence_url,
        } => {
            let mut spans = vec![ChangelogSpan::Link {
                text: t("changelog.provenance.source"),
                url: source_url.clone(),
            }];
            if !evidence_url.is_empty() {
                spans.push(ChangelogSpan::Text(" \u{b7} ".into()));
                spans.push(ChangelogSpan::Link {
                    text: t("changelog.provenance.evidence"),
                    url: evidence_url.clone(),
                });
            }
            div()
                .id(id("provenance"))
                .mt(colors.space(4))
                .pt(colors.space(3))
                .border_t_1()
                .border_color(colors.border)
                .flex()
                .flex_col()
                .text_size(px(12.))
                .line_height(px(19.2))
                .text_color(colors.muted)
                .child(rich_text(id("provenance-links"), &spans, colors))
                .child(crate::i18n::label("changelog.provenance.editorial"))
                .into_any_element()
        }
        // Drawn through its rows: `Row::HistoricalHead` and its blocks.
        ChangelogBlock::HistoricalBalance { .. } => div().into_any_element(),
    }
}

fn unit_icon(url: String, index: usize, colors: &Tokens) -> AnyElement {
    let tile = colors.surface_raised;
    div()
        .id(("unit-icon", index))
        .size(px(48.))
        .flex_none()
        .rounded(colors.radius("sm"))
        .overflow_hidden()
        .bg(tile)
        .child(
            // The tile has a fixed size. Request its image at prepaint so
            // measuring a long note does not fetch every offscreen icon.
            canvas(
                move |bounds, window, cx| {
                    let mut image = crate::http::pictures::img(SharedString::from(url))
                        .size(px(48.))
                        .object_fit(ObjectFit::Contain)
                        .with_fallback(move || div().size(px(48.)).bg(tile).into_any_element())
                        .into_any_element();
                    image.layout_as_root(bounds.size.map(AvailableSpace::Definite), window, cx);
                    image.prepaint_at(bounds.origin, window, cx);
                    image
                },
                |_, mut image, window, cx| image.paint(window, cx),
            )
            .size_full(),
        )
        .into_any_element()
}

/// A run of text with its strong, code, link and issue spans styled, and the
/// links opening in the browser.
pub fn rich_text(id: SharedString, spans: &[ChangelogSpan], colors: &Tokens) -> InteractiveText {
    let mut text = String::new();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut links: Vec<(Range<usize>, String)> = Vec::new();
    for span in spans {
        let start = text.len();
        text.push_str(&span_text(span));
        let range = start..text.len();
        if range.is_empty() {
            continue;
        }
        match span {
            ChangelogSpan::Strong(_) => highlights.push((
                range,
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            )),
            ChangelogSpan::Code(_) => highlights.push((
                range,
                HighlightStyle {
                    background_color: Some(colors.surface_raised),
                    ..Default::default()
                },
            )),
            ChangelogSpan::Link { url, .. } | ChangelogSpan::Issue { url, .. } => {
                if let Some(target) = openable_link(url) {
                    highlights.push((
                        range.clone(),
                        HighlightStyle {
                            color: Some(colors.text),
                            underline: Some(UnderlineStyle {
                                thickness: px(1.),
                                color: Some(colors.subtle),
                                wavy: false,
                            }),
                            ..Default::default()
                        },
                    ));
                    links.push((range, target));
                }
            }
            ChangelogSpan::Text(_) => {}
        }
    }
    let ranges: Vec<Range<usize>> = links.iter().map(|(range, _)| range.clone()).collect();
    let targets: Vec<String> = links.into_iter().map(|(_, target)| target).collect();
    InteractiveText::new(id, StyledText::new(text).with_highlights(highlights)).on_click(
        ranges,
        move |index, _, cx| {
            if let Some(target) = targets.get(index) {
                cx.open_url(target);
            }
        },
    )
}

/// `Label: old → new`, the old value struck through and the new one in the
/// buff or nerf colour when its effect on the unit is known. Drawn as the
/// web's `.changelog-change` (`changelog-blocks.css`): 6 px gap, semibold
/// label and new value, muted struck-through old value, subtle 12 px arrow.
fn change_row_with_verdict(
    change: &ChangelogChange,
    verdict: Option<Verdict>,
    colors: &Tokens,
) -> AnyElement {
    let new_color = match verdict {
        Some(Verdict::Buff) => colors.color("ok-text"),
        Some(Verdict::Nerf) => colors.color("error-text"),
        None => colors.text,
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text)
                .child(format!("{}:", change.label)),
        )
        .when(!change.old.is_empty(), |row| {
            row.child(
                div()
                    .text_color(colors.muted)
                    .line_through()
                    .child(change.old.clone()),
            )
        })
        .child(icon("arrowRight").size(px(12.)).text_color(colors.subtle))
        .when(!change.new.is_empty(), |row| {
            row.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(new_color)
                    .child(change.new.clone()),
            )
        })
        .into_any_element()
}

fn change_description_with_verdict(change: &ChangelogChange, verdict: Option<Verdict>) -> String {
    let verdict = match verdict {
        Some(Verdict::Buff) => format!(" ({})", t("changelog.units.verdict.buff")),
        Some(Verdict::Nerf) => format!(" ({})", t("changelog.units.verdict.nerf")),
        None => String::new(),
    };
    format!(
        "{}: {} \u{2192} {}{verdict}",
        change.label, change.old, change.new
    )
}

fn list_items(
    prefix: &str,
    items: &[ChangelogListItem],
    context: Option<&str>,
    colors: &Tokens,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .children(items.iter().enumerate().map(|(index, item)| {
            let id = format!("{prefix}-{index}");
            let marker = match item.ordinal {
                Some(number) => format!("{number}."),
                None => "\u{2022}".to_string(),
            };
            let (label, content): (String, AnyElement) = match &item.change {
                Some(change) => {
                    let verdict = changelog_verdict(change, context);
                    (
                        change_description_with_verdict(change, verdict),
                        change_row_with_verdict(change, verdict, colors),
                    )
                }
                None => (
                    spans_text(&item.spans),
                    rich_text(SharedString::from(format!("{id}-t")), &item.spans, colors)
                        .into_any_element(),
                ),
            };
            let caption = stat_caption(item);
            div()
                .id(SharedString::from(format!("{id}-item")))
                .role(Role::ListItem)
                .aria_label(label)
                .flex()
                .gap(colors.space(2))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(14.))
                        .text_color(colors.subtle)
                        .child(marker),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(content)
                        .when(!item.children.is_empty(), |column| {
                            column.child(div().pt(px(4.)).pb(px(6.)).child(list_items(
                                &id,
                                &item.children,
                                caption.as_deref(),
                                colors,
                            )))
                        }),
                )
        }))
}

fn code_block<V: ReaderHost>(
    this: &mut V,
    ix: usize,
    text: &str,
    colors: &Tokens,
    cx: &mut Context<V>,
) -> AnyElement {
    let copied = this.reader().copied == Some(ix);
    let label = t(if copied {
        "changelog.codeCopied"
    } else {
        "changelog.copyCode"
    });
    let mono = cx.theme().mono_font_family.clone();
    let content = text.to_string();
    let copy_icon = if copied {
        icon("check")
            .size(px(16.))
            .text_color(colors.color("ok-text"))
    } else {
        icon("copy").size(px(16.))
    };
    div()
        .id(SharedString::from(format!("note-{ix}-code")))
        .role(Role::Group)
        .aria_label(crate::i18n::label("changelog.codeBlock"))
        .mb(colors.space(4))
        .flex()
        .items_start()
        .bg(colors.surface_raised)
        .border_1()
        .border_color(colors.border)
        .rounded(colors.radius("sm"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .p(colors.space(4))
                .font_family(mono)
                .text_size(px(13.))
                .line_height(px(20.8))
                .text_color(colors.text)
                .child(text.to_string()),
        )
        .child(
            crate::controls::button(SharedString::from(format!("note-{ix}-copy")))
                .ghost()
                .w(px(32.))
                .h(px(32.))
                .mt(colors.space(2))
                .mr(colors.space(2))
                .bg(colors.surface)
                .icon(copy_icon)
                .tooltip(label.clone())
                .accessibility_label(label)
                .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(content.clone()));
                    this.reader_mut().copied = Some(ix);
                    let timer = cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs(2))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            if this.reader().copied == Some(ix) {
                                this.reader_mut().copied = None;
                                cx.notify();
                            }
                        });
                    });
                    this.reader_mut().copied_timer = Some(timer);
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn historical_head(
    ix: usize,
    patch_id: &str,
    source_url: &str,
    unavailable: bool,
    first: bool,
    core: Entity<Core>,
    colors: &Tokens,
) -> AnyElement {
    let title = t("changelog.historicalBalance");
    let patch = patch_id.to_string();
    let source_spans = [ChangelogSpan::Link {
        text: t("changelog.historicalBalanceSource"),
        url: source_url.to_string(),
    }];
    div()
        .id(SharedString::from(format!("note-{ix}-historical")))
        .when(!first, |el| {
            el.mt(px(32.))
                .pt(colors.space(2))
                .border_t_1()
                .border_color(colors.border)
        })
        .flex()
        .flex_col()
        .pb(px(12.))
        .child(
            div()
                .id(SharedString::from(format!("note-{ix}-historical-heading")))
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title.clone())
                .pt(px(if first { 0. } else { 24. }))
                .pb(px(10.))
                .text_size(px(20.))
                .font_weight(FontWeight(650.))
                .text_color(colors.text)
                .child(title),
        )
        .child(
            div()
                .pb(px(12.))
                .text_size(px(14.))
                .line_height(px(23.))
                .child(rich_text(
                    SharedString::from(format!("note-{ix}-historical-source")),
                    &source_spans,
                    colors,
                )),
        )
        .when(unavailable, |head| {
            head.child(
                div()
                    .id(SharedString::from(format!("note-{ix}-historical-status")))
                    .role(Role::Status)
                    .aria_label(crate::i18n::label("changelog.historicalBalanceUnavailable"))
                    .pb(px(12.))
                    .text_size(px(14.))
                    .line_height(px(23.))
                    .text_color(colors.muted)
                    .child(crate::i18n::label("changelog.historicalBalanceUnavailable")),
            )
            .child(
                div().child(
                    crate::controls::button(SharedString::from(format!(
                        "note-{ix}-historical-retry"
                    )))
                    .h(px(32.))
                    .px(px(12.))
                    .label(crate::i18n::label("changelog.retry"))
                    .on_click(move |_, _, cx| {
                        core.read(cx)
                            .dispatch(ChangelogCommand::Select { id: patch.clone() })
                    }),
                ),
            )
        })
        .into_any_element()
}

/// The contents column beside the note (`.changelog-toc`).
pub fn contents_column<V: ReaderHost>(this: &mut V, cx: &mut Context<V>) -> AnyElement {
    let active = this.reader_mut().active_section();
    this.reader_mut().keep_contents_in_view(active);
    let colors = tokens(cx).clone();
    let reader = this.reader();
    let prefix = reader.prefix;
    let toc_list = reader.toc.clone();
    div()
        .id(SharedString::from(format!("{prefix}-contents")))
        .role(Role::Navigation)
        .aria_label(crate::i18n::label("changelog.contents"))
        .w(px(CONTENTS_WIDTH))
        .mr(px(22.))
        .flex_none()
        .flex()
        .flex_col()
        .min_h_0()
        .py(px(24.))
        .gap(colors.space(2))
        .child(
            // Align the title with the first level of entries.
            div()
                .pl(px(13.))
                .text_size(px(12.))
                .font_weight(FontWeight(650.))
                .text_color(colors.muted)
                .child(crate::i18n::label("changelog.contents")),
        )
        .child(
            list(
                toc_list,
                cx.processor(move |this: &mut V, index: usize, _, cx| {
                    contents_row(this, index, active, cx)
                }),
            )
            .flex_1()
            .min_h_0()
            .w_full(),
        )
        .into_any_element()
}

fn contents_row<V: ReaderHost>(
    this: &mut V,
    index: usize,
    active: Option<usize>,
    cx: &mut Context<V>,
) -> AnyElement {
    let colors = tokens(cx).clone();
    let reader = this.reader();
    let Some(section) = reader.sections.get(index).cloned() else {
        return div().into_any_element();
    };
    let current = active == Some(index);
    let tab_stop = current || (active.is_none() && index == 0);
    let focus = reader.toc_focus[index].clone().tab_stop(tab_stop);
    let handles = reader.toc_focus.clone();
    let count = handles.len();
    // `.changelog-toc-item`: 12 px of indent per level, a 1 px left rail that
    // turns to `colors.text` for the active section (no background fill),
    // top-level entries at 13 px muted, nested entries at 12 px subtle, and
    // group parents semibold with an 8 px top spacer (except the first entry).
    let nested = section.depth > 1;
    let group = reader
        .sections
        .get(index + 1)
        .is_some_and(|next| next.depth > section.depth);
    let indent = 12. * f32::from(section.depth.max(1));
    let rest = if group {
        colors.muted
    } else if nested {
        colors.subtle
    } else {
        colors.muted
    };
    let icon = section.icon_url.as_deref().and_then(openable_link);
    let has_icon = icon.is_some();
    let item = div()
        .id(SharedString::from(format!(
            "{}-contents-{index}",
            reader.prefix
        )))
        .role(Role::Link)
        .aria_label(section.text.clone())
        .aria_selected(current)
        .track_focus(&focus)
        .w_full()
        .flex()
        .items_center()
        .gap(colors.space(2))
        .pl(px(indent))
        .py(px(if has_icon { 3. } else { 4. }))
        .border_l_1()
        .border_color(if current { colors.text } else { colors.border })
        .text_size(px(if nested { 12. } else { 13. }))
        .line_height(px(if nested { 16.2 } else { 17.55 }))
        .text_color(if current { colors.text } else { rest })
        .when(current || group, |row| {
            row.font_weight(FontWeight::SEMIBOLD)
        })
        .cursor_pointer()
        .hover(|row| row.text_color(colors.text))
        .focus_visible(|row| row.bg(colors.surface_hover).text_color(colors.text))
        .when_some(icon, |row, url| {
            let tile = colors.surface_raised;
            row.child(
                div()
                    .size(px(24.))
                    .flex_none()
                    .rounded(px(3.))
                    .overflow_hidden()
                    .child(
                        crate::http::pictures::img(SharedString::from(url))
                            .size(px(24.))
                            .object_fit(ObjectFit::Contain)
                            .with_fallback(move || div().size(px(24.)).bg(tile).into_any_element()),
                    ),
            )
        })
        .child(
            div()
                .min_w_0()
                .flex_1()
                .when(nested, |el| el.truncate())
                .child(section.text.clone()),
        )
        .on_click(cx.listener(move |this: &mut V, _, _, cx| {
            this.reader_mut().jump_to(index);
            cx.notify();
        }))
        .on_key_down(
            cx.listener(move |this: &mut V, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() || count == 0 {
                    return;
                }
                let next = match event.keystroke.key.as_str() {
                    "up" => index.saturating_sub(1),
                    "down" => (index + 1).min(count - 1),
                    "home" => 0,
                    "end" => count - 1,
                    "enter" | "space" => {
                        this.reader_mut().jump_to(index);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                };
                this.reader().toc.scroll_to_reveal_item(next);
                handles[next].focus(window, cx);
                cx.stop_propagation();
            }),
        );
    if group && index > 0 {
        // Keep the 1 px vertical rail unbroken across the 8 px group gap.
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(colors.space(2))
                    .border_l_1()
                    .border_color(colors.border),
            )
            .child(item)
            .into_any_element()
    } else {
        item.into_any_element()
    }
}

/// The top-level sections as a row of jump links, for a surface too narrow
/// for the contents column.
pub fn jump_row<V: ReaderHost>(this: &V, cx: &mut Context<V>) -> Option<AnyElement> {
    let reader = this.reader();
    let top: Vec<(usize, String)> = reader
        .sections
        .iter()
        .enumerate()
        .filter(|(_, section)| section.depth == 1)
        .map(|(index, section)| (index, section.text.clone()))
        .collect();
    if top.len() <= 1 {
        return None;
    }
    let colors = tokens(cx).clone();
    let prefix = reader.prefix;
    Some(
        div()
            .id(SharedString::from(format!("{prefix}-jump")))
            .role(Role::Navigation)
            .aria_label(crate::i18n::label("changelog.contents"))
            .flex()
            .flex_wrap()
            .gap(px(6.))
            // Set off from the note by a rule, as `.changelog-jump`.
            .pb(colors.space(4))
            .mb(colors.space(4))
            .border_b_1()
            .border_color(colors.border)
            .children(top.into_iter().map(|(index, text)| {
                // A pill per section (`.changelog-jump-item`): 12 px on the
                // raised surface. The kit sets a label in its own size, so the
                // text is a child and named separately.
                crate::controls::button(SharedString::from(format!("{prefix}-jump-{index}")))
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(colors.radius("pill"))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border)
                    .font_weight(FontWeight::NORMAL)
                    .accessibility_label(text.clone())
                    .child(div().text_size(px(12.)).child(text))
                    .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                        this.reader_mut().jump_to(index);
                        cx.notify();
                    }))
            }))
            .into_any_element(),
    )
}

/// The note surface: the list, the contents beside it when it has room, and
/// one scrollbar on the panel's right edge (past the contents column).
pub fn note_body<V: ReaderHost>(this: &mut V, wide: bool, cx: &mut Context<V>) -> AnyElement {
    let contents = wide && shows_contents(&this.reader().sections);
    let prefix = this.reader().prefix;
    let handle = this.reader().list.clone();
    div()
        .id(SharedString::from(format!("{prefix}-note-body")))
        .relative()
        .flex()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .pr(crate::scrollbars::GUTTER)
        .child(note_list(this, cx))
        .when(contents, |body| {
            body.gap(px(20.)).child(contents_column(this, cx))
        })
        .vertical_scrollbar(&handle)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::changelog::ChangelogUnit;
    use std::prelude::rust_2021::test;

    fn heading(level: u8, text: &str) -> ChangelogBlock {
        ChangelogBlock::Heading {
            level,
            text: text.into(),
        }
    }

    fn unit(name: &str, icon: &str) -> ChangelogBlock {
        ChangelogBlock::Unit {
            units: vec![ChangelogUnit {
                unit_id: None,
                icon_url: icon.into(),
            }],
            name: name.into(),
        }
    }

    fn paragraph(text: &str) -> ChangelogBlock {
        ChangelogBlock::Paragraph {
            spans: vec![ChangelogSpan::Text(text.into())],
        }
    }

    #[test]
    fn sections_are_headings_and_units() {
        let blocks = vec![
            heading(1, "Game version 3837"),
            heading(2, "Balance"),
            heading(3, "Land"),
            unit("Striker", "https://example.invalid/a.png"),
            paragraph("text"),
            heading(5, "Detail"),
            heading(2, "Bug fixes"),
        ];
        let sections = note_sections(&blocks, true, "Original");
        let summary: Vec<(&str, u8)> = sections
            .iter()
            .map(|s| (s.text.as_str(), s.depth))
            .collect();
        assert_eq!(
            summary,
            [
                ("Balance", 1),
                ("Land", 2),
                ("Striker", 3),
                ("Bug fixes", 1)
            ]
        );
        assert_eq!(
            sections[2].icon_url.as_deref(),
            Some("https://example.invalid/a.png")
        );
        assert_eq!(sections[0].path, [1]);
        assert!(shows_contents(&sections));
    }

    #[test]
    fn original_balance_notes_nest_and_drop_labels() {
        let blocks = vec![
            heading(2, "Balance"),
            ChangelogBlock::HistoricalBalance {
                patch_id: "3761".into(),
                source_url: String::new(),
                unavailable: false,
                blocks: vec![
                    heading(2, "Frigates"),
                    heading(3, "Aeon"),
                    heading(3, "Date: 2024"),
                    unit("Stinger & Vulthoo", ""),
                    heading(4, "Stinger"),
                    heading(3, "Cruisers"),
                ],
            },
        ];
        let sections = note_sections(&blocks, false, "Original");
        let summary: Vec<(&str, u8, Vec<u32>)> = sections
            .iter()
            .map(|s| (s.text.as_str(), s.depth, s.path.clone()))
            .collect();
        assert_eq!(
            summary,
            [
                ("Balance", 1, vec![0]),
                ("Original", 1, vec![1]),
                ("Frigates", 2, vec![1, 0]),
                ("Stinger & Vulthoo", 3, vec![1, 3]),
                ("Cruisers", 3, vec![1, 5]),
            ]
        );
        let rows = note_rows(&blocks, false);
        assert_eq!(rows.len(), 1 + 1 + 1 + 6);
        assert_eq!(rows[2], Row::HistoricalHead { path: vec![1] });
        assert_eq!(
            rows[3],
            Row::Block {
                path: vec![1, 0],
                offset: 1
            }
        );
        assert!(matches!(
            block_at(&blocks, &[1, 3]),
            Some(ChangelogBlock::Unit { .. })
        ));
    }

    #[test]
    fn unavailable_original_notes_show_only_their_head() {
        let blocks = vec![ChangelogBlock::HistoricalBalance {
            patch_id: "3761".into(),
            source_url: String::new(),
            unavailable: true,
            blocks: vec![paragraph("hidden")],
        }];
        assert_eq!(
            note_rows(&blocks, false),
            [Row::Lead, Row::HistoricalHead { path: vec![0] }]
        );
    }

    #[test]
    fn client_release_categories_become_sections() {
        let blocks = vec![heading(3, "Features"), paragraph("x"), heading(4, "Detail")];
        let shifted = as_sections(&blocks);
        assert_eq!(shifted[0], heading(2, "Features"));
        assert_eq!(shifted[2], heading(3, "Detail"));
        assert_eq!(as_sections(&[heading(2, "A")]), [heading(2, "A")]);
    }

    #[test]
    fn note_text_collects_every_word() {
        let blocks = vec![
            heading(2, "Fixes"),
            ChangelogBlock::List {
                items: vec![ChangelogListItem {
                    ordinal: None,
                    spans: vec![
                        ChangelogSpan::Text("Fixed ".into()),
                        ChangelogSpan::Issue {
                            number: "12".into(),
                            url: String::new(),
                            label: None,
                        },
                    ],
                    change: None,
                    children: Vec::new(),
                }],
            },
        ];
        assert_eq!(note_text(&blocks), "Fixes\nFixed #12");
    }

    #[test]
    fn captions_name_the_stat_for_their_children() {
        let item = |spans: Vec<ChangelogSpan>| ChangelogListItem {
            ordinal: None,
            spans,
            change: None,
            children: Vec::new(),
        };
        assert_eq!(
            stat_caption(&item(vec![ChangelogSpan::Strong("Water speed:".into())])).as_deref(),
            Some("Water speed:")
        );
        assert_eq!(
            stat_caption(&item(vec![ChangelogSpan::Text("Speed".into())])),
            None
        );
        assert_eq!(
            stat_caption(&item(vec![ChangelogSpan::Code("x:".into())])),
            None
        );
    }
}
