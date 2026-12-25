import { describe, expect, it } from "vitest";
import { borderFor } from "./border";
import { OrbitCamera } from "./camera";

describe("the camera of the 3D view", () => {
  const upwards = (camera: OrbitCamera) => camera.view(16 / 9).forward[1];

  it("goes down to the ground and then looks up over the horizon", () => {
    const camera = new OrbitCamera([0, 0, 512, 512], 20);
    expect(upwards(camera)).toBeLessThan(0);
    for (let i = 0; i < 20; i++) camera.turn(0, -0.05);
    expect(upwards(camera)).toBeGreaterThan(0.5);
    // The eye has not gone under the point it turns around.
    expect(camera.view(1).eye[1]).toBeGreaterThan(20);
  });

  it("stays over what is played on", () => {
    const camera = new OrbitCamera([128, 256, 896, 512], 20);
    expect(camera.state.target).toEqual([512, 20, 384]);
    expect(camera.maxZoom).toBe(1536);
    camera.shift(-5000, 5000);
    expect(camera.state.target).toEqual([128, 20, 512]);
  });

  it("comes back down the way it went up", () => {
    const camera = new OrbitCamera([0, 0, 512, 512], 20);
    const before = upwards(camera);
    camera.turn(0, -0.5);
    camera.turn(0, 0.5);
    expect(upwards(camera)).toBeCloseTo(before);
    expect(camera.state.lift).toBeCloseTo(0);
  });

  it("looks the same way when a hill raises it", () => {
    const camera = new OrbitCamera([0, 0, 512, 512], 20);
    camera.state.zoom = 40;
    camera.turn(0, -0.35);
    const before = upwards(camera);
    camera.clear(() => 30);
    expect(camera.view(1).eye[1]).toBeGreaterThan(30);
    expect(upwards(camera)).toBeCloseTo(before);
  });

  it("keeps its point in the middle when a hill raises it before it looks up", () => {
    const camera = new OrbitCamera([0, 0, 512, 512], 20);
    camera.state.zoom = 40;
    camera.state.pitch = 0.1;
    camera.clear(() => 30);
    expect(camera.view(1).eye[1]).toBeGreaterThan(30);
    expect(camera.state.lift).toBe(0);
  });
});

describe("the frame around the map", () => {
  it("follows the map's shape", () => {
    expect(borderFor(512, 512)).toMatchObject({ along: 512, turned: false, parts: ["/meshes/game/map-border_squ_sera", "/meshes/game/map-border_squ_sera_a"] });
    expect(borderFor(1024, 512)).toMatchObject({ along: 1024, turned: false });
    expect(borderFor(512, 1024)).toMatchObject({ along: 1024, turned: true });
    expect(borderFor(512, 768)).toBeNull();
  });
});
