//! Tab completion of nicknames in the composer, a port of the web client's
//! `nickCompletion.ts`: which Tab presses belong to the message box at all.
//!
//! Tab is the box's while the caret ends a word: it completes the word, cycles
//! a run of candidates, or, for a word nobody here is called, does nothing, so
//! a mistyped name does not throw the writer out of the line (#712). Everywhere
//! else it moves the focus as it does on any page: an empty line, after a
//! space, with a selection, and once the name is complete.

use std::ops::Range;

/// A run of candidates, with the line around the word they stand in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Completion {
    prefix: String,
    suffix: String,
    matches: Vec<String>,
    index: usize,
}

impl Completion {
    /// The nickname the run put in the line.
    pub fn name(&self) -> &str {
        &self.matches[self.index]
    }

    /// The bytes of the line that nickname takes up.
    fn word(&self) -> Range<usize> {
        self.prefix.len()..self.prefix.len() + self.name().len()
    }

    /// Whether the line and the caret are still as the run left them.
    fn stands_in(&self, draft: &str, caret: usize) -> bool {
        caret == self.word().end
            && draft
                .strip_prefix(self.prefix.as_str())
                .and_then(|rest| rest.strip_prefix(self.name()))
                == Some(self.suffix.as_str())
    }
}

/// What a Tab press does.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Press {
    /// Not the box's: the focus moves on.
    Leave,
    /// Kept in the box, which stays as it is.
    Keep,
    /// `word`, in bytes of the line, becomes the run's nickname.
    Complete { word: Range<usize>, run: Completion },
}

/// A Tab press, or with `backwards` a Shift+Tab, at `selection` (in bytes).
/// Shift+Tab only cycles a run and never starts one: it is how the keyboard
/// goes back.
pub(super) fn tab<'a>(
    draft: &str,
    nicknames: impl Iterator<Item = &'a str>,
    active: Option<Completion>,
    backwards: bool,
    selection: Range<usize>,
) -> Press {
    // A selection is an explicit edit range, not an unfinished nickname.
    if !selection.is_empty() {
        return Press::Leave;
    }
    let caret = selection.start;
    if let Some(mut run) = active.filter(|run| run.stands_in(draft, caret)) {
        let count = run.matches.len();
        if count < 2 {
            return Press::Leave;
        }
        let word = run.word();
        run.index = (run.index + if backwards { count - 1 } else { 1 }) % count;
        return Press::Complete { word, run };
    }
    let Some((before, after)) = draft.split_at_checked(caret) else {
        return Press::Leave;
    };
    let partial = before.rsplit(char::is_whitespace).next().unwrap_or("");
    if backwards || partial.is_empty() {
        return Press::Leave;
    }
    let lower = partial.to_lowercase();
    let mut matches: Vec<String> = nicknames
        .filter(|name| name.to_lowercase().starts_with(&lower))
        .map(str::to_owned)
        .collect();
    matches.sort_by_cached_key(|name| name.to_lowercase());
    match matches.as_slice() {
        [] => Press::Keep,
        // Typed out in full already: there is nothing left to complete.
        [only] if only == partial => Press::Leave,
        _ => {
            let start = caret - partial.len();
            Press::Complete {
                word: start..caret,
                run: Completion {
                    prefix: before[..start].to_owned(),
                    suffix: after.to_owned(),
                    matches,
                    index: 0,
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NICKS: [&str; 4] = ["Seraphim", "Sera", "Aeon", "cybran"];

    fn press(draft: &str, active: Option<Completion>, backwards: bool, caret: usize) -> Press {
        tab(draft, NICKS.into_iter(), active, backwards, caret..caret)
    }

    /// The line and caret after a press that completed something.
    fn applied(draft: &str, press: Press) -> (String, usize, Completion) {
        let Press::Complete { word, run } = press else {
            panic!("nothing was completed: {press:?}");
        };
        let mut line = draft.to_owned();
        line.replace_range(word.clone(), run.name());
        (line, word.start + run.name().len(), run)
    }

    #[test]
    fn leaves_when_no_word_is_being_typed() {
        assert_eq!(press("", None, false, 0), Press::Leave);
        assert_eq!(press("", None, true, 0), Press::Leave);
        assert_eq!(press("hello Ser ", None, false, 10), Press::Leave);
        let selected = tab("Ae ser", NICKS.into_iter(), None, false, 3..6);
        assert_eq!(selected, Press::Leave);
    }

    #[test]
    fn keeps_the_press_for_a_word_that_names_nobody() {
        assert_eq!(press("hello zz", None, false, 8), Press::Keep);
        assert_eq!(press("zz, welcome", None, false, 2), Press::Keep);
        assert_eq!(press("hello zz", None, true, 8), Press::Leave);
    }

    #[test]
    fn completes_whatever_the_case_and_cycles_both_ways() {
        let (line, caret, run) = applied("hi ser", press("hi ser", None, false, 6));
        assert_eq!((line.as_str(), caret), ("hi Sera", 7));
        let (line, caret, run) = applied(&line, press(&line, Some(run), false, caret));
        assert_eq!((line.as_str(), caret), ("hi Seraphim", 11));
        let (back, _, _) = applied(&line, press(&line, Some(run.clone()), true, caret));
        assert_eq!(back, "hi Sera");
        let (around, _, _) = applied(&line, press(&line, Some(run), false, caret));
        assert_eq!(around, "hi Sera");
    }

    #[test]
    fn shift_tab_never_starts_a_completion() {
        assert_eq!(press("hi ser", None, true, 6), Press::Leave);
    }

    #[test]
    fn moves_on_once_the_only_candidate_is_in_place() {
        let (line, caret, run) = applied("Ae", press("Ae", None, false, 2));
        assert_eq!(line, "Aeon");
        assert_eq!(press(&line, Some(run), false, caret), Press::Leave);
        assert_eq!(press("Aeon", None, false, 4), Press::Leave);
    }

    #[test]
    fn keeps_the_rest_of_the_line_after_the_caret() {
        let draft = "hi ser, welcome";
        let (line, caret, run) = applied(draft, press(draft, None, false, 6));
        assert_eq!((line.as_str(), caret), ("hi Sera, welcome", 7));
        let (line, caret, _) = applied(&line, press(&line, Some(run), false, caret));
        assert_eq!((line.as_str(), caret), ("hi Seraphim, welcome", 11));
    }

    #[test]
    fn a_moved_caret_starts_a_run_of_its_own() {
        let (line, _, run) = applied("Ae ser", press("Ae ser", None, false, 6));
        let (line, caret, _) = applied(&line, press(&line, Some(run), false, 2));
        assert_eq!((line.as_str(), caret), ("Aeon Sera", 4));
    }

    #[test]
    fn counts_bytes_in_a_line_with_other_scripts() {
        let draft = "привет ser";
        let (line, caret, _) = applied(draft, press(draft, None, false, draft.len()));
        assert_eq!((line.as_str(), caret), ("привет Sera", line.len()));
    }
}
