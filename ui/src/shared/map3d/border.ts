// The frame the game puts around a map ("Render World Border"), always the
// Seraphim one here. `UpdateWorldBorderState` in FAForever/fa picks its meshes
// by the map's shape, and `MapImager` in the engine places them.

import type { Assets } from "./assets";
import { Program, type Gl, type UniformValue } from "./gl";
import type { Vec3 } from "./math";
import { playableSides, type MapScene } from "./scene";
import { parseScm, uploadScm } from "./scm";
import { BORDER_FRAGMENT, BORDER_VERTEX } from "./shaders/border";

/** `UniformScale` of the meshes: they are made for a map 512 ogrids wide. */
const SCALE = 1 / 512;

interface Shape {
  /** The frame and the details on it. */
  parts: string[];
  /** The side of the map the mesh's width goes along. */
  along: number;
  turned: boolean;
}

/**
 * The game has frames for square maps and for those twice as wide as high. For
 * one twice as high as wide it draws none; here that is the wide one, turned.
 */
export function borderFor(width: number, height: number): Shape | null {
  const shape = (name: string, along: number, turned: boolean): Shape =>
    ({ parts: [name, `${name}_a`].map((part) => `/meshes/game/map-border_${part}`), along, turned });
  if (width === height) return shape("squ_sera", width, false);
  if (width === height * 2) return shape("hor_sera", width, false);
  if (height === width * 2) return shape("hor_sera", height, true);
  return null;
}

const filesOf = (part: string) => ({
  mesh: `${part}_lod0.scm`,
  albedo: `${part}_albedo.dds`,
  normals: `${part}_normalsts.dds`,
  specular: `${part}_specteam.dds`,
});

export class Border {
  private readonly shape: Shape | null;
  private readonly middle: Vec3;
  private readonly program: Program;
  private readonly meshes = new Map<string, { vertices: WebGLVertexArrayObject; indexCount: number } | null>();

  /** `low` and `high` are the lowest and the highest point of the ground. */
  constructor(private readonly gl: Gl, scene: MapScene, low: number, high: number) {
    const [x0, z0, x1, z1] = playableSides(scene);
    this.shape = borderFor(x1 - x0, z1 - z0);
    this.middle = [(x0 + x1) / 2, (low + high) / 2 + scene.borderElevation, (z0 + z1) / 2];
    this.program = new Program(gl, "border", BORDER_VERTEX, BORDER_FRAGMENT);
  }

  static texturePaths(scene: MapScene): string[] {
    const [x0, z0, x1, z1] = playableSides(scene);
    return (borderFor(x1 - x0, z1 - z0)?.parts ?? []).flatMap((part) => Object.values(filesOf(part)));
  }

  draw(uniforms: Record<string, UniformValue>, assets: Assets) {
    const { gl, shape } = this;
    if (!shape) return;
    gl.enable(gl.CULL_FACE);
    this.program.use({
      ...uniforms,
      Middle: this.middle,
      Scale: shape.along * SCALE,
      Turn: shape.turned ? [0, 1] : [1, 0],
    });
    for (const part of shape.parts) {
      const files = filesOf(part);
      const mesh = this.meshOf(files.mesh, assets);
      const [albedo, normals, specular] = [files.albedo, files.normals, files.specular].map((path) => assets.texture(path));
      if (!mesh || !albedo || !normals || !specular) continue;
      this.program.set({ albedoSampler: albedo.texture, normalsSampler: normals.texture, specularSampler: specular.texture });
      gl.bindVertexArray(mesh.vertices);
      gl.drawElements(gl.TRIANGLES, mesh.indexCount, gl.UNSIGNED_SHORT, 0);
    }
    gl.bindVertexArray(null);
    gl.disable(gl.CULL_FACE);
  }

  /** `undefined` while its file is still on the way. */
  private meshOf(path: string, assets: Assets) {
    if (this.meshes.has(path)) return this.meshes.get(path);
    const bytes = assets.takeMesh(path);
    if (!bytes) return undefined;
    const parsed = parseScm(bytes);
    const mesh = parsed && { vertices: uploadScm(this.gl, parsed), indexCount: parsed.indexCount };
    this.meshes.set(path, mesh);
    return mesh;
  }
}
