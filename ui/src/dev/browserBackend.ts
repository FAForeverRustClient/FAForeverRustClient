// The browser mode's backend: holds a state, answers the bridge, and sends the
// page ordered updates the way the shell does.

import type { AppCommand, AppState, FrontendMessage, FrontendUpdate, VersionedSnapshot } from "../ipc/bindings";
import { installBrowserShell } from "../ipc/browserShell";
import { applyEvent } from "../store/reducer";
import { answerCommand } from "./browserAnswers";

export class BrowserBackend {
  private revision = 1;
  private readonly emit: (event: string, payload: unknown) => void;

  constructor(private state: AppState, private readonly onUnanswered: (command: AppCommand) => void) {
    this.emit = installBrowserShell((command, args) => this.answer(command, args));
  }

  /** Put the page into `state`, as the shell does after a lag. */
  replace(state: AppState): void {
    this.state = state;
    this.send({ kind: "snapshot", revision: ++this.revision, state });
  }

  publish(update: FrontendUpdate): void {
    this.state = applyEvent(this.state, update);
    this.send({ kind: "event", revision: ++this.revision, event: update });
  }

  private send(message: FrontendMessage): void {
    this.emit("app://event", message);
  }

  private answer(command: string, args: Record<string, unknown>): unknown {
    switch (command) {
      case "snapshot": return { revision: this.revision, state: this.state } satisfies VersionedSnapshot;
      case "dispatch":
      case "dispatch_and_wait": {
        const sent = args.command as AppCommand;
        const updates = answerCommand(this.state, sent);
        if (updates === null) this.onUnanswered(sent);
        // After the call has returned, as over the real bridge.
        else queueMicrotask(() => updates.forEach((update) => this.publish(update)));
        return null;
      }
      case "webview_engine": return { platform: "browser", webkitVersion: null };
      case "list_notification_sounds":
      case "notification_displays":
      case "game_app_candidates": return [];
      case "unit_icons": return { units: [], strategic: [] };
      case "plugin:window|is_focused": return document.hasFocus();
      // Refused rather than faked, so the page takes its own "not there" path
      // instead of reading a picture or an analysis out of nothing.
      case "read_marked_map_preview":
      case "map_analysis":
      case "map_scene":
      case "map_scene_data":
      case "map_scene_assets":
      case "read_background_image":
      case "read_notification_sound": throw new Error(`${command} needs the desktop shell`);
      case "plugin:opener|open_url":
        window.open(String(args.url), "_blank", "noopener");
        return null;
      default: return null;
    }
  }
}
