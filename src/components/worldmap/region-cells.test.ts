import { describe, expect, it } from "vitest";
import type { MapManifest } from "./map-source";
import { locate, mapBounds, mapTop, RegionCells, regionCells } from "./region-cells";

function encode(columns: Record<number, bigint>): string {
  const bytes = new Uint8Array(64 * 8);
  const view = new DataView(bytes.buffer);
  for (const [column, mask] of Object.entries(columns)) {
    view.setBigUint64(Number(column) * 8, mask, true);
  }
  return btoa(String.fromCharCode(...bytes));
}

const layer = (cellY: number) => 1n << BigInt(cellY + 32);

describe("region cells", () => {
  it("reads which cells a region holds from its column masks", () => {
    const cells = new RegionCells(1, encode({ 0: layer(0) | layer(-1), 10: layer(4) }));
    expect(cells.has(0, 0, 0)).toBe(true);
    expect(cells.has(0, -1, 0)).toBe(true);
    expect(cells.has(0, 1, 0)).toBe(false);
    expect(cells.has(2, 4, 1)).toBe(true);
    expect(cells.has(1, 4, 2)).toBe(false);
    expect(cells.has(0, 40, 0)).toBe(false);
    expect(cells.top()).toBe(4);
  });

  it("treats a region from before cells were recorded as empty", () => {
    const cells = new RegionCells(1, "");
    expect(cells.has(0, 0, 0)).toBe(false);
    expect(cells.top()).toBeUndefined();
  });

  it("finds a cell's region and its place inside it, also west and north of the origin", () => {
    expect(locate([9, 0, 3])).toEqual({ region: "1,0", localX: 1, localZ: 3 });
    expect(locate([-1, 2, -9])).toEqual({ region: "-1,-2", localX: 7, localZ: 7 });
  });

  it("measures the map from its regions", () => {
    const tile = (x: number, z: number, cells: string) => ({ x, z, file: "", heights: "", cells, version: 1 });
    const manifest = { tiles: [tile(-1, 0, encode({ 0: layer(-1) })), tile(1, 2, encode({ 5: layer(3) }))] } as MapManifest;
    expect(mapBounds(manifest)).toEqual({ minX: -512, maxX: 1024, minZ: 0, maxZ: 1536 });
    expect(mapTop(regionCells(manifest).values())).toBe(256);
    expect(mapBounds({ tiles: [] } as unknown as MapManifest)).toBeUndefined();
  });
});
