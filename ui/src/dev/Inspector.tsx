// The panel F9 opens over the client: what crossed the bridge, what each
// update changed, and recordings. Development only, so its text is English and
// not in the catalogue.

import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import type { AppState } from "../ipc/bindings";
import { useAppStore } from "../store/store";
import { parseRecording, RECORDING_LIMIT, type Recorder, type Recording } from "./recording";
import { RecordingPlayer, type PlaybackStatus, type PlaybackTarget } from "./recordingPlayer";
import { SCENARIOS, type ScenarioName } from "./scenarios";
import { stateChanges } from "./stateDiff";
import { entryName, type TrafficEntry, type TrafficLog } from "./trafficLog";
import "./inspector.css";

/** Longer JSON is cut: a whole state is megabytes, and the panel has to stay quick. */
const JSON_LIMIT = 100_000;

export interface InspectorProps {
  log: TrafficLog;
  recorder: Recorder;
  /** Only in the browser mode, where nothing real is behind the page. */
  playback: PlaybackTarget | null;
}

function json(value: unknown): string {
  const text = JSON.stringify(value, null, 2) ?? "undefined";
  return text.length > JSON_LIMIT ? `${text.slice(0, JSON_LIMIT)}\n(cut at ${JSON_LIMIT} characters)` : text;
}

