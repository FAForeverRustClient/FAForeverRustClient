// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { steer } from "./controls";
import type { MapRenderer } from "./MapRenderer";

const camera = { turn: vi.fn(), move: vi.fn(), zoomBy: vi.fn(), shift: vi.fn(), reset: vi.fn() };
let stage: HTMLElement;
let close: HTMLButtonElement;
let letGo: () => void;

const pointer = (type: string, x: number, y: number, button = -1) =>
  stage.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 1, pointerType: "mouse", clientX: x, clientY: y, button }));
const space = (type: string) => {
  const event = new KeyboardEvent(type, { code: "Space", key: " ", bubbles: true, cancelable: true });
  close.dispatchEvent(event);
  return event;
};

beforeEach(() => {
  vi.clearAllMocks();
  close = document.createElement("button");
  stage = document.createElement("div");
  stage.tabIndex = 0;
  Object.defineProperty(stage, "clientWidth", { value: 100 });
  stage.setPointerCapture = vi.fn();
  document.body.append(close, stage);
  letGo = steer(stage, { camera, groundAt: () => null } as unknown as MapRenderer);
});

afterEach(() => {
  letGo();
  document.body.replaceChildren();
});

describe("steering the 3D view", () => {
  it.each([["left button", 0], ["wheel", 1]])("moves with the %s held", (_name, button) => {
    pointer("pointerdown", 10, 10, button);
    pointer("pointermove", 20, 10);
    expect(camera.move).toHaveBeenCalledWith(0.1, 0);
    expect(camera.turn).not.toHaveBeenCalled();
  });

  it("does nothing with the right button", () => {
    pointer("pointerdown", 10, 10, 2);
    pointer("pointermove", 20, 10);
    expect(camera.move).not.toHaveBeenCalled();
    expect(camera.turn).not.toHaveBeenCalled();
  });

  it("turns while the space bar is held, without a button", () => {
    pointer("pointerenter", 10, 10);
    expect(space("keydown").defaultPrevented).toBe(true);
    pointer("pointermove", 10, 30);
    expect(camera.turn).toHaveBeenCalledWith(0, 0.2);
    space("keyup");
    pointer("pointermove", 10, 50);
    expect(camera.turn).toHaveBeenCalledTimes(1);
  });

  it("leaves the space bar to the dialog's buttons away from the picture", () => {
    expect(space("keydown").defaultPrevented).toBe(false);
  });
});
