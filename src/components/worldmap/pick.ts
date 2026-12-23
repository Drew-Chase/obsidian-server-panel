// Finds the block under a ray, from the same arrays the cells are drawn from: the instanced rectangles, which are flat and
// axis-aligned, and the explicit quads of every other model.

import type { LayerArrays } from "./structure/instances";

type Triple = [number, number, number];

export interface PickHit {
  /** How far along the ray the hit is, in blocks. */
  distance: number;
  /** The block that was hit, cell-local. */
  block: Triple;
}

const FIRST_AXIS = [0, 0, 0, 0, 1, 1];
const SECOND_AXIS = [2, 2, 1, 1, 2, 2];
const NORMAL_AXIS = [1, 1, 2, 2, 0, 0];
/** Whether a direction's face sits on the far side of its block: up, south and east do. */
const FAR_SIDE = [0, 1, 0, 1, 0, 1];
const EPSILON = 1e-6;
/** How far past an explicit quad the hit is taken, so it lands inside the block the quad belongs to. */
const NUDGE = 0.01;

/** The nearest face of a cell's layers that the ray hits before `limit`, with the ray in cell-local blocks. */
export function pickLayers(layers: readonly LayerArrays[], origin: Triple, direction: Triple, limit: number): PickHit | undefined {
  let best: PickHit | undefined;
  let nearest = limit;
  for (const layer of layers) {
    const { instances, explicit } = layer;
    for (let index = 0; index < instances.count; index++) {
      const face = instances.direction[index];
      const normal = NORMAL_AXIS[face];
      const along = direction[normal];
      if (FAR_SIDE[face] ? along >= 0 : along <= 0) continue;
      const plane = instances.origin[index * 3 + normal] + FAR_SIDE[face];
      const distance = (plane - origin[normal]) / along;
      if (distance <= 0 || distance >= nearest) continue;
      const first = FIRST_AXIS[face];
      const second = SECOND_AXIS[face];
      const u = origin[first] + direction[first] * distance - instances.origin[index * 3 + first];
      if (u < 0 || u > instances.size[index * 2]) continue;
      const v = origin[second] + direction[second] * distance - instances.origin[index * 3 + second];
      if (v < 0 || v > instances.size[index * 2 + 1]) continue;
      const block: Triple = [0, 0, 0];
      block[normal] = plane - FAR_SIDE[face];
      block[first] = Math.floor(origin[first] + direction[first] * distance);
      block[second] = Math.floor(origin[second] + direction[second] * distance);
      nearest = distance;
      best = { distance, block };
    }
    for (let quad = 0; quad < explicit.quads; quad++) {
      const at = quad * 12;
      const distance = Math.min(
        triangle(explicit.positions, at, at + 3, at + 6, origin, direction),
        triangle(explicit.positions, at, at + 6, at + 9, origin, direction),
      );
      if (distance >= nearest) continue;
      nearest = distance;
      const inside = distance + NUDGE;
      best = {
        distance,
        block: [
          Math.floor(origin[0] + direction[0] * inside),
          Math.floor(origin[1] + direction[1] * inside),
          Math.floor(origin[2] + direction[2] * inside),
        ],
      };
    }
  }
  return best;
}

/** Where the ray enters an axis-aligned box, or `Infinity` when it misses. A ray that starts inside enters at zero. */
export function enterBox(origin: Triple, direction: Triple, low: Triple, high: Triple): number {
  let enter = 0;
  let leave = Infinity;
  for (let axis = 0; axis < 3; axis++) {
    if (Math.abs(direction[axis]) < EPSILON) {
      if (origin[axis] < low[axis] || origin[axis] > high[axis]) return Infinity;
      continue;
    }
    const a = (low[axis] - origin[axis]) / direction[axis];
    const b = (high[axis] - origin[axis]) / direction[axis];
    enter = Math.max(enter, Math.min(a, b));
    leave = Math.min(leave, Math.max(a, b));
  }
  return enter <= leave ? enter : Infinity;
}

/** The distance at which the ray crosses a triangle of `positions`, from either side, or `Infinity`. */
function triangle(positions: Float32Array, a: number, b: number, c: number, origin: Triple, direction: Triple): number {
  const e1x = positions[b] - positions[a];
  const e1y = positions[b + 1] - positions[a + 1];
  const e1z = positions[b + 2] - positions[a + 2];
  const e2x = positions[c] - positions[a];
  const e2y = positions[c + 1] - positions[a + 1];
  const e2z = positions[c + 2] - positions[a + 2];
  const px = direction[1] * e2z - direction[2] * e2y;
  const py = direction[2] * e2x - direction[0] * e2z;
  const pz = direction[0] * e2y - direction[1] * e2x;
  const determinant = e1x * px + e1y * py + e1z * pz;
  if (Math.abs(determinant) < EPSILON) return Infinity;
  const inverse = 1 / determinant;
  const tx = origin[0] - positions[a];
  const ty = origin[1] - positions[a + 1];
  const tz = origin[2] - positions[a + 2];
  const u = (tx * px + ty * py + tz * pz) * inverse;
  if (u < 0 || u > 1) return Infinity;
  const qx = ty * e1z - tz * e1y;
  const qy = tz * e1x - tx * e1z;
  const qz = tx * e1y - ty * e1x;
  const v = (direction[0] * qx + direction[1] * qy + direction[2] * qz) * inverse;
  if (v < 0 || u + v > 1) return Infinity;
  const distance = (e2x * qx + e2y * qy + e2z * qz) * inverse;
  return distance > 0 ? distance : Infinity;
}
