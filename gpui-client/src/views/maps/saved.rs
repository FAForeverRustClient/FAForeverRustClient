use serde_json::json;

use crate::views::saved_searches::{self, Described};

use super::*;

/// A vault search as Save stores it, and as the dialog compares two.
fn saved_query(filters: &Filters) -> String {
    json!({
        "version": 1,
        "category": filters.preset.value(),
        "filters": filters.encode(true),
    })
    .to_string()
}

impl MapsView {
    /// The search in the fields, as Save stores it.
    pub(super) fn current_search(&self, cx: &App) -> String {
        let mut draft = self.filters[0].clone();
        self.forms[0].apply(&mut draft, cx);
        saved_query(&draft)
    }

    pub(super) fn open_saved_searches(&self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.current_search(cx);
        let describe_owner = cx.weak_entity();
        let apply_owner = cx.weak_entity();
        let spec = saved_searches::Spec::new(
            FILTER_KEYS[0],
            current.clone(),
            current,
            move |preset, cx| {
                let filters = Filters::from_saved(&preset.query)?;
                let signed_in = describe_owner
                    .upgrade()
                    .is_some_and(|view| view.read(cx).player_id.is_some());
                let disabled = filters.preset == Preset::Mine && !signed_in;
                Some(Described {
                    summary: saved_searches::vault_summary(
                        &t(filters.preset.label()),
                        filters.search(),
                        disabled,
                    ),
                    signature: saved_query(&filters),
                    disabled,
                })
            },
            move |preset, window, cx| {
                let Some(filters) = Filters::from_saved(&preset.query) else {
                    return false;
                };
                apply_owner
                    .update(cx, |view, cx| {
                        if filters.preset == Preset::Mine && view.player_id.is_none() {
                            return false;
                        }
                        view.filter_search = None;
                        view.forms[0].restore(&filters, window, cx);
                        view.persist_preset_sort(Some(filters.preset), filters.sort.value(), cx);
                        view.filters[0] = filters;
                        view.navigate_page(1, window, cx);
                        view.store_filters(cx);
                        true
                    })
                    .unwrap_or(false)
            },
        );
        saved_searches::open(self.core.clone(), spec, window, cx);
    }
}
