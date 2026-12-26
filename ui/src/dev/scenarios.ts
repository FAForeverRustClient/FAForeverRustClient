// The states the browser mode can start in. Every account, game and message
// here is made up. Typed against the generated bindings, so a change to the
// Rust state that breaks one is a compile error.

import type { AppState, ChatMessage, Game, PlayerProfile, VaultMap, VaultReplay } from "../ipc/bindings";
import { INITIAL_STATE } from "../ipc/initialState";

const ME = "Nuggets";
const PEOPLE = ["Stormlord", "Aurora", "Sheikah", "Quartz", "Meridian", "Vex", "Palisade", "Tundra"];
const COUNTRIES = ["de", "fr", "gb", "us", "at", "pl", "se", "ca"];
const READY = { type: "ready" } as const;

const minutesAgo = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();

function profile(login: string, index: number): PlayerProfile {
  const rating = 700 + index * 160;
  return {
    id: 101 + index,
    login,
    globalRating: rating,
    ratings: [{ leaderboard: "global", rating, mean: rating + 300, deviation: 100, gamesPlayed: 40 + index * 75 }],
    country: COUNTRIES[index % COUNTRIES.length],
    clan: index % 3 === 1 ? "BC" : "",
    avatarUrl: "",
    avatarTooltip: "",
  };
}

function game(id: number, title: string, map: string, teams: string[][], maxPlayers: number, more: Partial<Game> = {}): Game {
  return {
    id,
    title,
    host: teams[0]?.[0] ?? PEOPLE[0],
    players: teams.flat().length,
    maxPlayers,
    map,
    modName: "faf",
    averageRating: 1100,
    ratingType: "global",
    passwordProtected: false,
    visibility: "public",
    gameType: "custom",
    launchedAt: null,
    hostedAt: minutesAgo(6),
    ratingMin: null,
    ratingMax: null,
    enforceRatingRange: false,
    teams: Object.fromEntries(teams.map((team, index) => [String(index + 1), team])),
    simMods: {},
    ...more,
  };
}

function message(id: number, sender: string, content: string, minutes: number): ChatMessage {
  return { id: `dev-${id}`, sender, content, timestamp: minutesAgo(minutes), kind: "message" };
}

function map(id: number, displayName: string, maxPlayers: number, size: number): VaultMap {
  return {
    mapId: id,
    versionId: id * 10,
    displayName,
    author: PEOPLE[id % PEOPLE.length],
    authorId: 101 + (id % PEOPLE.length),
    folderName: `${displayName.toLowerCase().replace(/ /g, "_")}.v0001`,
    version: "1",
    description: "A made-up map for working on the interface.",
    mapType: "skirmish",
    maxPlayers,
    width: size,
    height: size,
    gamesPlayed: 1200 * id,
    versionGamesPlayed: 300 * id,
    ranked: id % 2 === 0,
    hidden: false,
    recommended: true,
    ratingTenths: 30 + id * 3,
    reviews: 4 * id,
    createdAt: "2026-03-01T12:00:00Z",
    downloadUrl: "",
    thumbnailUrl: "",
    thumbnailUrlLarge: "",
  };
}

function replay(uid: number, title: string, mapName: string, teams: string[][]): VaultReplay {
  return {
    uid,
    title,
    map: mapName,
    mapThumbnailUrl: "",
    modName: "faf",
    startTime: minutesAgo(60 * uid),
    replayAvailable: true,
    durationSeconds: 1500 + uid * 60,
    gameDurationSeconds: 1450 + uid * 60,
    teams: teams.map((players, team) => ({
      team: team + 2,
      players: players.map((name, index) => ({
        name,
        faction: 1 + (index % 4),
        rating: 900 + index * 150,
        outcome: team === 0 ? "VICTORY" : "DEFEAT",
        score: team === 0 ? 1 : 0,
      })),
    })),
    averageRating: 1150,
    quality: 0.8,
    reviewsAverage: null,
    reviewsCount: null,
    gameVersion: 3830,
  };
}

/** Connected to a backend, nobody signed in. */
function login(): AppState {
  return {
    ...INITIAL_STATE,
    session: { ...INITIAL_STATE.session, backendVersion: "browser", status: "connected", offlineAuth: true },
    install: { ...INITIAL_STATE.install, checked: true, gameReady: true, replayReady: true, resolved: { ...INITIAL_STATE.install.resolved, originalGameDir: "C:\\Games\\Forged Alliance" } },
    settings: {
      ...INITIAL_STATE.settings,
      browsing: { ...INITIAL_STATE.settings.browsing, legacyStorageMigrated: true },
    },
  };
}

