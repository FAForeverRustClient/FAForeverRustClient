import { describe, expect, it } from "vitest";
import { lobbyPresetText, readLobbyPreset } from "./lobbyPresetText";

const cup = {
  name: "Cup",
  setup: '{"map":"/maps/a/a_scenario.lua","options":{"UnitCap":"1000","Speed":1},"mods":["uid"],"restrictions":["T3"]}',
};

describe("a lobby preset as text", () => {
  it("comes back as it was, also out of a chat message", () => {
    expect(readLobbyPreset(lobbyPresetText(cup))).toEqual(cup);
    expect(readLobbyPreset(`Settings for today:\n\`\`\`\n${lobbyPresetText(cup)}\n\`\`\``)).toEqual(cup);
  });

  it("is refused when the lobby or the settings could not use it", () => {
    const long = JSON.stringify({ name: "Cup", setup: { map: "x".repeat(16 * 1024) } });
    for (const text of [
      "",
      "Cup",
      "[]",
      '{"name":"Cup"}',
      '{"name":" ","setup":{}}',
      '{"name":"Cup","setup":[]}',
      '{"name":"Cup","setup":{"mods":"uid"}}',
      '{"name":"Cup","setup":{"options":{"UnitCap":{}}}}',
      '{"name":"Cup","setup":{"restrictions":[1]}}',
      long,
    ])
      expect(readLobbyPreset(text), text.slice(0, 60)).toBeNull();
  });

  it("gets a name that the settings keep whole", () => {
    expect(readLobbyPreset(JSON.stringify({ name: ` ${"a".repeat(70)}`, setup: {} }))?.name).toBe("a".repeat(64));
  });
});
