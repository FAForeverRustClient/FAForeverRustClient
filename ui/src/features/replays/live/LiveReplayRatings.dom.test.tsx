// @vitest-environment happy-dom
//
// The ratings beside the names of a running game: the vault has none until the
// game is over, so they come from the lobby (#920).

import { render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { Game, PlayerProfile, ReplayTeam } from "../../../ipc/bindings";
import { failOnConsoleError } from "../../../testing/consoleGuard";
import { seedStore } from "../../../testing/mounted";
import { useLiveRatings } from "./LiveReplayCards";

vi.mock("../../../ipc/client");

failOnConsoleError();

const GAME: Game = {
  id: 1, title: "Match", host: "Fret", players: 2, maxPlayers: 2, map: "scmp_009",
  modName: "faf", averageRating: 1251, ratingType: "tmm_3v3", passwordProtected: false,
  visibility: "public", gameType: "matchmaker", launchedAt: 10, hostedAt: null,
  ratingMin: null, ratingMax: null, enforceRatingRange: false, teams: {}, simMods: {},
};

const player = (name: string, rating: number | null) => ({ name, faction: 1, rating, outcome: "", score: null });
const TEAMS: ReplayTeam[] = [{ team: 2, players: [player("Fret", null), player("Stranger", null), player("Rated", 700)] }];

const FRET: PlayerProfile = {
  id: 7, login: "Fret", globalRating: 900, country: "", clan: "", avatarUrl: "", avatarTooltip: "",
  ratings: [
    { leaderboard: "global", rating: 900, mean: 0, deviation: 0, gamesPlayed: 1 },
    { leaderboard: "tmm_3v3", rating: 1251, mean: 0, deviation: 0, gamesPlayed: 1 },
  ],
};

function ratingsOf(game: Game): Array<number | null | undefined> {
  let seen: Array<number | null | undefined> = [];
  function Probe() {
    seen = useLiveRatings(game, TEAMS)[0].players.map((entry) => entry.rating);
    return null;
  }
  seedStore((state) => ({ ...state, social: { ...state.social, players: [FRET] } }));
  render(<Probe />);
  return seen;
}

describe("the ratings of a running game", () => {
  it("come from the lobby, on the board the game is played for", () => {
    expect(ratingsOf(GAME)).toEqual([1251, null, 700]);
  });

  it("are left out of a co-op mission, which rates nobody", () => {
    expect(ratingsOf({ ...GAME, modName: "coop" })).toEqual([null, null, null]);
  });
});
