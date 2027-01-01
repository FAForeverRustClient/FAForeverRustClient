//! Optional, session-local terrain filters for installed maps only.
use super::filters::choose;
use super::*;
use crate::views::search_bar::Chip;
use faf_app::infra::map_scene::{terrain_summary, TerrainSummary};
use std::collections::HashMap;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Water {
    #[default]
    Any,
    Dry,
    Low,
    Medium,
    High,
    Most,
    Unknown,
}

impl Water {
    fn matches(self, percent: Option<u8>) -> bool {
        match self {
            Self::Any => true,
            Self::Dry => percent == Some(0),
            Self::Low => matches!(percent, Some(1..=24)),
            Self::Medium => matches!(percent, Some(25..=49)),
            Self::High => matches!(percent, Some(50..=74)),
            Self::Most => matches!(percent, Some(75..=100)),
            Self::Unknown => percent.is_none(),
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Biome {
    #[default]
    Any,
    Named(usize),
    Unknown,
}

const WATER: [(Water, &str); 7] = [
    (Water::Any, "maps.view.any"),
    (Water::Dry, "maps.terrain.dry"),
    (Water::Low, "maps.terrain.low"),
    (Water::Medium, "maps.terrain.medium"),
    (Water::High, "maps.terrain.high"),
    (Water::Most, "maps.terrain.most"),
    (Water::Unknown, "maps.terrain.unknown"),
];

#[derive(Default)]
pub(super) struct TerrainFilter {
    scan: Option<Task<()>>,
    done: usize,
    summaries: Option<HashMap<String, TerrainSummary>>,
    biomes: Vec<String>,
    water: Water,
    biome: Biome,
}

impl TerrainFilter {
    pub(super) fn clear(&mut self) {
        self.scan = None;
        self.water = Water::Any;
        self.biome = Biome::Any;
    }

    pub(super) fn matches(&self, folder: &str) -> bool {
        if self.water == Water::Any && self.biome == Biome::Any {
            return true;
        }
        let entry = self.summaries.as_ref().and_then(|data| data.get(folder));
        let biome = entry.and_then(|m| m.biome.as_ref());
        self.water.matches(entry.map(|m| m.water_percent))
            && match self.biome {
                Biome::Any => true,
                Biome::Unknown => biome.is_none(),
                Biome::Named(index) => biome.is_some_and(|b| self.biomes.get(index) == Some(b)),
            }
    }

    fn replace(&mut self, data: HashMap<String, TerrainSummary>) {
        let mut biomes: Vec<_> = data.values().filter_map(|m| m.biome.clone()).collect();
        biomes.sort();
        biomes.dedup();
        if let Biome::Named(old) = self.biome {
            self.biome = self
                .biomes
                .get(old)
                .and_then(|name| biomes.binary_search(name).ok())
                .map_or(Biome::Any, Biome::Named);
        }
        self.biomes = biomes;
        self.summaries = Some(data);
        self.scan = None;
    }
}

impl MapsView {
    fn toggle_terrain_scan(&mut self, cx: &mut Context<Self>) {
        if self.terrain.scan.take().is_some() {
            cx.notify();
            return;
        }
        let folders: Vec<_> = self
            .installed
            .iter()
            .map(|m| m.folder_name.clone())
            .collect();
        self.terrain.done = 0;
        // Dropping the task on cancel or a library change stops the loop.
        // Leave the previous complete results in place until the swap.
        self.terrain.scan = Some(cx.spawn(async move |owner, cx| {
            let mut summaries = HashMap::new();
            for (i, folder) in folders.into_iter().enumerate() {
                let (folder, summary) = cx
                    .background_spawn(async move {
                        let result = terrain_summary(&folder);
                        (folder, result)
                    })
                    .await;
                if let Some(summary) = summary {
                    summaries.insert(folder, summary);
                }
                if (i + 1) % 10 == 0 {
                    let _ = owner.update(cx, |view, cx| {
                        view.terrain.done = i + 1;
                        if view.active && !view.online() && view.advanced {
                            cx.notify();
                        }
                    });
                }
            }
            let _ = owner.update(cx, |view, cx| {
                view.terrain.replace(summaries);
                if !view.online() {
                    view.refresh_results();
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn terrain_scan_field(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.terrain;
        let label = if state.scan.is_some() {
            t_args(
                "maps.terrain.cancel",
                &[
                    ("done", &state.done.to_string()),
                    ("total", &self.installed.len().to_string()),
                ],
            )
        } else if state.summaries.is_some() {
            t("maps.terrain.refresh")
        } else {
            t("maps.terrain.scan")
        };
        let scan = vault::button_text("maps-terrain-scan", label)
            .h(vault::FIELD_HEIGHT)
            .disabled(self.installed.is_empty())
            .tooltip(t("maps.terrain.hint"))
            .on_click(cx.listener(|view, _, _, cx| view.toggle_terrain_scan(cx)));
        let mut field = vault::field("maps.terrain.label", scan, cx);
        if let Some(data) = &state.summaries {
            let missing = self.installed.len().saturating_sub(data.len());
            if missing > 0 {
                field = field.child(div().text_size(px(12.)).text_color(tokens(cx).muted).child(
                    t_args(
                        "maps.terrain.unreadable",
                        &[("count", &missing.to_string())],
                    ),
                ));
            }
        }
        field
    }

    /// The terrain filters that are set, each with the way to take it off.
    pub(super) fn terrain_chips(&self, cx: &mut Context<Self>) -> Vec<Chip> {
        let state = &self.terrain;
        let water = WATER
            .into_iter()
            .find(|(water, _)| *water == state.water && *water != Water::Any)
            .map(|(_, key)| t(key));
        let biome = match state.biome {
            Biome::Any => None,
            Biome::Unknown => Some(t("maps.terrain.unknown")),
            Biome::Named(index) => state.biomes.get(index).cloned(),
        };
        let chip = |name, value, reset: fn(&mut TerrainFilter)| {
            let owner = cx.weak_entity();
            Chip::new(t(name), value, move |window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    reset(&mut view.terrain);
                    view.navigate_page(1, window, cx);
                });
            })
        };
        [
            water.map(|value| {
                chip("maps.terrain.water", value, |state| {
                    state.water = Water::Any
                })
            }),
            biome.map(|value| {
                chip("maps.generate.biome", value, |state| {
                    state.biome = Biome::Any
                })
            }),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub(super) fn terrain_fields(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let state = &self.terrain;
        let mut fields = Vec::new();
        if state.summaries.is_none() {
            return fields;
        }
        let owner = cx.weak_entity();
        let water = choose(
            "maps-terrain-water",
            state.water,
            WATER
                .into_iter()
                .map(|(water, key)| (water, t(key)))
                .collect(),
            move |value, window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    view.terrain.water = value;
                    view.navigate_page(1, window, cx);
                });
            },
            cx,
        );
        fields.push(vault::field("maps.terrain.water", water, cx).into_any_element());
        let mut choices = vec![(Biome::Any, t("maps.view.any"))];
        choices.extend(
            state
                .biomes
                .iter()
                .enumerate()
                .map(|(i, name)| (Biome::Named(i), name.clone())),
        );
        choices.push((Biome::Unknown, t("maps.terrain.unknown")));
        let owner = cx.weak_entity();
        let biome = choose(
            "maps-terrain-biome",
            state.biome,
            choices,
            move |value, window, cx| {
                let _ = owner.update(cx, |view, cx| {
                    view.terrain.biome = value;
                    view.navigate_page(1, window, cx);
                });
            },
            cx,
        );
        fields.push(vault::field("maps.generate.biome", biome, cx).into_any_element());
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn terrain_filters_combine_preserve_names_and_distinguish_unknown_from_dry() {
        let mut filter = TerrainFilter::default();
        let entry = |water_percent, biome: &str| TerrainSummary {
            water_percent,
            biome: Some(biome.into()),
        };
        let mut data = HashMap::from([
            ("a".into(), entry(0, "snow")),
            ("b".into(), entry(50, "snow")),
        ]);
        data.insert("c".into(), entry(49, "desert"));
        filter.replace(data);
        filter.water = Water::Dry;
        assert!(filter.matches("a"));
        assert!(!filter.matches("missing"));
        filter.water = Water::High;
        filter.biome = Biome::Named(1);
        assert!(filter.matches("b"));
        assert!(!filter.matches("c"));
        filter.replace(HashMap::from([("b".into(), entry(74, "snow"))]));
        assert!(filter.matches("b"));
        filter.biome = Biome::Unknown;
        filter.water = Water::Unknown;
        assert!(filter.matches("missing"));
        assert!(!filter.matches("b"));
        filter.clear();
        assert!(filter.water == Water::Any && filter.biome == Biome::Any);
        assert!(filter.matches("missing") && filter.matches("b"));
        for percent in 0..=100 {
            assert_eq!(
                [
                    Water::Dry,
                    Water::Low,
                    Water::Medium,
                    Water::High,
                    Water::Most
                ]
                .iter()
                .filter(|w| w.matches(Some(percent)))
                .count(),
                1
            );
        }
    }
}
