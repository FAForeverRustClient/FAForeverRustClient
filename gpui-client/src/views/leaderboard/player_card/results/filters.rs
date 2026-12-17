//! What the Results tab can be narrowed by, a port of
//! `ui/src/features/player-card/resultFilters.ts` and the counting half of
//! `ResultFiltersMenu.tsx`.

use faf_domain::state::PlayerGameResult;

/// Whether a game changed the rating, as the results list can tell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RatedFilter {
    #[default]
    All,
    Rated,
    Unrated,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultFilters {
    pub rated: RatedFilter,
    /// Leaderboard technical names; empty is every queue.
    pub queues: Vec<String>,
    /// First day kept, `yyyy-mm-dd`; empty is no lower bound.
    pub from: String,
    /// Last day kept, `yyyy-mm-dd`; empty is no upper bound.
    pub to: String,
}

impl ResultFilters {
    /// How many filters are set, for the count on the button. A date still
    /// being typed is not one yet.
    pub fn active_count(&self) -> usize {
        usize::from(self.rated != RatedFilter::All)
            + self.queues.len()
            + usize::from(whole_day(&self.from).is_some())
            + usize::from(whole_day(&self.to).is_some())
    }
}

/// A whole `yyyy-mm-dd` day, or `None` for anything else (a date still being
/// typed sets no bound).
pub fn whole_day(value: &str) -> Option<&str> {
    let value = value.trim();
    let bytes = value.as_bytes();
    let shape = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());
    if !shape {
        return None;
    }
    let month: u32 = value[5..7].parse().ok()?;
    let day: u32 = value[8..10].parse().ok()?;
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some(value)
}

/// The indices of the games the filters keep, in their order.
///
/// Rated is a game a rating journal carries a change for, which is what the
/// Rating column shows; the queues add up, so 3v3 and 4v4 together is two
/// picks. Either end of the date range may be left open: from alone is
/// "since", to alone is "up to", both ends included. A game with no start
/// time cannot be placed in a range, so a set date leaves it out.
///
/// The days are compared in UTC, the time zone the API states the start in:
/// the native client has no time zone database to move them to local time as
/// the web client does.
pub fn filter_results(games: &[PlayerGameResult], filters: &ResultFilters) -> Vec<usize> {
    let from = whole_day(&filters.from);
    let to = whole_day(&filters.to);
    games
        .iter()
        .enumerate()
        .filter(|(_, game)| {
            let rated = game.rating_change_hundredths.is_some();
            match filters.rated {
                RatedFilter::Rated if !rated => return false,
                RatedFilter::Unrated if rated => return false,
                _ => {}
            }
            if !filters.queues.is_empty() && !filters.queues.contains(&game.queue) {
                return false;
            }
            if from.is_none() && to.is_none() {
                return true;
            }
            let Some(played) = game.played_at.get(..10).and_then(whole_day) else {
                return false;
            };
            from.is_none_or(|from| played >= from) && to.is_none_or(|to| played <= to)
        })
        .map(|(index, _)| index)
        .collect()
}

/// The queues a player has games in, in the order they first appear, with
/// how many games each.
pub fn queue_options(games: &[PlayerGameResult]) -> Vec<(String, usize)> {
    let mut options: Vec<(String, usize)> = Vec::new();
    for game in games {
        match options.iter_mut().find(|(queue, _)| *queue == game.queue) {
            Some((_, count)) => *count += 1,
            None => options.push((game.queue.clone(), 1)),
        }
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    fn game(game_id: i32, queue: &str, rated: bool, played_at: &str) -> PlayerGameResult {
        PlayerGameResult {
            game_id,
            played_at: played_at.into(),
            queue: queue.into(),
            map: "Seton's Clutch".into(),
            map_folder: "scmp_009".into(),
            generated: false,
            outcome: "win".into(),
            rating_change_hundredths: rated.then_some(1250),
        }
    }

    fn ids(games: &[PlayerGameResult], filters: &ResultFilters) -> Vec<i32> {
        filter_results(games, filters)
            .into_iter()
            .map(|index| games[index].game_id)
            .collect()
    }

    fn queued() -> Vec<PlayerGameResult> {
        let at = "2026-10-26T20:00:00Z";
        vec![
            game(1, "global", true, at),
            game(2, "global", false, at),
            game(3, "tmm_3v3", true, at),
            game(4, "tmm_4v4_full_share", true, at),
            game(5, "ladder_1v1", true, at),
        ]
    }

    #[test]
    fn result_filters_keep_everything_without_a_filter() {
        assert_eq!(ids(&queued(), &ResultFilters::default()), [1, 2, 3, 4, 5]);
    }

    #[test]
    fn result_filters_split_rated_from_unrated_and_add_queues() {
        let games = queued();
        let rated = ResultFilters {
            rated: RatedFilter::Rated,
            ..Default::default()
        };
        assert_eq!(ids(&games, &rated), [1, 3, 4, 5]);
        let unrated = ResultFilters {
            rated: RatedFilter::Unrated,
            ..Default::default()
        };
        assert_eq!(ids(&games, &unrated), [2]);
        let teams = ResultFilters {
            queues: vec!["tmm_3v3".into(), "tmm_4v4_full_share".into()],
            ..Default::default()
        };
        assert_eq!(ids(&games, &teams), [3, 4]);
        let unrated_global = ResultFilters {
            rated: RatedFilter::Unrated,
            queues: vec!["global".into()],
            ..Default::default()
        };
        assert_eq!(ids(&games, &unrated_global), [2]);
        assert_eq!(unrated_global.active_count(), 2);
    }

    #[test]
    fn result_filters_by_date_include_both_ends_and_drop_undated_games() {
        let games = vec![
            game(10, "global", true, "2026-01-10T12:00:00Z"),
            game(11, "global", true, "2026-02-15T12:00:00Z"),
            game(12, "global", true, "2026-03-20T12:00:00Z"),
            game(13, "global", true, ""),
        ];
        let since = ResultFilters {
            from: "2026-02-15".into(),
            ..Default::default()
        };
        assert_eq!(ids(&games, &since), [11, 12]);
        let until = ResultFilters {
            to: "2026-02-15".into(),
            ..Default::default()
        };
        assert_eq!(ids(&games, &until), [10, 11]);
        let between = ResultFilters {
            from: "2026-02-01".into(),
            to: "2026-03-01".into(),
            ..Default::default()
        };
        assert_eq!(ids(&games, &between), [11]);
        assert_eq!(ids(&games, &ResultFilters::default()), [10, 11, 12, 13]);
        let open = ResultFilters {
            from: "2026-01-01".into(),
            ..Default::default()
        };
        assert_eq!(ids(&games, &open), [10, 11, 12]);
        // A date still being typed sets no bound.
        let typing = ResultFilters {
            from: "2026-0".into(),
            ..Default::default()
        };
        assert_eq!(ids(&games, &typing), [10, 11, 12, 13]);
    }

    #[test]
    fn result_filter_queues_keep_first_appearance_order() {
        assert_eq!(
            queue_options(&queued()),
            [
                ("global".to_string(), 2),
                ("tmm_3v3".to_string(), 1),
                ("tmm_4v4_full_share".to_string(), 1),
                ("ladder_1v1".to_string(), 1),
            ]
        );
    }
}
