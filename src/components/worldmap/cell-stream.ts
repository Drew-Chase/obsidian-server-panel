import { NearestFilter, NearestMipmapNearestFilter, NoColorSpace, type Scene, type Texture, TextureLoader, Vector2, type Vector3 } from "three";
import type { CellCoord, MapManifest, MapSource } from "./map-source";
import { enterBox, pickLayers } from "./pick";
import { CELL_BLOCKS, locate, type RegionCells, regionCells } from "./region-cells";
import { CellMesher, MESH_VERSION, MesherClosedError, type MeshedCell, workerCount } from "./structure/cell-mesher";
import { type CellMaterials, type CellObject, buildCell, createCellMaterials } from "./structure/cell-scene";
import { applyDimensionLight, applyLightSettings, DEFAULT_LIGHT, type LightSettings } from "./structure/light-shader";
import { type MeshCache, type MeshKey, openMeshCache } from "./structure/mesh-cache";
import { type BiomeJson, type BlockTableJson, StaleTablesError } from "./structure/tables";

/** Cells whose nearest point is closer than this to the camera are loaded, in blocks. */
const LOAD_DISTANCE = 160;
/** Loaded cells farther than LOAD_DISTANCE plus this margin are released. */
const UNLOAD_MARGIN = 96;
const MAX_CONCURRENT_LOADS = 6;
const RETRY_MS = 30_000;
const FETCH_TIMEOUT_MS = 20_000;
const RELOAD_MS = 10_000;
/** How far a click reaches, in blocks. */
const PICK_REACH = 512;

type CellState = "idle" | "queued" | "loading";

interface Cell {
  coord: CellCoord;
  version: number;
  /** Bumped when a result still in flight is out of date, so it is dropped when it arrives. */
  generation: number;
  state: CellState;
  retryAt: number;
  /** The mesh on screen. It stays there until its replacement is ready. */
  object?: CellObject;
  /** The mesh on screen was built from an older version, so a replacement is due. */
  stale: boolean;
  failed: boolean;
}

export interface StreamStats {
  loaded: number;
  loading: number;
  queued: number;
  failed: number;
  busy: number;
  waiting: number;
}

export interface CellStreamOptions {
  scene: Scene;
  instanceId: number;
  /** The camera's position in blocks. Cells are chosen by their distance from it. */
  position: Vector3;
  onProgress(message: string, busy: boolean): void;
  /** The stream needs a fresh manifest: a bundle named ids the loaded tables lack, or tables or the atlas failed to load. */
  onNeedManifest(): void;
}

/**
 * Streams one dimension's cells into the scene around the camera. A mesh stays on screen until its replacement is built, so a
 * refresh, a table swap or a new pack never empties the scene. Only cells that leave the map are removed.
 *
 * The manifest says which cells exist as one bit each, so only the cells near the camera are ever tracked, however large the
 * world is.
 */
export class CellStream {
  private readonly cells = new Map<string, Cell>();
  private regions = new Map<string, RegionCells>();
  private readonly meshCache: MeshCache = openMeshCache();
  private manifest?: MapManifest;
  private atlas?: Texture;
  private atlasKey?: string;
  private atlasPending?: string;
  private materials?: CellMaterials;
  private mesher?: CellMesher;
  private tablesWanted?: string;
  private tablesLoaded?: string;
  private light: LightSettings = DEFAULT_LIGHT;
  private dimensionLight = { ambient: 0, skylight: true };
  private inFlight = 0;
  private reported = "";
  private disposed = false;
  private retryTimer?: number;

  constructor(
    private readonly options: CellStreamOptions,
    private readonly source: MapSource,
    private readonly folder: string,
  ) {
    document.addEventListener("visibilitychange", this.onVisibility);
  }

  /** Takes a manifest: which cells exist, and which tables, atlas and meshes they need now. */
  apply(next: MapManifest): void {
    const packChanged = this.manifest !== undefined && this.manifest.packKey !== next.packKey;
    this.manifest = next;
    this.regions = regionCells(next);
    for (const [key, cell] of this.cells) {
      const version = this.versionOf(cell.coord);
      if (version === undefined) {
        cell.generation++;
        this.release(cell);
        this.cells.delete(key);
      } else if (cell.version !== version || packChanged) {
        cell.version = version;
        cell.generation++;
        cell.stale = cell.object !== undefined;
        cell.retryAt = 0;
        if (cell.state === "loading") cell.state = "idle";
      }
    }
    const tables = tablesKeyOf(next);
    if (this.tablesWanted !== tables) this.loadTables(tables);
    if (this.atlasKey !== next.packKey && this.atlasPending !== next.packKey) this.loadAtlas(next);
    this.pump();
  }

