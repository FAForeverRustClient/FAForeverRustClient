import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AppCommand, AppState, FrontendUpdate } from "../ipc/bindings";
import { INITIAL_STATE } from "../ipc/initialState";
import { applyEvent } from "../store/reducer";
import { answerCommand } from "./browserAnswers";
import { parseRecording, Recorder } from "./recording";
import { RecordingPlayer, type PlaybackStatus } from "./recordingPlayer";
import { redacted } from "./redact";
import { scenarioFrom, SCENARIOS } from "./scenarios";
import { stateChanges } from "./stateDiff";
import { entryName, LOG_LIMIT, TrafficLog } from "./trafficLog";

const select = (tab: AppState["nav"]["activeTab"]): AppCommand => ({ kind: "Nav", command: { type: "select", payload: { tab } } });
const theme = (value: AppState["settings"]["theme"]): FrontendUpdate => ({ kind: "Settings", event: { field: "theme", value } });
const answered = (state: AppState, command: AppCommand): AppState =>
  (answerCommand(state, command) ?? []).reduce(applyEvent, state);

describe("the browser mode's answers", () => {
  it("moves between tabs and leaves what it cannot do unanswered", () => {
    expect(answered(SCENARIOS.lobby(), select("maps")).nav.activeTab).toBe("maps");
    expect(answerCommand(SCENARIOS.lobby(), { kind: "Lobby", command: { type: "leaveParty" } })).toBeNull();
  });

  it("lays a settings patch over the group without losing the rest of it", () => {
    const next = answered(INITIAL_STATE, {
      kind: "Settings",
      command: { type: "patchGeneral", payload: { patch: { navigation: { mouseGestures: false } } } },
    });
    expect(next.settings.general).toEqual({
      ...INITIAL_STATE.settings.general,
      navigation: { ...INITIAL_STATE.settings.general.navigation, mouseGestures: false },
    });
  });

  it("echoes a chat message into its channel", () => {
    const next = answered(SCENARIOS.lobby(), {
      kind: "Chat", command: { type: "sendMessage", payload: { channel: "#aeolus", content: "hello" } },
    });
    expect(next.chat.channels[0].messages.slice(-1)[0]).toMatchObject({ sender: "Nuggets", content: "hello" });
  });

  it("falls back to the lobby for a scenario it does not know", () => {
    expect(scenarioFrom("?scenario=login")).toBe("login");
    expect(scenarioFrom("?scenario=toString")).toBe("lobby");
    expect(scenarioFrom("")).toBe("lobby");
  });
});

describe("stateChanges", () => {
  it("names the deepest path that changed, and nothing equal", () => {
    const before = { same: { a: 1 }, games: [{ players: 1 }, { players: 2 }] };
    const after = { same: { a: 1 }, games: [{ players: 1 }, { players: 3 }] };
    expect(stateChanges(before, after)).toEqual([{ path: "games[1].players", before: "2", after: "3" }]);
  });

  it("reports a list that grew, and stops at the limit", () => {
    expect(stateChanges({ a: [] }, { a: [1] }).map((change) => change.path)).toEqual(["a.length", "a[0]"]);
    expect(stateChanges([], Array.from({ length: 50 }, (_, index) => index), 5)).toHaveLength(5);
  });
});

describe("TrafficLog", () => {
  it("keeps the latest entries and names them", () => {
    const log = new TrafficLog(new Recorder());
    for (let index = 0; index < LOG_LIMIT + 5; index += 1) log.add({ kind: "command", command: select("chat") });
    log.add({ kind: "update", update: theme("forgeDark"), before: INITIAL_STATE, after: INITIAL_STATE });
    expect(log.snapshot()).toHaveLength(LOG_LIMIT);
    expect(log.snapshot().slice(-2).map(entryName)).toEqual(["Nav:select", "Settings:theme"]);
  });

  it("marks the command that went unanswered", () => {
    const log = new TrafficLog(new Recorder());
    const command = select("chat");
    log.add({ kind: "command", command: select("maps") });
    log.add({ kind: "command", command });
    log.markUnanswered(command);
    expect(log.snapshot().map((entry) => entry.kind === "command" && entry.note)).toEqual([undefined, "unanswered"]);
  });
});

