// The block and biome tables the server writes beside each dimension's structure (blocks.json and biomes.json).

/** A bundle names a block state or a biome that the loaded tables do not hold, because the tables were fetched before the render. */
export class StaleTablesError extends Error {}

export type GrassModifier = "none" | "darkForest" | "swamp";

export interface QuadJson {
  corners: number[];
  uvs: number[];
  cell: [number, number];
  /** Texels across the texture in the atlas: 16 for a block texture, 64 for an entity texture. */
  size: number;
  direction: number;
  cullface: number;
  /** Direction index of the shade, or -1 for full brightness. */
  shade: number;
  /** 0 for grass, 1 for foliage, 2 for water, 3 for dry foliage, or -1 for none. */
  tint: number;
  /** The fixed colour the block state carries, in place of a biome tint. */
  colour: [number, number, number] | null;
  ao: boolean;
  /** Whether the face is part of a fluid's surface, which follows the fluid's height. */
  fluid: boolean;
  layer: number;
}

export interface BlockJson {
  name: number;
  air: boolean;
  fluid: number;
  full: number;
  fluidLevel: number;
  /** Whether the collision is a full block, which makes the faces flat against it cube faces. */
  collisionFull: boolean;
  /** Whether it darkens the corners beside it: a full collision, except for transparent blocks. */
  shadeFull: boolean;
  /** 0 for none, or 1 for the same block. */
  skip: number;
  /** Whether it is iron bars or a pane. */
  bars: boolean;
  /** Bit `n` is set when it connects toward the side with direction index `n`. */
  connections: number;
  quads: QuadJson[];
}

export interface BlockTableJson {
  atlasWidth: number;
  atlasHeight: number;
  /** The least light a block takes in the dimension, from 0 to 1. */
  ambientLight: number;
  /** Whether the dimension's sky lights it. Tables written before the flag existed leave it out, and count as lit. */
  skylight?: boolean;
  /** The brightness of each face direction: down, up, north, south, west, east. */
  cardinalLighting: number[];
  names: string[];
  states: BlockJson[];
}

export interface BiomeJson {
  name: string;
  grass: [number, number, number];
  foliage: [number, number, number];
  dryFoliage: [number, number, number];
  water: [number, number, number];
  grassModifier: GrassModifier;
}

/** The shade index of a face drawn at full brightness, one past the six directions. */
export const UNSHADED = 6;

/** A quad as the mesher reads it. Corner values are f32, and texture coordinates are the atlas values the server packs. */
export interface PreparedQuad {
  corners: Float32Array;
  uvs: Uint16Array;
  direction: number;
  cullface: number;
  /** Index into the shade table: a direction, or `UNSHADED`. */
  shade: number;
  tint: number;
  colour: [number, number, number] | null;
  ao: boolean;
  /** Whether the face is part of a fluid's surface, which follows the fluid's height. */
  fluid: boolean;
  layer: number;
  /** Texel coordinates, 0 to 16, two per corner, before the atlas offset. */
  texel: Float32Array;
  /** Which of the eight square symmetries maps the face to its texel coordinates, or -1 when none does. */
  pattern: number;
  /** Top left texel of the quad's texture cell in the atlas. */
  cell: [number, number];
  /** Whether the quad covers its block face exactly, so faces like it can merge into larger rectangles. */
  unit: boolean;
  /** Whether every corner lies in one plane along the quad's normal axis. */
  planar: boolean;
  /** Whether that plane is the boundary of the block the quad faces. */
  onBoundary: boolean;
}

export interface PreparedBlock {
  air: boolean;
  fluid: number;
  full: number;
  fluidLevel: number;
  collisionFull: boolean;
  shadeFull: boolean;
  skip: number;
  bars: boolean;
  connections: number;
  name: number;
  quads: PreparedQuad[];
}

export interface PreparedTable {
  blocks: PreparedBlock[];
  biomes: BiomeJson[];
  atlasWidth: number;
  atlasHeight: number;
  cardinal: number[];
}

export function prepareTable(blocks: BlockTableJson, biomes: BiomeJson[]): PreparedTable {
  return {
    blocks: blocks.states.map((state) => ({
      air: state.air,
      fluid: state.fluid,
      full: state.full,
      fluidLevel: state.fluidLevel,
      collisionFull: state.collisionFull,
      shadeFull: state.shadeFull,
      skip: state.skip,
      bars: state.bars,
      connections: state.connections,
      name: state.name,
      quads: state.quads.map((quad) => ({
        corners: Float32Array.from(quad.corners),
        uvs: encodeUvs(quad.uvs, quad.cell, quad.size, blocks.atlasWidth, blocks.atlasHeight),
        direction: quad.direction,
        cullface: quad.cullface,
        shade: quad.shade < 0 ? UNSHADED : quad.shade,
        tint: quad.tint,
        colour: quad.colour,
        ao: quad.ao,
        fluid: quad.fluid,
        layer: quad.layer,
        texel: Float32Array.from(quad.uvs),
        pattern: symmetryOf(Float32Array.from(quad.corners), Float32Array.from(quad.uvs), quad.direction),
        cell: [quad.cell[0], quad.cell[1]],
        unit: !quad.fluid && coversBlockFace(Float32Array.from(quad.corners), quad.direction),
        planar: isFlat(Float32Array.from(quad.corners), quad.direction),
        onBoundary: isOnBoundary(Float32Array.from(quad.corners), quad.direction),
      })),
    })),
    biomes,
    atlasWidth: blocks.atlasWidth,
    atlasHeight: blocks.atlasHeight,
    cardinal: blocks.cardinalLighting.map((value) => Math.fround(value)),
  };
}