  /** Called every frame: releases cells that left the view, queues cells that entered it, and starts loads. */
  refresh(): void {
    if (!this.manifest) return;
    const now = performance.now();
    this.track();
    for (const [key, cell] of this.cells) {
      const distance = distanceToCell(cell.coord, this.options.position);
      if (cell.object && distance > LOAD_DISTANCE + UNLOAD_MARGIN) {
        this.release(cell);
      } else if (cell.state === "queued" && distance > LOAD_DISTANCE) {
        cell.state = "idle";
      } else if (cell.state === "idle" && distance <= LOAD_DISTANCE && now >= cell.retryAt && (!cell.object || cell.stale)) {
        cell.state = "queued";
      }
      if (!cell.object && cell.state === "idle" && distance > LOAD_DISTANCE + UNLOAD_MARGIN) {
        this.cells.delete(key);
      }
    }
    this.pump();
    this.report("Streaming");
  }

  /** Sets the brightness and the time of day. Nothing is meshed again: the materials read both. */
  setLight(settings: LightSettings): void {
    this.light = settings;
    if (this.materials) applyLightSettings(this.materials.light, settings);
  }

  /** The block of the loaded cells that a ray from `origin` along `direction` hits first, in world blocks. */
  pick(origin: Vector3, direction: Vector3): [number, number, number] | undefined {
    const from: [number, number, number] = [origin.x, origin.y, origin.z];
    const along: [number, number, number] = [direction.x, direction.y, direction.z];
    const crossed: { cell: Cell; enter: number }[] = [];
    for (const cell of this.cells.values()) {
      if (!cell.object) continue;
      const low = cell.coord.map((value) => value * CELL_BLOCKS) as [number, number, number];
      const high = low.map((value) => value + CELL_BLOCKS) as [number, number, number];
      const enter = enterBox(from, along, low, high);
      if (enter < PICK_REACH) crossed.push({ cell, enter });
    }
    crossed.sort((a, b) => a.enter - b.enter);
    let nearest = PICK_REACH;
    let found: [number, number, number] | undefined;
    for (const { cell, enter } of crossed) {
      if (enter > nearest) break;
      const base = cell.coord.map((value) => value * CELL_BLOCKS);
      const local: [number, number, number] = [from[0] - base[0], from[1] - base[1], from[2] - base[2]];
      const hit = pickLayers(cell.object!.layers, local, along, nearest);
      if (!hit) continue;
      nearest = hit.distance;
      found = [hit.block[0] + base[0], hit.block[1] + base[1], hit.block[2] + base[2]];
    }
    return found;
  }

  stats(): StreamStats {
    const activity = this.mesher?.activity() ?? { busy: 0, queued: 0 };
    const stats: StreamStats = { loaded: 0, loading: this.inFlight, queued: 0, failed: 0, busy: activity.busy, waiting: activity.queued };
    for (const cell of this.cells.values()) {
      if (cell.object) stats.loaded++;
      if (cell.state === "queued") stats.queued++;
      if (cell.failed) stats.failed++;
    }
    return stats;
  }

  dispose(): void {
    this.disposed = true;
    window.clearTimeout(this.retryTimer);
    document.removeEventListener("visibilitychange", this.onVisibility);
    for (const cell of this.cells.values()) {
      cell.generation++;
      this.release(cell);
    }
    this.cells.clear();
    this.mesher?.dispose();
    this.meshCache.close();
    this.atlas?.dispose();
    if (this.materials) disposeMaterials(this.materials);
  }

  /** Starts tracking the cells within reach of the camera that hold structure. */
  private track(): void {
    const { x, y, z } = this.options.position;
    const low = (value: number) => Math.floor((value - LOAD_DISTANCE) / CELL_BLOCKS);
    const high = (value: number) => Math.floor((value + LOAD_DISTANCE) / CELL_BLOCKS);
    for (let cx = low(x); cx <= high(x); cx++) {
      for (let cz = low(z); cz <= high(z); cz++) {
        for (let cy = low(y); cy <= high(y); cy++) {
          const coord: CellCoord = [cx, cy, cz];
          const key = coord.join(",");
          if (this.cells.has(key)) continue;
          const version = this.versionOf(coord);
          if (version === undefined || distanceToCell(coord, this.options.position) > LOAD_DISTANCE) continue;
          this.cells.set(key, { coord, version, generation: 0, state: "idle", retryAt: 0, stale: false, failed: false });
        }
      }
    }
  }

