// Which ratings a 1v1 search can be matched with right now, and how many of
// the people waiting are in that range.
//
// For 1v1 only. The team matchmaker balances whole teams against each other,
// and nothing a queue publishes says whether one search would fit another.

import type { MatchmakerQueue, PlayerRatingSummary } from "../../../ipc/bindings";

/**
 * Above this deviation the server has not seen enough games to place you, and
 * the reference client shows nothing at all rather than a number built on a
 * rating it does not believe.
 */
const UNCERTAIN_ABOVE = 200;

/**
 * Below this deviation the tighter windows apply.
 *
 * `boundary_80s` is the *narrower* pair despite the higher quality number,
 * which is worth stating because it reads backwards: a confident rating is
 * matched more strictly, not more loosely.
 */
const CONFIDENT_BELOW = 100;

/**
 * The windows this queue publishes for the rating the server has for you.
 *
 * Which of the two sets applies is a question about *your* deviation, so the
 * count and the breakdown have to ask it the same way or they answer the same
 * question differently.
 */
function windowsFor(
  queue: MatchmakerQueue,
  rating: PlayerRatingSummary | null,
): { min: number; max: number }[] {
  if (rating && rating.mean !== null && rating.deviation !== null && rating.deviation <= UNCERTAIN_ABOVE) {
    return rating.deviation < CONFIDENT_BELOW ? queue.boundary80s : queue.boundary75s;
  }
  return queue.boundary80s.length > 0 ? queue.boundary80s : queue.boundary75s;
}

// ── 1v1: the server's own rule, replicated ─────────────────────────────────
//
// The windows a queue publishes are fixed: ±200 (`boundary_80s`) and ±100
// (`boundary_75s`) around each search's rating, rounded to ten. They never
// widen with waiting, and the 1v1 matchmaker does not use them. It pairs two
// searches when their TrueSkill match quality clears both of their thresholds,
// and a threshold starts at 80% of the quality of a game against yourself and
// drops with every queue pop that fails to match you (`server/matchmaker/
// search.py`, `match_threshold`). That drop is why "0 in your range" could be
// followed by a match (#303): after a few pops the reach is almost twice the
// window. What the client cannot know is an opponent's own deviation, and it
// is taken to be yours.

/** `trueskill.setup(beta=240)` in the server's `config.py`. */
const TRUESKILL_BETA = 240;
/**
 * How far a threshold drops per pop that fails to match, and at most
 * (`LADDER_*SEARCH_EXPANSION_STEP` and `_MAX`). The server has a pair for top
 * players and one for new accounts, whose opponents are harder to find.
 */
const SEARCH_EXPANSION = { step: 0.05, max: 0.25 };
const TOP_PLAYER_SEARCH_EXPANSION = { step: 0.15, max: 0.3 };
const NEWBIE_SEARCH_EXPANSION = { step: 0.1, max: 0.6 };
/** `TOP_PLAYER_MIN_RATING`, in the displayed rating. */
const TOP_PLAYER_MIN_RATING = 2000;
/** `NEWBIE_MIN_GAMES` and `NEWBIE_BASE_MEAN`: a new account is matched on a
 *  mean pulled towards 500 until it has played this many games. */
const NEWBIE_MIN_GAMES = 10;
const NEWBIE_BASE_MEAN = 500;

/** The mean the server matches a 1v1 search on. */
function matchmakingMean(rating: PlayerRatingSummary): number | null {
  if (rating.mean === null) return null;
  const games = rating.gamesPlayed;
  if (games > NEWBIE_MIN_GAMES) return rating.mean;
  return ((NEWBIE_MIN_GAMES - games) * NEWBIE_BASE_MEAN + games * rating.mean) / NEWBIE_MIN_GAMES;
}

/**
 * How far apart in mean two players can be and still be matched in 1v1, with
 * their thresholds dropped by `expansion`. Two players with the same
 * deviation `s`: quality is `sqrt(2b²/c²) * exp(-d²/2c²)` with
 * `c² = 2b² + 2s²`, and the rule is quality >= 0.8 * sqrt(2b²/c²) - expansion.
 */
export function matchReach(deviation: number, expansion: number): number {
  const c2 = 2 * TRUESKILL_BETA ** 2 + 2 * deviation ** 2;
  const selfQuality = Math.sqrt((2 * TRUESKILL_BETA ** 2) / c2);
  const ratio = 0.8 - expansion / selfQuality;
  if (ratio <= 0) return Number.POSITIVE_INFINITY;
  return Math.sqrt(-2 * c2 * Math.log(ratio));
}

/** How far the server has lowered its bar for this search: `search_expansion`. */
export function searchExpansion(rating: PlayerRatingSummary, failedPops: number): number {
  const { step, max } =
    rating.rating >= TOP_PLAYER_MIN_RATING ? TOP_PLAYER_SEARCH_EXPANSION
    : rating.gamesPlayed <= NEWBIE_MIN_GAMES ? NEWBIE_SEARCH_EXPANSION
    : SEARCH_EXPANSION;
  return Math.min(failedPops * step, max);
}

export interface MatchRange {
  min: number;
  max: number;
}

/**
 * The ratings a 1v1 search can be matched with at the next pop, or `null` when
 * that cannot honestly be said: another queue, no rating, or one the server is
 * still unsure of.
 *
 * `failedPops` is how many pops the search has been through without a match,
 * zero before it starts. The range widens with each of them, which is why it
 * is read again rather than given once (#871). In means, not displayed
 * ratings: the server matches on mu, while the client shows mu - 3*sigma
 * everywhere else.
 */
