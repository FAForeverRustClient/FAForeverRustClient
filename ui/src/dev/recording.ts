// A stretch of one session, in a file: the state it began with, then every
// command, update and snapshot with its time. Played back in the browser mode,
// it takes the page through the same states without a login, a server or a game.

import type { AppCommand, AppState, FrontendUpdate } from "../ipc/bindings";
import { redacted } from "./redact";

const FORMAT = "faf-client-recording";
const VERSION = 1;

/** Past this many entries a recording stops by itself, so a forgotten one ends. */
export const RECORDING_LIMIT = 20_000;

/** `at` is milliseconds since the recording began. */
export type RecordedEntry = { at: number } & (
  | { kind: "command"; command: AppCommand }
  | { kind: "update"; update: FrontendUpdate }
  | { kind: "snapshot"; state: AppState }
);

export interface Recording {
  format: typeof FORMAT;
  version: typeof VERSION;
  clientVersion: string;
  initial: AppState;
  entries: RecordedEntry[];
}

type Traffic =
  | { kind: "command"; command: AppCommand }
  | { kind: "update"; update: FrontendUpdate }
  | { kind: "snapshot"; after: AppState };

export class Recorder {
  private running: { startedAt: number; initial: AppState; entries: RecordedEntry[] } | null = null;

  /** Entries recorded so far, or null when none is running. */
  get length(): number | null {
    return this.running?.entries.length ?? null;
  }

  start(initial: AppState): void {
    this.running = { startedAt: Date.now(), initial, entries: [] };
  }

  add(traffic: Traffic, now: number): void {
    if (this.running === null || this.running.entries.length >= RECORDING_LIMIT) return;
    const at = now - this.running.startedAt;
    this.running.entries.push(
      traffic.kind === "command" ? { at, kind: "command", command: traffic.command }
        : traffic.kind === "update" ? { at, kind: "update", update: traffic.update }
          : { at, kind: "snapshot", state: traffic.after },
    );
  }

  /** End the recording and hand it over, with the people taken out. */
  stop(): Recording | null {
    if (this.running === null) return null;
    const { initial, entries } = this.running;
    this.running = null;
    return redacted<Recording>({
      format: FORMAT,
      version: VERSION,
      clientVersion: initial.session.backendVersion,
      initial,
      entries,
    });
  }
}

/** Read a recording file. Throws, saying why, for anything that is not one. */
export function parseRecording(text: string): Recording {
  const value = JSON.parse(text) as Partial<Recording> | null;
  if (value?.format !== FORMAT) throw new Error("not a client recording");
  if (value.version !== VERSION) throw new Error(`recording format ${String(value.version)}, expected ${VERSION}`);
  if (!value.initial || !Array.isArray(value.entries)) throw new Error("the recording is incomplete");
  return value as Recording;
}