  /** The render a cell belongs to, or `undefined` when the map holds nothing there. */
  private versionOf(coord: CellCoord): number | undefined {
    const { region, localX, localZ } = locate(coord);
    const cells = this.regions.get(region);
    return cells?.has(localX, coord[1], localZ) ? cells.version : undefined;
  }

  private readonly onVisibility = (): void => {
    if (document.hidden) {
      this.mesher?.pause();
      return;
    }
    this.mesher?.resume();
    this.pump();
  };

  private pump(): void {
    const manifest = this.manifest;
    const materials = this.materials;
    const mesher = this.mesher;
    if (document.hidden || !manifest || !materials || !mesher) return;
    if (this.tablesLoaded !== tablesKeyOf(manifest) || this.atlasKey !== manifest.packKey) return;
    while (this.inFlight < MAX_CONCURRENT_LOADS) {
      const next = this.nearestQueued();
      if (!next) return;
      next.state = "loading";
      this.inFlight++;
      this.load(next, mesher, materials, manifest.packKey);
    }
  }

  private nearestQueued(): Cell | undefined {
    let best: Cell | undefined;
    let bestDistance = Infinity;
    for (const cell of this.cells.values()) {
      if (cell.state !== "queued") continue;
      const distance = distanceToCell(cell.coord, this.options.position);
      if (distance < bestDistance) {
        best = cell;
        bestDistance = distance;
      }
    }
    return best;
  }

  private load(cell: Cell, mesher: CellMesher, materials: CellMaterials, packKey: string): void {
    const generation = cell.generation;
    const version = cell.version;
    const id = cell.coord.join(",");
    const key = meshKey(this.folder, this.options.instanceId, cell.coord, packKey, version);
    this.meshCache
      .get(key)
      .then((cached) => cached ?? this.fetchMesh(cell, version, mesher, key))
      .then((meshed) => {
        if (this.disposed || cell.generation !== generation) return;
        cell.state = "idle";
        if (distanceToCell(cell.coord, this.options.position) > LOAD_DISTANCE + UNLOAD_MARGIN) return;
        this.attach(cell, meshed, materials);
        cell.failed = false;
        this.report("Streaming");
      })
      .catch((error: unknown) => {
        if (this.disposed || cell.generation !== generation) return;
        cell.state = "idle";
        if (error instanceof MesherClosedError) {
          cell.retryAt = 0;
          return;
        }
        cell.retryAt = performance.now() + RETRY_MS;
        cell.failed = true;
        if (error instanceof StaleTablesError) this.options.onNeedManifest();
        console.error(`could not load cell ${id}`, error);
      })
      .finally(() => {
        this.inFlight--;
      });
  }

  private fetchMesh(cell: Cell, version: number, mesher: CellMesher, key: MeshKey): Promise<MeshedCell> {
    return fetch(this.source.structureCellUrl(cell.coord, version), { signal: AbortSignal.timeout(FETCH_TIMEOUT_MS) })
      .then((response) => {
        if (!response.ok) {
          throw new Error(`cell ${cell.coord.join(",")} failed with ${response.status}`);
        }
        return response.arrayBuffer();
      })
      .then((bundle) => mesher.mesh(bundle))
      .then((meshed) => {
        this.meshCache.put(key, meshed);
        return meshed;
      });
  }

  /** Swaps the mesh in one step: the new object is added before the old one is removed, within the same task. */
  private attach(cell: Cell, meshed: MeshedCell, materials: CellMaterials): void {
    const previous = cell.object;
    const object = buildCell(meshed.cell, meshed.layers, materials);
    this.options.scene.add(object.group);
    cell.object = object;
    cell.stale = false;
    if (previous) {
      this.options.scene.remove(previous.group);
      previous.dispose();
    }
  }

  private release(cell: Cell): void {
    if (cell.object) {
      this.options.scene.remove(cell.object.group);
      cell.object.dispose();
      cell.object = undefined;
    }
    cell.stale = false;
  }

