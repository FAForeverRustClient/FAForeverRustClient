// A lobby preset as text, so an organizer can post it and every host of the
// tournament starts with the same setup.

import type { LobbyPreset } from "../../../ipc/bindings";

/** The limits of the settings that keep it (`state/settings/lobby_presets.rs`). */
export const MAX_LOBBY_PRESETS = 64;
const MAX_NAME_CHARS = 64;
const MAX_SETUP_BYTES = 16 * 1024;

type Json = Record<string, unknown>;

const isObject = (value: unknown): value is Json =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const isTextList = (value: unknown) =>
  Array.isArray(value) && value.every((entry) => typeof entry === "string");

const isOption = (value: unknown) => ["string", "number", "boolean"].includes(typeof value);

/** Whether each part of a setup is what the lobby expects there. All of them can be missing. */
function isSetup(setup: unknown): setup is Json {
  return (
    isObject(setup) &&
    (setup.map === undefined || typeof setup.map === "string") &&
    (setup.options === undefined ||
      (isObject(setup.options) && Object.values(setup.options).every(isOption))) &&
    (setup.mods === undefined || isTextList(setup.mods)) &&
    (setup.restrictions === undefined || isTextList(setup.restrictions))
  );
}

export function lobbyPresetText(preset: LobbyPreset): string {
  return JSON.stringify({ name: preset.name, setup: JSON.parse(preset.setup) as unknown });
}

/** The preset in a text, or null if there is none. What stands around it, like a chat's code marks, is ignored. */
export function readLobbyPreset(text: string): LobbyPreset | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text.slice(text.indexOf("{"), text.lastIndexOf("}") + 1));
  } catch {
    return null;
  }
  if (!isObject(parsed) || typeof parsed.name !== "string" || !isSetup(parsed.setup)) return null;
  const name = Array.from(parsed.name.trim()).slice(0, MAX_NAME_CHARS).join("").trim();
  const setup = JSON.stringify(parsed.setup);
  if (!name || new TextEncoder().encode(setup).length > MAX_SETUP_BYTES) return null;
  return { name, setup };
}
