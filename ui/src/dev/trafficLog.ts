// Everything that crossed the bridge lately: commands on their way out, and
// what the store applied, with the state on either side of it. The states are
// the store's own objects, which share whatever an update left alone, so
// keeping them costs what changed and not a copy each.

import type { AppCommand, AppState, FrontendUpdate } from "../ipc/bindings";
import type { Recorder } from "./recording";

/** How far back the inspector can look. */
export const LOG_LIMIT = 500;

export type TrafficEntry = { id: number; at: number } & (
  | { kind: "command"; command: AppCommand; note?: "unanswered" | "recorded" }
  | { kind: "update"; update: FrontendUpdate; before: AppState; after: AppState }
  | { kind: "snapshot"; before: AppState; after: AppState }
);

type NewEntry = TrafficEntry extends infer E ? (E extends TrafficEntry ? Omit<E, "id" | "at"> : never) : never;

export class TrafficLog {
  private entries: readonly TrafficEntry[] = [];
  private listeners = new Set<() => void>();
  private nextId = 1;

  constructor(private readonly recorder: Recorder) {}

  add(entry: NewEntry): void {
    const at = Date.now();
    // One the player sends back into the log was recorded once already.
    if (!(entry.kind === "command" && entry.note === "recorded")) this.recorder.add(entry, at);
    this.entries = [...this.entries.slice(-(LOG_LIMIT - 1)), { ...entry, id: this.nextId++, at }];
    this.changed();
  }

  /** The browser backend had no answer to `command`, the entry just logged for it. */
  markUnanswered(command: AppCommand): void {
    this.entries = this.entries.map((entry) =>
      entry.kind === "command" && entry.command === command ? { ...entry, note: "unanswered" } : entry);
    this.changed();
  }

  clear(): void {
    this.entries = [];
    this.changed();
  }

  readonly snapshot = (): readonly TrafficEntry[] => this.entries;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  private changed(): void {
    for (const listener of this.listeners) listener();
  }
}

/** `Lobby:join`, `Settings:theme`: the slice and what happened to it. */
export function entryName(entry: TrafficEntry): string {
  if (entry.kind === "snapshot") return "snapshot";
  const { kind } = entry.kind === "command" ? entry.command : entry.update;
  const inner: unknown = entry.kind === "command" ? entry.command.command : entry.update.event;
  if (typeof inner !== "object" || inner === null) return kind;
  const label = "type" in inner ? inner.type : "field" in inner ? inner.field : null;
  return typeof label === "string" ? `${kind}:${label}` : kind;
}
