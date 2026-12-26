use serde_json::{json, Value};

use faf_domain::state::settings::SearchPreset;

use crate::i18n::t;
use crate::views::saved_searches::{self, Described};

use super::*;

/// A vault search as Save stores it, and as the dialog compares two.
fn saved_query(
    category: Category,
    query: &ModVaultQuery,
    kind: Option<ModType>,
    installation: Installation,
) -> Option<String> {
    let form = filters::remembered(query, kind, installation);
    let form = serde_json::from_str::<Value>(&form).ok()?;
    Some(json!({ "version": 1, "category": category.wire(), "filters": form }).to_string())
}

fn kind_of(query: &ModVaultQuery) -> Option<ModType> {
    match query.mod_type.as_str() {
        "ui" => Some(ModType::Ui),
        "sim" => Some(ModType::Sim),
        _ => None,
    }
}

impl ModsView {
    /// The search in the fields, as Save stores it.
    pub(super) fn current_search(&self, cx: &App) -> Option<String> {
        let name = self.fields.search.read(cx).value().trim().to_owned();
        let creator = self.fields.creator.read(cx).value().trim().to_owned();
        let query = self.draft_query(name, creator, cx);
        saved_query(self.category, &query, self.kind, self.install_filter)
    }

    pub(super) fn open_saved_searches(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.current_search(cx) else {
            return;
        };
        let owner = cx.weak_entity();
        let player = self.player;
        let spec = saved_searches::Spec::new(
            SEARCH_KEY,
            current.clone(),
            current,
            move |preset, _| {
                let (category, query, installation) = decode(preset)?;
                let disabled = category == Category::Mine && player.is_none();
                let label = Category::ALL
                    .into_iter()
                    .find(|(candidate, _)| *candidate == category)
                    .map_or_else(|| category.wire().to_owned(), |(_, key)| t(key));
                Some(Described {
                    summary: saved_searches::vault_summary(&label, &query.search, disabled),
                    signature: saved_query(category, &query, kind_of(&query), installation)
                        .unwrap_or_default(),
                    disabled,
                })
            },
            move |preset, window, cx| {
                let Some((category, query, installation)) = decode(preset) else {
                    return false;
                };
                if category == Category::Mine && player.is_none() {
                    return false;
                }
                owner
                    .update(cx, |view, cx| {
                        view.apply_saved(category, query, installation, window, cx)
                    })
                    .is_ok()
            },
        );
        saved_searches::open(self.core.clone(), spec, window, cx);
    }

    fn apply_saved(
        &mut self,
        category: Category,
        query: ModVaultQuery,
        installation: Installation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if category == Category::Mine && self.player.is_none() {
            return;
        }
        self.category = category;
        self.query.sort_by = query.sort_by;
        self.query.sort_descending = query.sort_descending;
        self.scope = Scope::from_query(&query);
        self.kind = kind_of(&query);
        (self.category, self.kind) = filters::fold_ui_preset(self.category, self.kind);
        self.ranked = query.ranked;
        self.install_filter = installation;
        self.date_updated = query.date_field_updated;
        self.patch_browsing(
            BrowsingPreferencesPatch {
                mod_vault_preset: (self.memory != FilterMemory::Never)
                    .then(|| self.category.wire().to_owned()),
                mod_vault_sort: Some(filters::sort_wire(query.sort_by).to_owned()),
                ..Default::default()
            },
            cx,
        );
        for (input, value) in [
            (&self.fields.search, query.search.clone()),
            (&self.fields.creator, query.author.clone()),
            (
                &self.fields.after,
                crate::datetime::date_field_text(&query.after),
            ),
            (
                &self.fields.before,
                crate::datetime::date_field_text(&query.before),
            ),
            (
                &self.fields.rating_min,
                rating_text(query.min_rating_tenths),
            ),
            (
                &self.fields.rating_max,
                rating_text(query.max_rating_tenths),
            ),
        ] {
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        self.apply_search(query.search, query.author, cx);
    }
}

fn decode(preset: &SearchPreset) -> Option<(Category, ModVaultQuery, Installation)> {
    let value = serde_json::from_str::<Value>(&preset.query).ok()?;
    if value.get("version")?.as_u64()? != 1 {
        return None;
    }
    let category = value.get("category")?.as_str()?;
    let category = Category::ALL
        .into_iter()
        .map(|(category, _)| category)
        .find(|candidate| candidate.wire() == category)?;
    let (query, installation) = filters::read_remembered(&value.get("filters")?.to_string())?;
    Some((category, query, installation))
}
