// Stands in for the Tauri shell when the page runs in a plain browser, so
// `client.ts` and `native.ts` work there unchanged. Development only: loaded
// by `dev/install`, never part of a build.
//
// Tauri's own `mockIPC` carries the calls. Its event half is not used: it
// never removes a listener, so StrictMode's discarded first subscription
// would warn on every event from then on.

import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";

export type ShellAnswer = (command: string, args: Record<string, unknown>) => unknown;

interface TauriInternals {
  runCallback(id: number, data: unknown): void;
}

/** True when no shell is there to answer. */
export function runsInPlainBrowser(): boolean {
  return !("__TAURI_INTERNALS__" in window);
}

/** Answer every bridge call with `answer`. Returns the way to send the page an event. */
export function installBrowserShell(answer: ShellAnswer): (event: string, payload: unknown) => void {
  const listeners = new Map<string, Set<number>>();

  mockWindows("main");
  mockConvertFileSrc("windows");
  mockIPC((command, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    const event = String(args.event);
    switch (command) {
      case "plugin:event|listen": {
        const handler = Number(args.handler);
        const known = listeners.get(event) ?? new Set<number>();
        listeners.set(event, known.add(handler));
        return handler;
      }
      case "plugin:event|unlisten":
        listeners.get(event)?.delete(Number(args.eventId));
        return null;
      default:
        return answer(command, args);
    }
  });

  const { __TAURI_INTERNALS__: internals } = window as unknown as { __TAURI_INTERNALS__: TauriInternals };
  return (event, payload) => {
    for (const id of [...(listeners.get(event) ?? [])]) internals.runCallback(id, { event, id, payload });
  };
}
