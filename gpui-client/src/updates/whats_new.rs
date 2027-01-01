//! The What's new popup's content: every change in the running build's notes,
//! by section, highlights first (`whatsNewChanges.ts`, `WhatsNewDialog.tsx`).

use faf_domain::protocol::changelog::{ChangelogBlock, ChangelogListItem};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::Tokens;
use crate::views::changelog::rich_text;

/// The heading `scripts/changelog.mjs` lists the highlights under, in lower
/// case: a contract with that script, compared without regard to case.
const HIGHLIGHTS_HEADING: &str = "highlights";

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The category as the notes name it, or `None` for lines before any
    /// heading.
    pub heading: Option<String>,
    /// Its changes; a nested line stays under the one above it. Never empty.
    pub items: Vec<ChangelogListItem>,
}

impl Section {
    fn is_highlights(&self) -> bool {
        self.heading
            .as_deref()
            .is_some_and(|heading| heading.trim().eq_ignore_ascii_case(HIGHLIGHTS_HEADING))
    }
}

/// Every change in a release's notes, by its top-level headings, highlights
/// first. Empty when the release lists nothing (prose only, or a release from
/// before the changelog snippets).
pub fn sections(blocks: &[ChangelogBlock]) -> Vec<Section> {
    let top = blocks
        .iter()
        .filter_map(|block| match block {
            ChangelogBlock::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .min();
    let mut all = Vec::new();
    let mut current = Section {
        heading: None,
        items: Vec::new(),
    };
    for block in blocks {
        match block {
            ChangelogBlock::Heading { level, text } if Some(*level) == top => {
                let next = Section {
                    heading: Some(text.trim().to_string()),
                    items: Vec::new(),
                };
                all.push(std::mem::replace(&mut current, next));
            }
            ChangelogBlock::List { items } => current.items.extend(items.iter().cloned()),
            _ => {}
        }
    }
    all.push(current);
    let (highlights, rest): (Vec<_>, Vec<_>) = all
        .into_iter()
        .filter(|section| !section.items.is_empty())
        .partition(Section::is_highlights);
    highlights.into_iter().chain(rest).collect()
}

/// The sections as the popup lists them. The lines are the notes' own
/// English, as the Changelog tab shows them.
pub fn body(sections: &[Section], colors: &Tokens) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(colors.space(4))
        .children(sections.iter().enumerate().map(|(index, section)| {
            div()
                .flex()
                .flex_col()
                .gap(colors.space(2))
                .when(index > 0, |column| {
                    column
                        .border_t_1()
                        .border_color(colors.border)
                        .pt(colors.space(4))
                })
                .when_some(section.heading.clone(), |column, heading| {
                    column.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.text)
                            .when(section.is_highlights(), |row| {
                                row.child(crate::theme::icon("star").size(px(16.)))
                            })
                            .child(heading),
                    )
                })
                .child(change_list(&section.items, &format!("s{index}"), colors))
        }))
}

/// A section's lines, a nested line under the one above it.
fn change_list(items: &[ChangelogListItem], path: &str, colors: &Tokens) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(colors.space(2))
        .text_size(px(13.))
        .line_height(relative(1.55))
        .children(items.iter().enumerate().map(|(index, item)| {
            let path = format!("{path}-{index}");
            div()
                .flex()
                .flex_col()
                .gap(colors.space(1))
                .child(
                    div()
                        .flex()
                        .gap(colors.space(2))
                        .child(
                            div()
                                .flex_none()
                                .text_color(colors.subtle)
                                .child("\u{2022}"),
                        )
                        .child(div().flex_1().min_w_0().child(rich_text(
                            SharedString::from(format!("whats-new-{path}")),
                            &item.spans,
                            colors,
                        ))),
                )
                .when(!item.children.is_empty(), |line| {
                    line.child(div().pl(colors.space(4)).child(change_list(
                        &item.children,
                        &path,
                        colors,
                    )))
                })
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::changelog::ChangelogSpan;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn heading(level: u8, text: &str) -> ChangelogBlock {
        ChangelogBlock::Heading {
            level,
            text: text.into(),
        }
    }

    fn list(lines: &[&str]) -> ChangelogBlock {
        ChangelogBlock::List {
            items: lines
                .iter()
                .map(|line| ChangelogListItem {
                    ordinal: None,
                    spans: vec![ChangelogSpan::Text((*line).into())],
                    change: None,
                    children: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn highlights_lead_and_empty_sections_drop() {
        let blocks = vec![
            list(&["Before any heading"]),
            heading(2, "Fixes"),
            list(&["One", "Two"]),
            heading(2, "Other"),
            heading(2, " HIGHLIGHTS "),
            list(&["Big one"]),
        ];
        let found = sections(&blocks);
        let headings: Vec<_> = found.iter().map(|s| s.heading.as_deref()).collect();
        assert_eq!(headings, [Some("HIGHLIGHTS"), None, Some("Fixes")]);
        assert_eq!(found[2].items.len(), 2);
    }

    #[test]
    fn deeper_headings_stay_inside_their_section() {
        let blocks = vec![
            heading(2, "Features"),
            heading(3, "Chat"),
            list(&["Mentions"]),
        ];
        let found = sections(&blocks);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].heading.as_deref(), Some("Features"));
    }

    #[test]
    fn prose_only_notes_list_nothing() {
        let blocks = vec![ChangelogBlock::Paragraph {
            spans: vec![ChangelogSpan::Text("Thanks".into())],
        }];
        assert!(sections(&blocks).is_empty());
    }
}