describe("recordings", () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });

  function recordTwo() {
    const recorder = new Recorder();
    recorder.start(SCENARIOS.empty());
    const now = Date.now();
    recorder.add({ kind: "command", command: select("maps") }, now + 100);
    recorder.add({ kind: "update", update: { kind: "Nav", event: { ...INITIAL_STATE.nav, activeTab: "maps" } } }, now + 300);
    return recorder.stop()!;
  }

  it("plays back to the state that was recorded, at the recorded pace", () => {
    const recording = parseRecording(JSON.stringify(recordTwo()));
    let state = INITIAL_STATE;
    const commands: AppCommand[] = [];
    const statuses: PlaybackStatus[] = [];
    const player = new RecordingPlayer(recording, {
      replace: (next) => { state = next; },
      publish: (update) => { state = applyEvent(state, update); },
      command: (command) => commands.push(command),
    }, (status) => statuses.push(status));

    player.play(2);
    vi.advanceTimersByTime(149);
    expect(commands).toEqual([select("maps")]);
    expect(state.nav.activeTab).toBe("play");
    vi.advanceTimersByTime(1);
    expect(state.nav.activeTab).toBe("maps");
    expect(statuses[statuses.length - 1]).toEqual({ position: 2, length: 2, playing: false });

    player.restart();
    expect(state.nav.activeTab).toBe("play");
    player.step();
    expect(statuses[statuses.length - 1]).toEqual({ position: 1, length: 2, playing: false });
  });

  it("refuses a file that is not a recording", () => {
    expect(() => parseRecording("{}")).toThrow("not a client recording");
    expect(() => parseRecording(JSON.stringify({ ...recordTwo(), version: 9 }))).toThrow("recording format 9");
  });
});

describe("redaction", () => {
  it("leaves no name, message or id of the lobby scenario behind", () => {
    const state = SCENARIOS.lobby();
    const text = JSON.stringify(redacted(state));
    for (const { login } of state.social.players) expect(text).not.toContain(login);
    for (const channel of state.chat.channels) for (const { content } of channel.messages) expect(text).not.toContain(content);
    expect(redacted(state).social.players.some(({ id }) => id < 1_000_000)).toBe(false);
    expect(redacted(state).lobby.games.some(({ id }) => id < 9_000_000)).toBe(false);
  });

  it("gives the same person the same stand-in everywhere, whatever came first", () => {
    const { titled, games, friends } = redacted({
      titled: { subtitle: "Join Stormlord's game" },
      games: [{ id: 7, title: "x", host: "Stormlord", teams: { 1: ["Stormlord", "Vex"] } }],
      friends: ["stormlord"],
    });
    const stand = games[0].host;
    expect(stand).toMatch(/^Player\d+$/);
    expect(friends).toEqual([stand]);
    expect(games[0].teams[1][0]).toBe(stand);
    expect(titled.subtitle).toBe(`Join ${stand}'s game`);
  });

  it("removes secrets, addresses and home folders", () => {
    const out = redacted({
      password: "hunter2",
      signInLink: "https://example.com/x",
      detail: "from 192.168.1.20, 2001:db8:0:1:1:1:1:1 and me@example.com in C:\\Users\\Someone\\maps",
      url: "wss://example.com/?token=abc123&x=1",
    });
    expect(out).toEqual({
      password: "[removed]",
      signInLink: "[removed]",
      detail: "from [removed], [removed] and [removed] in C:\\Users\\user\\maps",
      url: "wss://example.com/?token=[removed]&x=1",
    });
  });

  it("keeps wire words, field names and public channels, even when a player shares the word", () => {
    const state = { friends: ["global", "ready"], channels: [{ name: "#aeolus", users: [], messages: [] }], rating: { leaderboard: "global", status: { type: "ready" } }, teams: [{ team: 1, players: [{ name: "Vex", country: "de" }] }] };
    const out = redacted(state);
    expect(out.rating).toEqual(state.rating);
    expect(out.channels[0].name).toBe("#aeolus");
    expect(Object.keys(out.teams[0].players[0])).toEqual(["name", "country"]);
  });
});
