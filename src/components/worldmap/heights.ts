import type { MapManifest, MapSource, MapTile } from "./map-source";
import { REGION_BLOCKS, regionKey } from "./region-cells";

/** What a column holds when nothing is rendered there. */
const MISSING = -32768;
/** Height maps kept in memory. Each is half a megabyte. */
const KEPT = 24;

/**
 * The surface heights of a dimension, read a region at a time from the files the render writes. A height is the top of the
 * surface block, water included, so it is where something standing on the surface has its feet.
 */
export class HeightMaps {
  private tiles = new Map<string, MapTile>();
  private readonly loaded = new Map<string, { version: number; heights: Promise<Int16Array | undefined> }>();

  constructor(private readonly source: MapSource) {}

  /** Takes the regions of a manifest. A region drawn again is read again. */
  apply(manifest: MapManifest): void {
    this.tiles = new Map(manifest.tiles.map((tile) => [regionKey(tile.x, tile.z), tile]));
  }

  /** The surface height at a block column, or `undefined` where none is rendered. */
  async at(x: number, z: number): Promise<number | undefined> {
    const regionX = Math.floor(x / REGION_BLOCKS);
    const regionZ = Math.floor(z / REGION_BLOCKS);
    const heights = await this.region(regionKey(regionX, regionZ));
    if (!heights) return undefined;
    const column = (Math.floor(z) - regionZ * REGION_BLOCKS) * REGION_BLOCKS + (Math.floor(x) - regionX * REGION_BLOCKS);
    const height = heights[column];
    return height === undefined || height === MISSING ? undefined : height;
  }

  private region(key: string): Promise<Int16Array | undefined> {
    const tile = this.tiles.get(key);
    if (!tile || !tile.heights) return Promise.resolve(undefined);
    const known = this.loaded.get(key);
    if (known && known.version === tile.version) {
      this.loaded.delete(key);
      this.loaded.set(key, known);
      return known.heights;
    }
    const heights = fetch(this.source.fileUrl(tile.heights, tile.version))
      .then((response) => (response.ok ? response.arrayBuffer() : undefined))
      .then((buffer) => (buffer && buffer.byteLength === REGION_BLOCKS * REGION_BLOCKS * 2 ? littleEndian(buffer) : undefined))
      .catch(() => undefined);
    this.loaded.set(key, { version: tile.version, heights });
    void heights.then((result) => {
      if (!result && this.loaded.get(key)?.heights === heights) this.loaded.delete(key);
    });
    while (this.loaded.size > KEPT) {
      this.loaded.delete(this.loaded.keys().next().value as string);
    }
    return heights;
  }
}

function littleEndian(buffer: ArrayBuffer): Int16Array {
  const view = new DataView(buffer);
  const heights = new Int16Array(buffer.byteLength / 2);
  for (let index = 0; index < heights.length; index++) {
    heights[index] = view.getInt16(index * 2, true);
  }
  return heights;
}
