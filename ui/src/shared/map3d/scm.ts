// The game's meshes. A vertex of an SCM file already has the layout a graphics
// card reads, so its bytes go there as they are.

import type { Gl } from "./gl";

export const SCM_VERTEX_BYTES = 68;

export interface ScmMesh {
  vertices: Uint8Array;
  indices: Uint8Array;
  indexCount: number;
  /** From the mesh's origin to its farthest corner. */
  radius: number;
}

const MAGIC = 0x4c444f4d; // "MODL"

/** `null` for a file that is damaged. */
export function parseScm(bytes: Uint8Array): ScmMesh | null {
  if (bytes.length < 48) return null;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const word = (at: number) => view.getUint32(at, true);
  if (word(0) !== MAGIC) return null;
  const [vertexAt, vertexCount, indexAt, indexCount] = [word(16), word(24), word(28), word(32)];
  const vertexEnd = vertexAt + vertexCount * SCM_VERTEX_BYTES;
  const indexEnd = indexAt + indexCount * 2;
  if (vertexCount === 0 || indexCount === 0 || vertexEnd > bytes.length || indexEnd > bytes.length) return null;
  for (let at = indexAt; at < indexEnd; at += 2) {
    if (view.getUint16(at, true) >= vertexCount) return null;
  }
  let radius = 0;
  for (let at = vertexAt; at < vertexEnd; at += SCM_VERTEX_BYTES) {
    const corner = [0, 4, 8].map((part) => view.getFloat32(at + part, true));
    radius = Math.max(radius, Math.hypot(corner[0], corner[1], corner[2]));
  }
  return {
    vertices: bytes.subarray(vertexAt, vertexEnd),
    indices: bytes.subarray(indexAt, indexEnd),
    indexCount,
    radius,
  };
}

/**
 * The mesh on the graphics card: position, normal, tangent, binormal and two
 * texture coordinates, at the locations 0 to 5.
 */
export function uploadScm(gl: Gl, mesh: ScmMesh): WebGLVertexArrayObject {
  const vertices = gl.createVertexArray();
  gl.bindVertexArray(vertices);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, mesh.vertices, gl.STATIC_DRAW);
  [[3, 0], [3, 12], [3, 24], [3, 36], [2, 48], [2, 56]].forEach(([size, offset], location) => {
    gl.enableVertexAttribArray(location);
    gl.vertexAttribPointer(location, size, gl.FLOAT, false, SCM_VERTEX_BYTES, offset);
  });
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW);
  gl.bindVertexArray(null);
  return vertices;
}