function saveFile(recording: Recording): void {
  const url = URL.createObjectURL(new Blob([JSON.stringify(recording)], { type: "application/json" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = `faf-recording-${new Date().toISOString().slice(0, 19).replace(/:/g, "-")}.json`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

export function Inspector({ log, recorder, playback }: InspectorProps) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "F9" || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
      event.preventDefault();
      setOpen((shown) => !shown);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  // Hidden rather than unmounted, so a playback and the filter outlive a close.
  return <div hidden={!open}><Panel log={log} recorder={recorder} playback={playback} open={open} /></div>;
}

const NOTHING: readonly TrafficEntry[] = [];

function Panel({ log, recorder, playback, open }: InspectorProps & { open: boolean }) {
  // A closed panel does not redraw for traffic nobody is watching.
  const entries = useSyncExternalStore(log.subscribe, open ? log.snapshot : () => NOTHING);
  const [filter, setFilter] = useState("");
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const wanted = filter.trim().toLowerCase();
  const shown = entries.filter((entry) => entryName(entry).toLowerCase().includes(wanted));
  const selected = entries.find((entry) => entry.id === selectedId) ?? null;

  return (
    <section className="dev-inspector" aria-label="Inspector">
      <header className="dev-inspector-bar">
        <strong>Inspector</strong>
        <input type="search" placeholder="Filter, e.g. Lobby" value={filter} onChange={(event) => setFilter(event.target.value)} />
        <button type="button" onClick={() => log.clear()}>Clear</button>
        <RecordingControls recorder={recorder} />
        {playback && <Playback target={playback} />}
        <span className="dev-inspector-hint">F9 closes</span>
      </header>
      <div className="dev-inspector-body">
        <ol className="dev-inspector-list">
          {[...shown].reverse().map((entry) => (
            <li key={entry.id}>
              <button type="button" className={`is-${entry.kind}`} aria-pressed={entry.id === selectedId} onClick={() => setSelectedId(entry.id)}>
                <time>{new Date(entry.at).toISOString().slice(11, 23)}</time>
                <span>{entry.kind === "command" ? "\u2192" : "\u2190"} {entryName(entry)}</span>
                {entry.kind === "command" && entry.note && <em>{entry.note}</em>}
              </button>
            </li>
          ))}
        </ol>
        {selected ? <EntryDetail key={selected.id} entry={selected} /> : <CurrentState />}
      </div>
    </section>
  );
}

function EntryDetail({ entry }: { entry: TrafficEntry }) {
  const changes = useMemo(() => (entry.kind === "command" ? [] : stateChanges(entry.before, entry.after)), [entry]);
  const payload = entry.kind === "command" ? entry.command : entry.kind === "update" ? entry.update : entry.after;
  return (
    <div className="dev-inspector-detail">
      <button type="button" onClick={() => void navigator.clipboard.writeText(JSON.stringify(payload, null, 2))}>Copy JSON</button>
      {entry.kind !== "command" && (
        <>
          <h3>Changed{changes.length === 0 ? ": nothing" : ""}</h3>
          <table>
            <tbody>
              {changes.map((change) => (
                <tr key={change.path}><th>{change.path}</th><td>{change.before}</td><td>{change.after}</td></tr>
              ))}
            </tbody>
          </table>
        </>
      )}
      <h3>{entry.kind === "snapshot" ? "State" : "Payload"}</h3>
      <pre>{json(payload)}</pre>
    </div>
  );
}

function CurrentState() {
  const [slice, setSlice] = useState<keyof AppState>("session");
  const state = useAppStore((store) => store.state);
  return (
    <div className="dev-inspector-detail">
      <label>
        Current state{" "}
        <select value={slice} onChange={(event) => setSlice(event.target.value as keyof AppState)}>
          {Object.keys(state).map((name) => <option key={name}>{name}</option>)}
        </select>
      </label>
      <pre>{json(state[slice])}</pre>
    </div>
  );
}

function RecordingControls({ recorder }: { recorder: Recorder }) {
  const [running, setRunning] = useState(recorder.length !== null);
  const [finished, setFinished] = useState<Recording | null>(null);
  if (running) {
    return (
      <button type="button" className="is-recording" onClick={() => { setFinished(recorder.stop()); setRunning(false); }}>
        Stop recording
      </button>
    );
  }
  return (
    <>
      <button type="button" onClick={() => { recorder.start(useAppStore.getState().state); setFinished(null); setRunning(true); }}>
        Record
      </button>
      {finished && (
        <>
          <button type="button" onClick={() => saveFile(finished)}>
            Save {finished.entries.length} entries{finished.entries.length >= RECORDING_LIMIT ? " (limit reached)" : ""}
          </button>
          <button type="button" onClick={() => void navigator.clipboard.writeText(JSON.stringify(finished))}>Copy recording</button>
          <span className="dev-inspector-hint">Names, ids and messages are replaced. Read it through before sharing.</span>
        </>
      )}
    </>
  );
}

function Playback({ target }: { target: PlaybackTarget }) {
  const [player, setPlayer] = useState<RecordingPlayer | null>(null);
  const [status, setStatus] = useState<PlaybackStatus>({ position: 0, length: 0, playing: false });
  const [speed, setSpeed] = useState(1);
  const [error, setError] = useState<string | null>(null);

  const close = () => { player?.pause(); setPlayer(null); };
  const openFile = async (file: File) => {
    close();
    try {
      setPlayer(new RecordingPlayer(parseRecording(await file.text()), target, setStatus));
      setError(null);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    }
  };

  return (
    <>
      <select aria-label="Scenario" value="" onChange={(event) => { close(); target.replace(SCENARIOS[event.target.value as ScenarioName]()); }}>
        <option value="" disabled>Scenario</option>
        {Object.keys(SCENARIOS).map((name) => <option key={name}>{name}</option>)}
      </select>
      <label className="dev-inspector-file">
        Open recording
        <input type="file" accept=".json" onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) void openFile(file);
        }} />
      </label>
      {error && <span role="alert">{error}</span>}
      {player && (
        <>
          <button type="button" onClick={() => (status.playing ? player.pause() : player.play(speed))}>{status.playing ? "Pause" : "Play"}</button>
          <button type="button" onClick={() => player.step()}>Step</button>
          <button type="button" onClick={() => player.restart()}>Restart</button>
          <select aria-label="Speed" value={speed} onChange={(event) => {
            const next = Number(event.target.value);
            setSpeed(next);
            if (status.playing) player.play(next);
          }}>
            {[1, 4, 20, 1000].map((value) => <option key={value} value={value}>{value}x</option>)}
          </select>
          <output>{status.position}/{status.length}</output>
        </>
      )}
    </>
  );
}
