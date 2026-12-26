// The game's camera: a point on the ground it looks at, and how much of the
// world fits across the screen there, which the game calls the zoom. The fog,
// the levels of detail and the fading of decals are all measured in it.

import { add, clamp, cross, frustumPlanes, multiply, perspective, scaled, viewMatrix, type Mat4, type Plane, type Vec3 } from "./math";

const NEAR_ZOOM = 5;
const NEAR_VIEW_DEGREES = 65;
const FAR_VIEW_DEGREES = 60;
const LOWEST_PITCH = 0.05;
/** The share of the way to the ground's height gone in one frame. */
const SETTLING = 0.2;
const STEEPEST_PITCH = Math.PI / 2 - 0.001;
/** How far the view goes up from where the point looked at is in its middle. */
const HIGHEST_LIFT = 1.2;

export interface CameraState {
  target: Vec3;
  zoom: number;
  /** Radians: 0 looks north. */
  heading: number;
  /** Radians below the horizon, seen from the eye to `target`. */
  pitch: number;
  /** Radians the view is raised from there, to look over the horizon. */
  lift: number;
}

/** What one frame is drawn with. */
export interface CameraView {
  eye: Vec3;
  right: Vec3;
  up: Vec3;
  forward: Vec3;
  zoom: number;
  distance: number;
  view: Mat4;
  projection: Mat4;
  viewProjection: Mat4;
  planes: Plane[];
  slopeX: number;
  slopeY: number;
  near: number;
}

export class OrbitCamera {
  readonly state: CameraState;

  /** `sides` are the west, north, east and south end of what it moves over. */
  constructor(private readonly sides: readonly [number, number, number, number], private readonly ground: number) {
    this.state = this.start();
  }

  private start(): CameraState {
    const { sides: [x0, z0, x1, z1], ground } = this;
    return { target: [(x0 + x1) / 2, ground, (z0 + z1) / 2], zoom: this.longest * 1.15, heading: 0, pitch: 0.9, lift: 0 };
  }

  /** Back to the whole map, seen from the south. */
  reset() {
    Object.assign(this.state, this.start());
  }

  private get longest(): number {
    const [x0, z0, x1, z1] = this.sides;
    return Math.max(x1 - x0, z1 - z0);
  }

  get maxZoom(): number {
    return this.longest * 2;
  }

  /**
   * Turn around the point looked at, by a share of the screen. Once the eye is
   * as low as it goes, it stays there and looks up instead.
   */
  turn(dx: number, dy: number) {
    const { state } = this;
    state.heading += dx * Math.PI;
    const angle = state.pitch - state.lift + dy * Math.PI;
    if (dy < 0) state.pitch = clamp(angle, LOWEST_PITCH, state.pitch);
    else state.pitch = clamp(angle, state.pitch, STEEPEST_PITCH);
    state.lift = clamp(state.pitch - angle, 0, HIGHEST_LIFT);
  }

  /** Move over the ground, by a share of the screen's width. */
  move(dx: number, dy: number) {
    const { heading, zoom } = this.state;
    const [sin, cos] = [Math.sin(heading), Math.cos(heading)];
    this.shift((-dx * cos + dy * sin) * zoom, (-dx * sin - dy * cos) * zoom);
  }

  /** Move over the ground, in ogrids. */
  shift(x: number, z: number) {
    const { state: { target }, sides: [x0, z0, x1, z1] } = this;
    target[0] = clamp(target[0] + x, x0, x1);
    target[2] = clamp(target[2] + z, z0, z1);
  }

  /** The point looked at sinks and climbs with the ground it is moved over. */
  settle(ground: number) {
    const { target } = this.state;
    const away = ground - target[1];
    target[1] = Math.abs(away) < 0.01 ? ground : target[1] + away * SETTLING;
  }

  /** Raised until the eye is out of the ground `heightAt` describes; it goes on looking the same way. */
  clear(heightAt: (x: number, z: number) => number) {
    const { state } = this;
    for (let tries = 0; tries < 60; tries++) {
      const { eye, distance } = this.view(1);
      if (eye[1] > heightAt(eye[0], eye[2]) + Math.min(1, distance * 0.05)) return;
      if (state.pitch >= STEEPEST_PITCH) return;
      const raised = Math.min(STEEPEST_PITCH, state.pitch + 0.02);
      if (state.lift > 0) state.lift = Math.min(HIGHEST_LIFT, state.lift + raised - state.pitch);
      state.pitch = raised;
    }
  }

  /** Nearer below 1, farther above it. */
  zoomBy(factor: number) {
    this.state.zoom = clamp(this.state.zoom * factor, NEAR_ZOOM, this.maxZoom);
  }

  view(aspect: number): CameraView {
    const { target, zoom, heading, pitch, lift } = this.state;
    const share = Math.log(zoom / NEAR_ZOOM) / Math.log(this.maxZoom / NEAR_ZOOM);
    const angle = ((NEAR_VIEW_DEGREES + (FAR_VIEW_DEGREES - NEAR_VIEW_DEGREES) * clamp(share, 0, 1)) * Math.PI) / 180;
    const slopeX = Math.tan(angle / 2);
    const slopeY = slopeX / aspect;
    const distance = zoom / 2 / slopeX;
    const right: Vec3 = [Math.cos(heading), 0, Math.sin(heading)];
    const towards = (below: number): Vec3 =>
      [Math.sin(heading) * Math.cos(below), -Math.sin(below), -Math.cos(heading) * Math.cos(below)];
    const forward = towards(pitch - lift);
    const up = cross(right, forward);
    const eye = add(target, scaled(towards(pitch), -distance));
    const near = Math.max(distance * 0.01, 0.01);
    const view = viewMatrix(eye, right, up, forward);
    const projection = perspective(slopeX, slopeY, near, distance + 17000);
    const viewProjection = multiply(projection, view);
    return { eye, right, up, forward, zoom, distance, view, projection, viewProjection, planes: frustumPlanes(viewProjection), slopeX, slopeY, near };
  }
}

/** How much of the world fits across the screen where `point` is. */
export function widthAt(camera: CameraView, x: number, y: number, z: number): number {
  const { eye, forward, slopeX } = camera;
  return 2 * slopeX * ((x - eye[0]) * forward[0] + (y - eye[1]) * forward[1] + (z - eye[2]) * forward[2]);
}
