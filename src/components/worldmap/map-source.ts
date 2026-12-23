/** One rendered region. `version` is the time the region was drawn, which names its cached copies. */
export interface MapTile {
  x: number;
  z: number;
  /** The top-down image of the region, one pixel per block. */
  file: string;
  /** The surface height of every column as little-endian i16, row by row from the north. Empty for a region drawn before heights existed. */
  heights: string;
  /** Which 64-block cells hold structure: base64 of one 64-bit mask per column of cells. */
  cells: string;
  version: number;
}

/** A banner a player named, at its block. */
export interface MapWaypoint {
  x: number;
  y: number;
  z: number;
  name: string;
  /** The banner's dye colour, such as `light_blue`. */
  color: string;
}

export interface MapManifest {
  packKey: string;
  atlas: string;
  atlasWidth: number;
  atlasHeight: number;
  /** Changes when a render rewrites the block or biome tables. Servers from before it do not send it. */
  tablesVersion?: string;
  /** Whether the dimension has a ceiling, as the Nether does. A camera above it would see only the roof. */
  roofed?: boolean;
  tiles: MapTile[];
  waypoints: MapWaypoint[];
}

/** A cell's place in the grid of 64-block cells: x, y and z. */
export type CellCoord = [number, number, number];

/** Where the viewer gets its manifest and files from. */
export interface MapSource {
  loadManifest(): Promise<MapManifest>;
  /** A file in the map folder. `version` names the cached copy, so a redraw fetches a fresh one. */
  fileUrl(file: string, version?: number | string): string;
  /** One cell's structure bundle: its sections and the border around them, meshed by the viewer. */
  structureCellUrl(cell: CellCoord, version: number): string;
}
