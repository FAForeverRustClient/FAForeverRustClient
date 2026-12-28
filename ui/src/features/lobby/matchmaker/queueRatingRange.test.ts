import { describe, expect, it } from "vitest";
import type { MatchmakerQueue, PlayerRatingSummary } from "../../../ipc/bindings";
import {
  matchRange,
  matchReach,
  playersInRatingRange,
  queueRatingGraph,
  RATING_GRAPH_DOMAIN,
  searchExpansion,
} from "./queueRatingRange";

function queue(overrides: Partial<MatchmakerQueue> = {}): MatchmakerQueue {
  return {
    queueName: "ladder1v1",
    teamSize: 1,
    numPlayers: 3,
    queuePopTimeSeconds: 60,
    queuePopsAt: "",
    boundary80s: [
      { min: 800, max: 1200 },
      { min: 1100, max: 1500 },
      { min: 1600, max: 2000 },
    ],
    boundary75s: [
      { min: 700, max: 1300 },
      { min: 1000, max: 1600 },
      { min: 1500, max: 2100 },
    ],
    ...overrides,
  };
}

function rating(mean: number | null, deviation: number | null): PlayerRatingSummary {
  return {
    leaderboardId: 1,
    technicalName: "ladder_1v1",
    rating: (mean ?? 0) - 3 * (deviation ?? 0),
    mean,
    deviation,
    gamesPlayed: 100,
    wonGames: 50,
    updateTime: "",
  };
}

describe("players in your rating range", () => {
  it("counts the searches the server would match with you at the next pop", () => {
    // Searches at 1000, 1300 and 1800. From 1050 with a deviation of 60 the
    // reach is about 234 before any pop: the first, not the second.
    expect(playersInRatingRange(queue(), rating(1050, 60), 0, 0)).toBe(1);
  });

  it("counts more of them as failed pops widen the range", () => {
    // 1300 is 250 away: out of reach at first, and matched after a while (#303).
    expect(playersInRatingRange(queue(), rating(1050, 60), 0, 1)).toBe(2);
  });

  it("says nothing for team queues", () => {
    // The team matchmaker weighs team balance, and no rating range describes it.
    const team = queue({ teamSize: 2, queueName: "tmm2v2" });
    expect(playersInRatingRange(team, rating(1050, 60), 0, 0)).toBeNull();
    expect(matchRange(team, rating(1050, 60), 0)).toBeNull();
  });

  it("does not count your own search", () => {
    expect(playersInRatingRange(queue(), rating(1150, 60), 1, 0)).toBe(1);
    // And never goes negative, however the server counted.
    expect(playersInRatingRange(queue(), rating(1150, 60), 5, 0)).toBe(0);
  });

  it("says nothing when the server is unsure of your rating", () => {
    // The reference client stops here rather than showing a number built on a
    // rating the server does not yet believe.
    expect(playersInRatingRange(queue(), rating(1150, 201), 0, 0)).toBeNull();
  });

  it("says nothing without a rating for the queue at all", () => {
    expect(playersInRatingRange(queue(), null, 0, 0)).toBeNull();
    expect(playersInRatingRange(queue(), rating(null, null), 0, 0)).toBeNull();
  });

  it("says nothing when the queue published no windows", () => {
    // Distinct from a real zero: an older server, or a queue nobody is in.
    const empty = queue({ boundary80s: [], boundary75s: [] });
    expect(playersInRatingRange(empty, rating(1150, 60), 0, 0)).toBeNull();
  });

  it("is a real zero when everybody waiting is out of reach", () => {
    expect(playersInRatingRange(queue(), rating(2500, 60), 0, 0)).toBe(0);
  });
});

