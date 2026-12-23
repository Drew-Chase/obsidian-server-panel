import type { CellCoord, MapManifest } from "./map-source";

/** Cells per region side, since a region is 32 chunks and a cell is four. */
export const CELLS_PER_REGION = 8;
/** A cell is four chunks and four sections on each side: 64 blocks, the grid the server bundles by. */
export const CELL_BLOCKS = 64;
export const REGION_BLOCKS = CELLS_PER_REGION * CELL_BLOCKS;
/** The cell layer that bit 0 of a column's mask stands for. */
const LOWEST_LAYER = -32;
const LAYERS = 64;
const COLUMNS = CELLS_PER_REGION * CELLS_PER_REGION;

/** Which cells of one region hold structure, and the render they belong to. */
export class RegionCells {
  /** Each column's 64-bit mask as two words, low first. */
  private readonly words: Uint32Array;

  constructor(
    readonly version: number,
    encoded: string,
  ) {
    this.words = decodeMasks(encoded);
  }

  /** Whether the cell at `localX`, `localZ` within the region (0 to 7) holds anything in layer `cellY`. */
  has(localX: number, cellY: number, localZ: number): boolean {
    const bit = cellY - LOWEST_LAYER;
    if (bit < 0 || bit >= LAYERS) return false;
    const word = this.words[(localZ * CELLS_PER_REGION + localX) * 2 + (bit >> 5)];
    return ((word >>> (bit & 31)) & 1) === 1;
  }

  /** The highest layer that holds anything, or `undefined` for an empty region. */
  top(): number | undefined {
    let merged = [0, 0];
    for (let column = 0; column < COLUMNS; column++) {
      merged = [merged[0] | this.words[column * 2], merged[1] | this.words[column * 2 + 1]];
    }
    const high = merged[1] !== 0;
    const word = (high ? merged[1] : merged[0]) >>> 0;
    if (word === 0) return undefined;
    return 31 - Math.clz32(word) + (high ? 32 : 0) + LOWEST_LAYER;
  }
}

/** The occupancy of every region of a manifest, keyed by `regionKey`. */
export function regionCells(manifest: MapManifest): Map<string, RegionCells> {
  return new Map(manifest.tiles.map((tile) => [regionKey(tile.x, tile.z), new RegionCells(tile.version, tile.cells)]));
}

export function regionKey(regionX: number, regionZ: number): string {
  return `${regionX},${regionZ}`;
}

/** The region a cell lies in, and the cell's place inside it. */
export function locate(coord: CellCoord): { region: string; localX: number; localZ: number } {
  const regionX = Math.floor(coord[0] / CELLS_PER_REGION);
  const regionZ = Math.floor(coord[2] / CELLS_PER_REGION);
  return { region: regionKey(regionX, regionZ), localX: coord[0] - regionX * CELLS_PER_REGION, localZ: coord[2] - regionZ * CELLS_PER_REGION };
}

/** The block bounds of the rendered regions, or `undefined` when nothing is rendered. */
export function mapBounds(manifest: MapManifest): { minX: number; maxX: number; minZ: number; maxZ: number } | undefined {
  if (manifest.tiles.length === 0) return undefined;
  let [minX, maxX, minZ, maxZ] = [Infinity, -Infinity, Infinity, -Infinity];
  for (const tile of manifest.tiles) {
    minX = Math.min(minX, tile.x);
    maxX = Math.max(maxX, tile.x + 1);
    minZ = Math.min(minZ, tile.z);
    maxZ = Math.max(maxZ, tile.z + 1);
  }
  return { minX: minX * REGION_BLOCKS, maxX: maxX * REGION_BLOCKS, minZ: minZ * REGION_BLOCKS, maxZ: maxZ * REGION_BLOCKS };
}

/** The top of the highest cell that holds anything, in blocks. */
export function mapTop(regions: Iterable<RegionCells>): number {
  let top = 0;
  for (const region of regions) {
    const layer = region.top();
    if (layer !== undefined) top = Math.max(top, (layer + 1) * CELL_BLOCKS);
  }
  return top;
}

function decodeMasks(encoded: string): Uint32Array {
  const words = new Uint32Array(COLUMNS * 2);
  if (!encoded) return words;
  const bytes = Uint8Array.from(atob(encoded), (character) => character.charCodeAt(0));
  const view = new DataView(bytes.buffer);
  const count = Math.min(words.length, Math.floor(bytes.length / 4));
  for (let index = 0; index < count; index++) {
    words[index] = view.getUint32(index * 4, true);
  }
  return words;
}
