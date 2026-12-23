import { describe, expect, it } from "vitest";
import { enterBox, pickLayers } from "./pick";
import type { LayerArrays } from "./structure/instances";

function layer(parts: Partial<{ origin: number[]; size: number[]; direction: number[]; positions: number[] }>): LayerArrays {
  const direction = parts.direction ?? [];
  const positions = parts.positions ?? [];
  return {
    instances: {
      count: direction.length,
      origin: Uint8Array.from(parts.origin ?? []),
      size: Uint8Array.from(parts.size ?? []),
      direction: Uint8Array.from(direction),
      pattern: new Uint8Array(direction.length),
      cell: new Uint16Array(direction.length * 2),
      tint: new Uint8Array(direction.length * 3),
      shade: new Uint8Array(direction.length * 4),
      sky: new Uint8Array(direction.length * 4),
      block: new Uint8Array(direction.length * 4),
    },
    explicit: {
      quads: positions.length / 12,
      positions: Float32Array.from(positions),
      uvs: new Float32Array(0),
      colours: new Float32Array(0),
      levels: new Uint8Array(0),
      indices: new Uint32Array(0),
    },
  };
}

describe("picking", () => {
  it("hits the top of a merged floor and names the block under the ray", () => {
    const floor = layer({ origin: [0, 9, 0], size: [16, 16], direction: [1] });
    const hit = pickLayers([floor], [3.5, 20, 7.25], [0, -1, 0], 100);
    expect(hit?.distance).toBeCloseTo(10);
    expect(hit?.block).toEqual([3, 9, 7]);
  });

  it("ignores faces that look away from the ray and takes the nearest of the rest", () => {
    const walls = layer({ origin: [4, 0, 0, 8, 0, 0, 12, 0, 0], size: [4, 4, 4, 4, 4, 4], direction: [5, 4, 4] });
    const hit = pickLayers([walls], [0, 1.5, 1.5], [1, 0, 0], 100);
    expect(hit?.block).toEqual([8, 1, 1]);
    expect(hit?.distance).toBeCloseTo(8);
  });

  it("misses a rectangle the ray passes beside, and anything past the limit", () => {
    const floor = layer({ origin: [0, 0, 0], size: [2, 2], direction: [1] });
    expect(pickLayers([floor], [5, 10, 5], [0, -1, 0], 100)).toBeUndefined();
    expect(pickLayers([floor], [1, 10, 1], [0, -1, 0], 5)).toBeUndefined();
  });

  it("hits a model's own quad and names the block it stands in", () => {
    const cross = layer({ positions: [2, 5, 2.5, 3, 5, 2.5, 3, 6, 2.5, 2, 6, 2.5] });
    const hit = pickLayers([cross], [2.5, 5.5, 0], [0, 0, 1], 100);
    expect(hit?.distance).toBeCloseTo(2.5);
    expect(hit?.block).toEqual([2, 5, 2]);
  });

  it("finds where a ray enters a box", () => {
    expect(enterBox([-10, 5, 5], [1, 0, 0], [0, 0, 0], [64, 64, 64])).toBe(10);
    expect(enterBox([5, 5, 5], [1, 0, 0], [0, 0, 0], [64, 64, 64])).toBe(0);
    expect(enterBox([-10, 80, 5], [1, 0, 0], [0, 0, 0], [64, 64, 64])).toBe(Infinity);
    expect(enterBox([-10, 5, 5], [-1, 0, 0], [0, 0, 0], [64, 64, 64])).toBe(Infinity);
  });
});
