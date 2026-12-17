//! The filter draft, a port of `ui/src/features/events/useEventsQueryDraft.ts`:
//! filters apply locally at once, the slice is told (typing after a pause,
//! everything else at once), and the slice's echo of what was sent never
//! replaces newer typing. A change that did not come from here is adopted.

use faf_domain::state::EventsQuery;

#[derive(Debug, Default)]
pub struct QueryDraft {
    /// What the tab filters by right now.
    pub current: EventsQuery,
    /// What was sent and has not come back yet, oldest first.
    sent: Vec<EventsQuery>,
    /// What the slice last said, to tell an echo from a no-op.
    known: EventsQuery,
}

impl QueryDraft {
    pub fn new(query: EventsQuery) -> Self {
        Self {
            current: query.clone(),
            sent: Vec::new(),
            known: query,
        }
    }

    /// Change the free text. Sent later, with [`Self::deliver`].
    pub fn set_text(&mut self, text: String) {
        self.current.text = text;
    }

    /// Change anything, and return the query to send now.
    pub fn patch(&mut self, change: impl FnOnce(&mut EventsQuery)) -> EventsQuery {
        change(&mut self.current);
        self.deliver()
    }

    /// The query to send for the current draft, remembered as sent.
    pub fn deliver(&mut self) -> EventsQuery {
        let next = self.current.clone();
        if next != self.known {
            self.sent.push(next.clone());
        }
        next
    }

    /// The slice's query changed. Returns whether the draft adopted it, which
    /// means the search box must show its text and any pending send is void.
    pub fn echo(&mut self, query: &EventsQuery) -> bool {
        // Only a change counts: the slice also changes when the catalogue
        // loads, and that must not void typing that is still on its way.
        if *query == self.known {
            return false;
        }
        self.known = query.clone();
        if let Some(index) = self.sent.iter().position(|sent| sent == query) {
            self.sent.drain(..=index);
            return false;
        }
        self.sent.clear();
        if self.current == *query {
            return false;
        }
        self.current = query.clone();
        true
    }

    pub fn filtered(&self) -> bool {
        !self.current.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::state::EventCategory;
    use std::prelude::rust_2021::test;

    fn text(value: &str) -> EventsQuery {
        EventsQuery {
            text: value.into(),
            ..EventsQuery::default()
        }
    }

    #[test]
    fn an_echo_of_older_typing_does_not_replace_newer_typing() {
        let mut draft = QueryDraft::new(EventsQuery::default());
        draft.set_text("do".into());
        draft.deliver();
        draft.set_text("dojo".into());
        draft.deliver();
        assert!(!draft.echo(&text("do")));
        assert_eq!(draft.current.text, "dojo");
        assert!(!draft.echo(&text("dojo")));
        assert_eq!(draft.current.text, "dojo");
    }

    #[test]
    fn an_unchanged_slice_query_voids_nothing() {
        let mut draft = QueryDraft::new(EventsQuery::default());
        draft.set_text("dojo".into());
        assert!(!draft.echo(&EventsQuery::default()));
        assert_eq!(draft.current.text, "dojo");
    }

    #[test]
    fn a_change_from_elsewhere_is_adopted() {
        let mut draft = QueryDraft::new(EventsQuery::default());
        let outside = EventsQuery {
            category: Some(EventCategory::Patch),
            ..EventsQuery::default()
        };
        assert!(draft.echo(&outside));
        assert_eq!(draft.current, outside);
        assert!(draft.filtered());
    }

    #[test]
    fn a_patch_is_sent_at_once() {
        let mut draft = QueryDraft::new(EventsQuery::default());
        let sent = draft.patch(|query| query.only_reminders = true);
        assert!(sent.only_reminders);
        assert!(!draft.echo(&sent));
        assert!(draft.current.only_reminders);
    }
}
