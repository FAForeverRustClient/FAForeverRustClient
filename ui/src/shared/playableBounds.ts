import type { PlayableBounds } from "../ipc/bindings";

/** Normalized playable rectangle `[x0, z0, x1, z1]` with each coordinate in `0..1`. */
export type NormalizedBounds = readonly [number, number, number, number];

/** Common `<img>` props for client-side playable-bounds clipping and clipboard metadata. */
export type PlayableBoundsImgProps = {
  style?: { clipPath: string };
  "data-playable-bounds"?: string;
};

/**
 * Normalize ogrid playable bounds of a map `width` by `height` into `0..1`
 * fractions of its square preview, in which a map that is not square sits
 * centred at its own proportions with bars on the short axis. The same sums
 * as `PlayableBounds::normalized` on the Rust side.
 */
export function normalizePlayableBounds(
  bounds: PlayableBounds | null | undefined,
  width: number | undefined,
  height: number | undefined,
): NormalizedBounds | null {
  if (!bounds || !width || !height || width <= 0 || height <= 0) return null;
  const side = Math.max(width, height);
  const along = (value: number, extent: number) =>
    (Math.max(0, Math.min(extent, value)) + (side - extent) / 2) / side;
  return toNormalizedBounds([
    along(bounds.x0, width),
    along(bounds.z0, height),
    along(bounds.x1, width),
    along(bounds.z1, height),
  ]);
}

/** Validate a 4-element tuple (such as an IPC payload) into `NormalizedBounds`. */
export function toNormalizedBounds(
  raw: readonly (number | null)[] | null | undefined,
): NormalizedBounds | null {
  if (!raw || raw.length !== 4 || !raw.every((value) => value !== null && Number.isFinite(value))) {
    return null;
  }
  const [x0, z0, x1, z1] = raw as readonly number[];
  if (x0 < 0 || z0 < 0 || x1 > 1 || z1 > 1 || x1 <= x0 || z1 <= z0) return null;
  return [x0, z0, x1, z1];
}

/** Decode `data-playable-bounds` back into normalized `[x0, z0, x1, z1]` bounds. */
export function parsePlayableBounds(raw: string | undefined): NormalizedBounds | null {
  if (!raw) return null;
  return toNormalizedBounds(raw.split(",").map(Number));
}

export function playableBoundsClipPath(bounds: NormalizedBounds | null): string | undefined {
  if (!bounds) return undefined;
  const [x0, z0, x1, z1] = bounds;
  const pct = (share: number) => `${Number((share * 100).toFixed(5))}%`;
  return `inset(${pct(z0)} ${pct(1 - x1)} ${pct(1 - z1)} ${pct(x0)})`;
}

/**
 * The `<img>` props that clip a picture to `bounds` and tell the copy button
 * which part of it to keep, or none. `playableBoundsImgProps` decides first
 * whether a picture still needs clipping at all.
 */
export function playableBoundsClipProps(bounds: NormalizedBounds | null): PlayableBoundsImgProps {
  const clipPath = playableBoundsClipPath(bounds);
  return bounds && clipPath ? { style: { clipPath }, "data-playable-bounds": bounds.join(",") } : {};
}