/** The axis and boundary of each face's plane: down, up, north, south, west, east, as the server's `covers_block_face`. */
const PLANE_AXIS = [1, 1, 2, 2, 0, 0];
const PLANE_BOUNDARY = [0, 16, 0, 16, 0, 16];

/** Whether every corner lies in one plane along the face's normal axis. */
function isFlat(corners: Float32Array, direction: number): boolean {
  const axis = PLANE_AXIS[direction];
  return [1, 2, 3].every((corner) => Math.abs(corners[corner * 3 + axis] - corners[axis]) < 1e-3);
}

/** Whether a flat face lies on the boundary of its block that it faces. */
function isOnBoundary(corners: Float32Array, direction: number): boolean {
  return isFlat(corners, direction) && Math.abs(corners[PLANE_AXIS[direction]] - PLANE_BOUNDARY[direction]) < 1e-3;
}

function coversBlockFace(corners: Float32Array, direction: number): boolean {
  const axis = PLANE_AXIS[direction];
  for (let corner = 0; corner < 4; corner++) {
    if (Math.abs(corners[corner * 3 + axis] - PLANE_BOUNDARY[direction]) > 1e-3) {
      return false;
    }
  }
  return [0, 1, 2]
    .filter((other) => other !== axis)
    .every((other) => {
      const values = [0, 1, 2, 3].map((corner) => corners[corner * 3 + other]);
      return Math.abs(Math.min(...values)) < 1e-3 && Math.abs(Math.max(...values) - 16) < 1e-3;
    });
}

/** Atlas coordinates of texel positions, rounded the way the server rounds them to u16. */
function encodeUvs(uvs: number[], cell: [number, number], size: number, width: number, height: number): Uint16Array {
  const encoded = new Uint16Array(8);
  for (let corner = 0; corner < 4; corner++) {
    const u = atlasCoordinate(cell[0], uvs[corner * 2], size, width);
    const v = atlasCoordinate(cell[1], uvs[corner * 2 + 1], size, height);
    encoded[corner * 2] = encodeUnit(u);
    encoded[corner * 2 + 1] = encodeUnit(v);
  }
  return encoded;
}

/** A UV in 0 to 16 units across a texture `texels` wide, starting at `origin` in an atlas `size` across. */
function atlasCoordinate(origin: number, units: number, texels: number, size: number): number {
  const clamped = Math.min(Math.max(Math.fround(units), 0), 16);
  return Math.fround(Math.fround(origin + Math.fround((clamped * texels) / 16)) / Math.fround(size));
}

function encodeUnit(value: number): number {
  return Math.round(Math.fround(Math.min(Math.max(value, 0), 1) * 65535));
}

const SYMMETRIES: ((s: number, t: number) => [number, number])[] = [
  (s, t) => [s, t],
  (s, t) => [1 - s, t],
  (s, t) => [s, 1 - t],
  (s, t) => [1 - s, 1 - t],
  (s, t) => [t, s],
  (s, t) => [1 - t, s],
  (s, t) => [t, 1 - s],
  (s, t) => [1 - t, 1 - s],
];

/**
 * The symmetry that maps a face's corners to its texel coordinates, so a face covering its block can draw any block-local
 * point from the texture without storing per-corner coordinates. Faces with partial texture coordinates have none.
 */
function symmetryOf(corners: Float32Array, texel: Float32Array, direction: number): number {
  const [first, second] = TANGENT_AXES[direction];
  return SYMMETRIES.findIndex((map) =>
    [0, 1, 2, 3].every((corner) => {
      const s = corners[corner * 3 + first] > 8 ? 1 : 0;
      const t = corners[corner * 3 + second] > 8 ? 1 : 0;
      const [u, v] = map(s, t);
      return Math.abs(texel[corner * 2] - 16 * u) < 1e-3 && Math.abs(texel[corner * 2 + 1] - 16 * v) < 1e-3;
    }),
  );
}

const TANGENT_AXES = [
  [0, 2],
  [0, 2],
  [0, 1],
  [0, 1],
  [1, 2],
  [1, 2],
];
