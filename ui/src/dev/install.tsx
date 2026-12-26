// The development tools' way in. `main.tsx` loads this before the first
// render, and only under Vite's dev server: a build contains none of it.

import { createRoot } from "react-dom/client";
import { observeCommands } from "../ipc/client";
import { runsInPlainBrowser } from "../ipc/browserShell";
import { useAppStore } from "../store/store";
import { BrowserBackend } from "./browserBackend";
import { Inspector } from "./Inspector";
import { Recorder } from "./recording";
import type { PlaybackTarget } from "./recordingPlayer";
import { scenarioFrom, SCENARIOS } from "./scenarios";
import { TrafficLog } from "./trafficLog";

export function installDevTools(): void {
  const recorder = new Recorder();
  const log = new TrafficLog(recorder);

  observeCommands((command) => log.add({ kind: "command", command }));
  const { apply, hydrate } = useAppStore.getState();
  useAppStore.setState({
    apply: (update) => {
      const before = useAppStore.getState().state;
      apply(update);
      log.add({ kind: "update", update, before, after: useAppStore.getState().state });
    },
    hydrate: (state) => {
      const before = useAppStore.getState().state;
      hydrate(state);
      log.add({ kind: "snapshot", before, after: state });
    },
  });

  let playback: PlaybackTarget | null = null;
  if (runsInPlainBrowser()) {
    const scenario = scenarioFrom(window.location.search);
    const backend = new BrowserBackend(SCENARIOS[scenario](), (command) => log.markUnanswered(command));
    playback = {
      replace: (state) => backend.replace(state),
      publish: (update) => backend.publish(update),
      command: (command) => log.add({ kind: "command", command, note: "recorded" }),
    };
    console.info(`Browser mode, scenario "${scenario}": made-up data, no backend. See docs/dev-tools.md.`);
  }

  // Its own root beside the client's, so a screen that crashed can still be inspected.
  const container = document.createElement("div");
  document.body.append(container);
  createRoot(container).render(<Inspector log={log} recorder={recorder} playback={playback} />);
  console.info("F9 opens the inspector.");
}
