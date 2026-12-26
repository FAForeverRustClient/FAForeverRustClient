// The single typed bridge to the backend. No component calls `invoke`/`listen`
// directly: they go through here (ARCHITECTURE.md §4). Types come from the
// generated `bindings.ts`, so this surface can never drift from Rust.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppCommand, FrontendMessage, VersionedSnapshot } from "./bindings";

const EVENT_CHANNEL = "app://event";

type CommandErrorHandler = (message: string) => void;

let commandErrorHandler: CommandErrorHandler | null = null;
let pendingCommandError: string | null = null;
let commandObserver: ((command: AppCommand) => void) | null = null;

/** Show every command to `observer` on its way out. For the development inspector (`dev/install`). */
export function observeCommands(observer: (command: AppCommand) => void): void {
  commandObserver = observer;
}

function invokeCommand(entry: "dispatch" | "dispatch_and_wait", command: AppCommand): Promise<void> {
  commandObserver?.(command);
  return invoke(entry, { command });
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function reportCommandError(error: unknown): void {
  const message = errorMessage(error);
  if (commandErrorHandler) {
    commandErrorHandler(message);
  } else {
    pendingCommandError = message;
  }
}

export const ipc = {
  /** UI → backend; resolves once the bounded runtime queue accepts the command. */
  dispatch(command: AppCommand): Promise<void> {
    return invokeCommand("dispatch", command);
  },

  /** Resolve only after the command's service effect has finished. */
  settle(command: AppCommand): Promise<void> {
    return invokeCommand("dispatch_and_wait", command);
  },

  /** UI → backend for event handlers. Bridge failures are reported centrally. */
  send(command: AppCommand): void {
    void invokeCommand("dispatch", command).catch(reportCommandError);
  },

  /** Run another bridge-backed operation without creating a floating promise. */
  run(operation: Promise<unknown>): void {
    void operation.catch(reportCommandError);
  },

  /** Register the shell-level destination for unhandled bridge failures. */
  onCommandError(handler: CommandErrorHandler): () => void {
    commandErrorHandler = handler;
    if (pendingCommandError) {
      handler(pendingCommandError);
      pendingCommandError = null;
    }
    return () => {
      if (commandErrorHandler === handler) commandErrorHandler = null;
    };
  },

  /**
   * Write a line to the client log saying the page was too busy to answer
   * clicks for a while, and where. Diagnostics only: a failure is ignored.
   */
  reportStall(busyMilliseconds: number, longestMilliseconds: number, place: string): void {
    void invoke("report_webview_stall", {
      busyMilliseconds: Math.round(busyMilliseconds),
      longestMilliseconds: Math.round(longestMilliseconds),
      place,
    }).catch(() => {});
  },

  /**
   * Write a line to the client log saying what applying backend events cost
   * the page over the last window, and which event was slowest. Diagnostics
   * only: a failure is ignored.
   */
  reportEventCost(events: number, totalMilliseconds: number, slowestEvent: string, slowestMilliseconds: number): void {
    void invoke("report_event_cost", {
      events,
      totalMilliseconds: Math.round(totalMilliseconds),
      slowestEvent,
      slowestMilliseconds: Math.round(slowestMilliseconds),
    }).catch(() => {});
  },

  /**
   * Write a line to the client log saying a notification was not announced on
   * the desktop, and why. Only for those, never for one that was delivered.
   * Diagnostics only: a failure is ignored.
   */
  reportNotificationSkip(kind: string, outcome: string, detail?: string): void {
    void invoke("report_notification_skip", { kind, outcome, detail: detail ?? null }).catch(() => {});
  },

  /** Backend → UI: consistent snapshot for initial hydration. */
  snapshot(): Promise<VersionedSnapshot> {
    return invoke<VersionedSnapshot>("snapshot");
  },

  /** Subscribe to ordered deltas and lag-recovery snapshots. */
  onMessage(handler: (message: FrontendMessage) => void): Promise<UnlistenFn> {
    return listen<FrontendMessage>(EVENT_CHANNEL, (e) => handler(e.payload));
  },
};