  /** Builds a mesher from the tables of one version. Cells mesh only once the tables match the manifest's version. */
  private loadTables(key: string): void {
    this.tablesWanted = key;
    Promise.all([
      fetchJson<BlockTableJson>(this.source.fileUrl(`${this.folder}/structure/blocks.json`, key)),
      fetchJson<BiomeJson[]>(this.source.fileUrl(`${this.folder}/structure/biomes.json`, key)),
    ])
      .then(([blocks, biomes]) => {
        if (this.disposed || this.tablesWanted !== key) return;
        this.mesher?.dispose();
        this.dimensionLight = { ambient: blocks.ambientLight, skylight: blocks.skylight ?? true };
        this.lightMaterials();
        this.mesher = new CellMesher(blocks, biomes, workerCount());
        if (document.hidden) this.mesher.pause();
        this.tablesLoaded = key;
        this.pump();
      })
      .catch((error: unknown) => {
        if (this.disposed) return;
        if (this.tablesWanted === key) this.tablesWanted = undefined;
        this.options.onProgress(`Could not load the map: ${String(error)}`, false);
        this.scheduleReload();
      });
  }

  /** The atlas is shown only once it has loaded, so no cell draws with a texture that is still empty. */
  private loadAtlas(next: MapManifest): void {
    const key = next.packKey;
    const width = next.atlasWidth;
    const height = next.atlasHeight;
    this.atlasPending = key;
    const texture = new TextureLoader().load(this.source.fileUrl(next.atlas, key), () => {
      if (this.disposed || this.atlasPending !== key) {
        texture.dispose();
        return;
      }
      this.atlasPending = undefined;
      this.atlasKey = key;
      const previous = this.atlas;
      this.atlas = texture;
      if (this.materials) {
        bindAtlas(this.materials, texture, width, height);
      } else {
        this.materials = createCellMaterials(texture, width, height);
        this.lightMaterials();
      }
      previous?.dispose();
      this.pump();
    }, undefined, () => {
      texture.dispose();
      if (this.disposed || this.atlasPending !== key) return;
      this.atlasPending = undefined;
      this.scheduleReload();
    });
    texture.colorSpace = NoColorSpace;
    texture.magFilter = NearestFilter;
    texture.minFilter = NearestMipmapNearestFilter;
    texture.generateMipmaps = true;
    texture.flipY = false;
  }

  private lightMaterials(): void {
    if (!this.materials) return;
    applyLightSettings(this.materials.light, this.light);
    applyDimensionLight(this.materials.light, this.dimensionLight.ambient, this.dimensionLight.skylight);
  }

  /** Asks for the manifest again after a moment, so a failed table or atlas load is tried once more. */
  private scheduleReload(): void {
    if (this.disposed || this.retryTimer !== undefined) return;
    this.retryTimer = window.setTimeout(() => {
      this.retryTimer = undefined;
      if (!this.disposed) this.options.onNeedManifest();
    }, RELOAD_MS);
  }

  private report(message: string): void {
    const busy = this.inFlight > 0;
    const key = `${message}:${busy}`;
    if (this.disposed || key === this.reported) return;
    this.reported = key;
    this.options.onProgress(message, busy);
  }
}

/** Distance in blocks from `point` to the nearest face of a cell, or zero when the point is inside it. */
function distanceToCell(coord: CellCoord, point: Vector3): number {
  const gap = (value: number, low: number) => Math.max(low - value, 0, value - (low + CELL_BLOCKS));
  return Math.hypot(gap(point.x, coord[0] * CELL_BLOCKS), gap(point.y, coord[1] * CELL_BLOCKS), gap(point.z, coord[2] * CELL_BLOCKS));
}

/** Block and biome tables change with every render that adds a state or a biome, not only with the pack, so both name them. */
function tablesKeyOf(manifest: MapManifest): string {
  return `${manifest.packKey}.${manifest.tablesVersion ?? "0"}`;
}

function meshKey(folder: string, instanceId: number, coord: CellCoord, packKey: string, version: number): MeshKey {
  return {
    cell: [instanceId, folder, coord.join(",")].join("|"),
    variant: [packKey, MESH_VERSION, version].join("|"),
  };
}

function bindAtlas(materials: CellMaterials, texture: Texture, width: number, height: number): void {
  for (const material of materials.instanced) {
    material.uniforms.uAtlas.value = texture;
    material.uniforms.uAtlasSize.value = new Vector2(width, height);
  }
  for (const material of materials.explicit) {
    material.uniforms.uAtlas.value = texture;
  }
}

function disposeMaterials(materials: CellMaterials): void {
  for (const material of [...materials.instanced, ...materials.explicit]) {
    material.dispose();
  }
}

async function fetchJson<T>(url: string): Promise<T> {
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`${url} failed with ${response.status}`);
  }
  return (await response.json()) as T;
}