describe("the queue rating density graph", () => {
  it("samples a smooth curve across the 0 to 2400 rating domain", () => {
    const graph = queueRatingGraph(queue());
    expect(graph).not.toBeNull();
    expect(graph?.points[0].rating).toBe(RATING_GRAPH_DOMAIN[0]);
    expect(graph?.points[graph.points.length - 1].rating).toBe(RATING_GRAPH_DOMAIN[1]);
    expect(graph?.points.every((point) => point.value > 0 && point.value <= 1)).toBe(true);
    expect(graph?.marker).toBeNull();
  });

  it("draws a single search as a gentle wave rather than a maxed-out peak", () => {
    const single = queue({ boundary80s: [{ min: 1000, max: 1400 }] });
    const graph = queueRatingGraph(single);
    const maxPoint = Math.max(...(graph?.points.map((point) => point.value) ?? []));
    expect(maxPoint).toBeCloseTo(0.4, 2);
  });

  it("reaches full height where several searches cluster together", () => {
    const crowded = queue({
      boundary80s: [
        { min: 1000, max: 1400 },
        { min: 1050, max: 1350 },
        { min: 1020, max: 1380 },
      ],
    });
    const graph = queueRatingGraph(crowded);
    const at1200 = graph?.points.find((point) => point.rating === 1200)?.value ?? 0;
    const at200 = graph?.points.find((point) => point.rating === 200)?.value ?? 0;
    expect(at1200).toBe(1);
    expect(at200).toBeLessThan(0.1);
  });

  it("falls back to the wider windows when the narrow ones are absent", () => {
    const wide = queue({ boundary80s: [] });
    expect(queueRatingGraph(wide)?.points).toEqual(queueRatingGraph(queue())?.points);
  });

  it("returns null for an empty queue", () => {
    expect(queueRatingGraph(queue({ boundary80s: [], boundary75s: [] }))).toBeNull();
  });

  it("places your marker on the curve when your rating is certain enough", () => {
    const graph = queueRatingGraph(queue(), rating(1150, 60));
    expect(graph?.marker?.rating).toBe(1150);
    expect(graph?.marker?.value).toBeGreaterThan(0.5);
  });

  it("clamps a high-rated marker to the graph domain", () => {
    const graph = queueRatingGraph(queue(), rating(2600, 60));
    expect(graph?.marker?.rating).toBe(RATING_GRAPH_DOMAIN[1]);
  });

  it("marks the range you can be matched in, wider after a failed pop", () => {
    const fresh = queueRatingGraph(queue(), rating(1150, 60), 0)?.range;
    expect(Math.round(fresh?.min ?? 0)).toBe(916);
    expect(Math.round(fresh?.max ?? 0)).toBe(1384);
    const waited = queueRatingGraph(queue(), rating(1150, 60), 1)?.range;
    expect(waited?.min).toBeLessThan(fresh?.min ?? 0);
    expect(waited?.max).toBeGreaterThan(fresh?.max ?? 0);
  });

  it("draws nothing for a team queue, whose teams go by the displayed rating", () => {
    expect(queueRatingGraph(queue({ teamSize: 2 }), rating(1150, 60))).toBeNull();
  });

  it("marks no range for an uncertain rating", () => {
    const graph = queueRatingGraph(queue(), rating(1150, 201));
    expect(graph).not.toBeNull();
    expect(graph?.range).toBeNull();
  });

  it("omits the marker when the server is unsure of your rating", () => {
    const graph = queueRatingGraph(queue(), rating(1150, 201));
    expect(graph?.marker).toBeNull();
    expect(graph?.points).toEqual(queueRatingGraph(queue())?.points);
  });
});

describe("the 1v1 reach", () => {
  it("follows the server's quality rule", () => {
    // beta 240, deviation 60: about 234 at once, 387 after the threshold has
    // dropped by its full 0.25.
    expect(Math.round(matchReach(60, 0))).toBe(234);
    expect(Math.round(matchReach(60, 0.25))).toBe(387);
  });

  it("widens with the deviation", () => {
    expect(matchReach(150, 0.25)).toBeGreaterThan(matchReach(60, 0.25));
  });

  it("drops the threshold per failed pop up to the server's limit", () => {
    const settled = rating(1150, 60);
    expect(searchExpansion(settled, 0)).toBe(0);
    expect(searchExpansion(settled, 2)).toBeCloseTo(0.1);
    expect(searchExpansion(settled, 50)).toBe(0.25);
  });

  it("uses the server's own steps for top players and new accounts", () => {
    expect(searchExpansion(rating(2300, 60), 1)).toBe(0.15);
    expect(searchExpansion(rating(2300, 60), 50)).toBe(0.3);
    expect(searchExpansion({ ...rating(900, 190), gamesPlayed: 3 }, 1)).toBe(0.1);
    expect(searchExpansion({ ...rating(900, 190), gamesPlayed: 3 }, 50)).toBe(0.6);
  });
});