export function matchRange(
  queue: MatchmakerQueue,
  rating: PlayerRatingSummary | null,
  failedPops: number,
): MatchRange | null {
  if (queue.teamSize !== 1 || !rating || rating.deviation === null) return null;
  if (rating.deviation > UNCERTAIN_ABOVE) return null;
  const mean = matchmakingMean(rating);
  if (mean === null) return null;
  const reach = matchReach(rating.deviation, searchExpansion(rating, failedPops));
  return { min: mean - reach, max: mean + reach };
}

/**
 * The number of queued searches inside `matchRange`, or `null` when there is no
 * such range or the queue published nobody.
 *
 * `null` means "no answer", not "nobody", and the interface should not print a
 * count for it.
 *
 * `ownSearches` is your own search in this queue, which the server counts and
 * you are not looking for.
 */
export function playersInRatingRange(
  queue: MatchmakerQueue,
  rating: PlayerRatingSummary | null,
  ownSearches: number,
  failedPops: number,
): number | null {
  const range = matchRange(queue, rating, failedPops);
  const windows = windowsFor(queue, rating);
  if (!range || windows.length === 0) return null;
  // The middle of a published window is that search's rating.
  const inRange = windows.filter((window) => {
    const middle = (window.min + window.max) / 2;
    return range.min <= middle && middle <= range.max;
  }).length;
  return Math.max(0, inRange - ownSearches);
}

/**
 * The rating axis and sampling resolution for the queue density curve.
 *
 * Spanning 0 to 2400 with ticks every 800 points covers the active ladder
 * without isolating outliers at the top or bottom into narrow rows. Each
 * queued search contributes a Gaussian wave of width `TRUESKILL_BETA` (240)
 * around the middle of its window, producing a smooth activity curve rather
 * than exact per-bracket headcounts.
 */
export const RATING_GRAPH_DOMAIN: readonly [number, number] = [0, 2400];
export const RATING_GRAPH_TICKS: readonly number[] = [0, 800, 1600, 2400];
const RATING_GRAPH_STEPS = 48;
/**
 * Minimum peak density that reaches full plot height, so a single queued
 * search draws a low wave rather than a maxed-out peak.
 */
const FULL_PEAK_DENSITY = 2.5;

export interface RatingGraphPoint {
  rating: number;
  /** Normalized curve height from 0 to 1. */
  value: number;
}

export interface RatingGraphMarker {
  rating: number;
  /** Normalized curve height from 0 to 1 at `rating`. */
  value: number;
}

export interface QueueRatingGraph {
  points: RatingGraphPoint[];
  marker: RatingGraphMarker | null;
  /** The part of the axis you can be matched in: `matchRange`. */
  range: MatchRange | null;
}

/**
 * The people waiting in the 1v1 queue, as a smooth rating density curve.
 *
 * Returns `null` for a team queue. The windows are built from means, which is
 * what 1v1 matches on, while teams are balanced on the displayed rating, and
 * that cannot be told from a mean. Also `null` when the queue has no published
 * search windows, so an empty queue renders no popover.
 */
export function queueRatingGraph(
  queue: MatchmakerQueue,
  rating: PlayerRatingSummary | null = null,
  failedPops = 0,
): QueueRatingGraph | null {
  if (queue.teamSize !== 1) return null;
  const windows = windowsFor(queue, rating);
  const [from, to] = RATING_GRAPH_DOMAIN;
  const clamp = (value: number) => Math.min(to, Math.max(from, value));
  const centres: number[] = [];

  for (const window of windows) {
    const middle = (window.min + window.max) / 2;
    if (Number.isFinite(middle)) centres.push(clamp(middle));
  }

  if (centres.length === 0) return null;

  const rawDensity = (target: number) => {
    let sum = 0;
    for (const centre of centres) {
      const distance = (target - centre) / TRUESKILL_BETA;
      sum += Math.exp(-0.5 * distance * distance);
    }
    return sum;
  };

  const sampleRatings: number[] = [];
  for (let step = 0; step <= RATING_GRAPH_STEPS; step++) {
    sampleRatings.push(from + ((to - from) * step) / RATING_GRAPH_STEPS);
  }

  const rawSamples = sampleRatings.map(rawDensity);
  // Normalize against the fixed plotting grid instead of every search centre.
  // Work stays linear in queue size; the grid already covers the visible curve.
  const peak = Math.max(...rawSamples, FULL_PEAK_DENSITY);
  const points: RatingGraphPoint[] = sampleRatings.map((sampleRating, index) => ({
    rating: sampleRating,
    value: rawSamples[index] / peak,
  }));

  // An uncertain or absent rating has no marker on the axis. It is the mean
  // the server matches on, so the marker is the middle of the range.
  const certain = rating !== null && rating.deviation !== null && rating.deviation <= UNCERTAIN_ABOVE;
  const mean = certain ? matchmakingMean(rating) : null;
  const markerRating = mean === null ? null : clamp(mean);
  const marker: RatingGraphMarker | null =
    markerRating === null
      ? null
      : {
          rating: markerRating,
          value: Math.min(1, rawDensity(markerRating) / peak),
        };

  const reach = matchRange(queue, rating, failedPops);
  const range = reach && { min: clamp(reach.min), max: clamp(reach.max) };

  return { points, marker, range };
}
