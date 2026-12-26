// What the browser mode's stand-in backend does with a command. Only what the
// interface cannot be used without: moving between tabs, changing settings,
// signing in and out, and chat. Everything else is left unanswered on purpose:
// a second implementation of the services would be one more thing to keep true.

import type { AppCommand, AppState, FrontendUpdate, NavState, SettingsCommand, SettingsState } from "../ipc/bindings";

type PlainObject = Record<string, unknown>;

const isPlainObject = (value: unknown): value is PlainObject =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** `patch` laid over `base`; an absent field keeps its value, a list is replaced whole. */
export function merged<T>(base: T, patch: unknown): T {
  if (!isPlainObject(base) || !isPlainObject(patch)) return (patch === undefined ? base : patch) as T;
  const next: PlainObject = { ...base };
  for (const [key, value] of Object.entries(patch)) next[key] = merged(next[key], value);
  return next as T;
}

const PATCHED_FIELDS = {
  patchPaths: "paths",
  patchGeneral: "general",
  patchAppearance: "appearance",
  patchNotifications: "notifications",
  patchChat: "chat",
  patchGame: "game",
  patchDiscord: "discord",
  patchWebLink: "webLink",
  patchConnectivity: "connectivity",
  patchDebug: "debug",
  patchUpdates: "updates",
  patchBrowsing: "browsing",
  patchEvents: "events",
} as const satisfies Partial<Record<SettingsCommand["type"], keyof SettingsState>>;

function answerSettings(settings: SettingsState, command: SettingsCommand): SettingsState | null {
  switch (command.type) {
    case "load": return settings;
    case "setTheme": return { ...settings, theme: command.payload.theme };
    case "setGamePath": return { ...settings, gamePath: command.payload.path };
    case "setReplayGamePath": return { ...settings, replayGamePath: command.payload.path };
    default: {
      if (!(command.type in PATCHED_FIELDS)) return null;
      const field = PATCHED_FIELDS[command.type as keyof typeof PATCHED_FIELDS];
      const { patch } = (command as { payload: { patch: unknown } }).payload;
      return { ...settings, [field]: merged(settings[field], patch) };
    }
  }
}

function answerNav(nav: NavState, command: Extract<AppCommand, { kind: "Nav" }>["command"]): NavState | null {
  switch (command.type) {
    case "select": return { ...nav, activeTab: command.payload.tab };
    case "selectMapsSection": return { ...nav, activeTab: "maps", mapsSection: command.payload.section };
    case "selectModsSection": return { ...nav, activeTab: "mods", modsSection: command.payload.section };
    case "selectReplaysSection": return { ...nav, activeTab: "replays", replaysSection: command.payload.section };
    case "selectSettingsSection": return { ...nav, activeTab: "settings", settingsSection: command.payload.section };
    case "selectChangelogSection": return { ...nav, activeTab: "changelog", changelogSection: command.payload.section };
    case "linkShown": return { ...nav, linkRequest: null };
    default: return null;
  }
}

/** The updates `command` leads to, or null when the browser mode has no answer to it. */
export function answerCommand(state: AppState, command: AppCommand): FrontendUpdate[] | null {
  switch (command.kind) {
    case "Nav": {
      const nav = answerNav(state.nav, command.command);
      return nav && [{ kind: "Nav", event: nav }];
    }
    case "Settings": {
      const settings = answerSettings(state.settings, command.command);
      return settings && [{ kind: "Settings", event: { field: "all", value: settings } }];
    }
    case "Auth":
      switch (command.command.type) {
        case "login":
        case "loginTest":
          return [{ kind: "Auth", event: { ...state.auth, status: "loggedIn", mode: "test", error: null, player: { id: 100, name: "Nuggets", roles: [] } } }];
        case "logout":
        case "logoutTest":
          return [{ kind: "Auth", event: { ...state.auth, status: "loggedOut", player: null } }];
        default: return null;
      }
    case "Chat": {
      const chat = command.command;
      switch (chat.type) {
        case "selectChannel":
          return [{ kind: "Chat", event: { type: "channelSelected", payload: { channel: chat.payload.channel } } }];
        case "leaveChannel":
          return [{ kind: "Chat", event: { type: "channelLeft", payload: { channel: chat.payload.channel } } }];
        case "sendMessage":
          return [{
            kind: "Chat",
            event: {
              type: "messageReceived",
              payload: {
                channel: chat.payload.channel,
                message: {
                  id: crypto.randomUUID(),
                  sender: state.chat.username,
                  content: chat.payload.content,
                  timestamp: new Date().toISOString(),
                  kind: "message",
                  replyTo: chat.payload.replyTo,
                },
              },
            },
          }];
        default: return null;
      }
    }
    default: return null;
  }
}
