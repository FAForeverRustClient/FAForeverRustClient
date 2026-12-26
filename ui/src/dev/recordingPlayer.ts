// Plays a recording into the browser backend: at its own pace, faster, or one
// entry at a time.

import type { AppState, AppCommand, FrontendUpdate } from "../ipc/bindings";
import type { Recording } from "./recording";

/** Where a recording is played to. */
export interface PlaybackTarget {
  replace(state: AppState): void;
  publish(update: FrontendUpdate): void;
  /** A command from the recording: shown, never carried out. */
  command(command: AppCommand): void;
}

export interface PlaybackStatus {
  position: number;
  length: number;
  playing: boolean;
}

export class RecordingPlayer {
  private position = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private readonly recording: Recording,
    private readonly target: PlaybackTarget,
    private readonly onStatus: (status: PlaybackStatus) => void,
  ) {
    this.restart();
  }

  restart(): void {
    this.halt();
    this.position = 0;
    this.target.replace(this.recording.initial);
    this.report();
  }

  /** Play on from here, `speed` times as fast as it happened. */
  play(speed: number): void {
    this.halt();
    this.scheduleNext(speed);
    this.report();
  }

  pause(): void {
    this.halt();
    this.report();
  }

  /** Pause, and play a single entry. */
  step(): void {
    this.halt();
    this.playOne();
    this.report();
  }

  private scheduleNext(speed: number): void {
    const next = this.recording.entries[this.position];
    if (next === undefined) return;
    const previous = this.recording.entries[this.position - 1]?.at ?? 0;
    this.timer = setTimeout(() => {
      this.timer = null;
      this.playOne();
      this.scheduleNext(speed);
      this.report();
    }, Math.max(0, next.at - previous) / speed);
  }

  private playOne(): void {
    const entry = this.recording.entries[this.position];
    if (entry === undefined) return;
    this.position += 1;
    if (entry.kind === "command") this.target.command(entry.command);
    else if (entry.kind === "update") this.target.publish(entry.update);
    else this.target.replace(entry.state);
  }

  private halt(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }

  private report(): void {
    this.onStatus({ position: this.position, length: this.recording.entries.length, playing: this.timer !== null });
  }
}