/** Signed in, every list answered and empty. */
function empty(): AppState {
  const base = login();
  return {
    ...base,
    auth: { ...base.auth, status: "loggedIn", mode: "test", player: { id: 100, name: ME, roles: [] } },
    nav: { ...base.nav, activeTab: "play" },
    chat: { ...base.chat, status: "connected", username: ME },
    lobby: { ...base.lobby, status: "connected" },
    maps: { ...base.maps, vaultStatus: READY, browseStatus: READY, installedStatus: READY, matchmakerPoolsStatus: READY },
    mods: { ...base.mods, vaultStatus: READY, browseStatus: READY, installedStatus: READY },
    replays: { ...base.replays, vaultStatus: READY, localStatus: READY, recentMatchmakerStatus: READY },
    leaderboard: { ...base.leaderboard, catalogStatus: READY, ratingsStatus: READY, seasonsStatus: READY, seasonStatus: READY },
  };
}

/** Signed in on an ordinary evening: games, chat, players, maps and replays. */
function lobby(): AppState {
  const base = empty();
  const [a, b, c, d, e, f, g, h] = PEOPLE;
  const maps = [map(1, "Glass Harbour", 8, 1024), map(2, "Twin Terraces", 2, 512), map(3, "Cinder Valley", 12, 2048), map(4, "Low Tide", 4, 512)];
  return {
    ...base,
    chat: {
      ...base.chat,
      activeChannel: "#aeolus",
      channels: [
        {
          name: "#aeolus",
          topic: "Welcome. Be kind to new players.",
          users: [{ name: ME, elevation: "" }, ...PEOPLE.map((name, index) => ({ name, elevation: index === 0 ? "@" : "" }))],
          messages: [
            message(1, a, "Anyone up for a 4v4 on Glass Harbour?", 14),
            message(2, c, "Two more and we start", 9),
            message(3, b, `${ME}: are you in?`, 7),
            message(4, d, "A longer line, to see how the list wraps when somebody writes down a whole build order: first factory, then power, then four engineers to the nearest mass points.", 3),
          ],
          unread: 0,
          unreadMentions: 0,
        },
        { name: a, topic: "", users: [], messages: [message(5, a, "Good game earlier!", 30)], unread: 1, unreadMentions: 0 },
      ],
    },
    social: { ...base.social, friends: [a, d], foes: [f], players: [ME, ...PEOPLE].map(profile) },
    lobby: {
      ...base.lobby,
      games: [
        game(1, "4v4 all welcome", "Glass Harbour", [[a, b, c], [d, e]], 8),
        game(2, "1v1 practice", "Twin Terraces", [[f]], 2, { ratingMin: 800, ratingMax: 1400 }),
        game(3, "Clan evening", "Cinder Valley", [[g, h]], 12, { passwordProtected: true }),
      ],
      liveGames: [game(4, "Late night teams", "Low Tide", [[a, c], [e, g]], 4, { launchedAt: Math.floor(Date.now() / 1000) - 900 })],
      matchmakerQueues: [
        { queueName: "ladder1v1", teamSize: 1, numPlayers: 18, queuePopTimeSeconds: 95, queuePopsAt: "", boundary80s: [{ min: 800, max: 1200 }], boundary75s: [{ min: 700, max: 1300 }] },
        { queueName: "tmm2v2", teamSize: 2, numPlayers: 12, queuePopTimeSeconds: 150, queuePopsAt: "", boundary80s: [], boundary75s: [] },
      ],
    },
    maps: { ...base.maps, browse: maps, browseTotalPages: 1, browseTotalRecords: maps.length },
    replays: {
      ...base.replays,
      vault: [
        replay(11, "4v4 all welcome", "Glass Harbour", [[a, b, c, d], [e, f, g, h]]),
        replay(12, "1v1 practice", "Twin Terraces", [[ME], [b]]),
      ],
      vaultTotalPages: 1,
      vaultTotalRecords: 2,
    },
  };
}

export const SCENARIOS = { lobby, empty, login };
export type ScenarioName = keyof typeof SCENARIOS;

/** The scenario the address asks for, `?scenario=login`; the lobby otherwise. */
export function scenarioFrom(search: string): ScenarioName {
  const asked = new URLSearchParams(search).get("scenario");
  return asked !== null && Object.keys(SCENARIOS).includes(asked) ? (asked as ScenarioName) : "lobby";
}
