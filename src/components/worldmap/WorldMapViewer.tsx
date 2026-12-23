import { useEffect, useRef, useState } from "react";
import { Color, PerspectiveCamera, Scene, Vector3, WebGLRenderer } from "three";
import type { LivePlayer } from "../../api/worldmap";
import { CellStream, type StreamStats } from "./cell-stream";
import { easeFactor, wrapRadians } from "./ease";
import { applyFocus, type FocusState, newFocusState } from "./follow-camera";
import { HeightMaps } from "./heights";
import { FreeFlyCamera } from "./free-fly-camera";
import type { MapFocus } from "./map-focus";
import { dimensionMemory, rememberDimension } from "./map-memory";
import type { MapManifest, MapSource, MapWaypoint } from "./map-source";
import { PlaceMarkers } from "./place-markers";
import type { MapStats } from "./map-stats";
import { PlayerMarkers } from "./player-markers";
import type { PlayerTrack } from "./player-track";
import type { LightSettings } from "./structure/light-shader";
import { mapBounds, mapTop, regionCells } from "./region-cells";
import type { ViewPlace } from "./use-viewer-heartbeat";
import type { MapPlace, MapPoint } from "./waypoints";

/** How often the camera's place is reported while it moves, in seconds. */
const REMEMBER_EVERY = 0.25;
/** How often the statistics are published, in seconds. */
const STATS_EVERY = 0.5;
const DEFAULT_PITCH = -0.45;
const LOOK_DOWN_HEIGHT = 40;
/** How high the eyes are above the ground the camera is put on. */
const EYE_HEIGHT = 1.62;
/** A press that moves less than this many pixels is a click, which picks the block under it. */
const CLICK_SLOP = 4;
/** Going to a place stops this far south of it and this far above, looking at it. */
const PLACE_BACK = 9;
const PLACE_UP = 4;
const PLACE_RATE = 3;
const PLACE_SETTLED = 0.05;
/** What shows where no terrain is drawn: the day and night sky, and the fog of the dimensions without one. */
const BACKDROPS = { day: 0x9ec9f5, night: 0x0b1226, nether: 0x2b0a08, end: 0x0d0a14 };
const NO_CELLS: StreamStats = { loaded: 0, loading: 0, queued: 0, failed: 0, busy: 0, waiting: 0 };
/** A manifest that failed to load is asked for again after this long. */
const MANIFEST_RETRY_MS = 10_000;

interface Progress {
  message: string;
  /** Cells are being fetched right now. */
  busy: boolean;
}

export interface WorldMapViewerProps {
  source: MapSource;
  instanceId: number;
  folder: string;
  dimensionId: string;
  /** Changes when the map changes. The viewer fetches the manifest again and streams only the cells that changed. */
  revision: number;
  /** Every online player. The viewer draws the ones in its dimension, and keeps the others to follow them across dimensions. */
  players: readonly LivePlayer[];
  /** The players' recent places, shared with the top-down view so both draw them the same way. */
  track: PlayerTrack;
  skinBase: string;
  focus: MapFocus | null;
  stats: MapStats;
  light: LightSettings;
  waypoints: readonly MapWaypoint[];
  /** The block the last click picked. */
  pin: MapPoint | null;
  /** A place to fly to, such as a chosen waypoint. */
  place: MapPlace | null;
  /** Whether the view starts standing on the surface at the remembered column, as it does when it opens from the top-down view. */
  startOnGround: boolean;
  onPick: (point: MapPoint) => void;
  onPlace: (place: ViewPlace) => void;
  /** The keys or the mouse moved the camera by hand, so a followed player is let go. */
  onInput: () => void;
}

/** What the 3D view keeps for its whole life: the renderer's scene, the camera, the flying and the markers. */
interface View {
  scene: Scene;
  camera: PerspectiveCamera;
  fly: FreeFlyCamera;
  markers: PlayerMarkers;
  places: PlaceMarkers;
  viewport: { height: number };
}

/** Where the camera is flying to, until it arrives or the keys or the mouse take over. */
interface Flight {
  position: Vector3;
  yaw: number;
  pitch: number;
}

/** The dimension being streamed. The camera stays put across dimensions, and the cells belong to the session. */
interface Session {
  folder: string;
  stream: CellStream;
  placed: boolean;
  lastPlace: string;
}

/** A free-fly 3D view of the cells, streamed in around the camera. Each cell is meshed in a worker from its structure. */
export function WorldMapViewer({
  source,
  instanceId,
  folder,
  dimensionId,
  revision,
  players,
  track,
  skinBase,
  focus,
  stats,
  light,
  waypoints,
  pin,
  place,
  startOnGround,
  onPick,
  onPlace,
  onInput,
}: WorldMapViewerProps) {
  const pickRef = useRef(onPick);
  pickRef.current = onPick;
  const groundRef = useRef(startOnGround);
  const flight = useRef<Flight | null>(null);
  const appliedPlace = useRef(place?.nonce ?? -1);
  const coords = useRef<HTMLSpanElement>(null);
  const [captured, setCaptured] = useState(false);
  const lightRef = useRef(light);
  lightRef.current = light;
  const rendererRef = useRef<WebGLRenderer | null>(null);
  const playersRef = useRef(players);
  playersRef.current = players;
  const dimensionRef = useRef(dimensionId);
  dimensionRef.current = dimensionId;
  const focusRef = useRef(focus);
  focusRef.current = focus;
  const placeRef = useRef(onPlace);
  placeRef.current = onPlace;
  const inputRef = useRef(onInput);
  inputRef.current = onInput;
  const instanceRef = useRef(instanceId);
  instanceRef.current = instanceId;
  const focusState = useRef<FocusState>(newFocusState());
  const viewRef = useRef<View | null>(null);
  const sessionRef = useRef<Session | null>(null);
  const reloadRef = useRef<(() => void) | null>(null);
  const revisionRef = useRef(revision);
  const containerRef = useRef<HTMLDivElement>(null);
  const [progress, setProgress] = useState<Progress>({ message: "Loading the map", busy: true });

  useEffect(() => {
    viewRef.current?.markers.update(playersIn(players, dimensionId));
  }, [players, dimensionId]);

  useEffect(() => {
    viewRef.current?.markers.hide(focus?.follow === "head" ? focus.name : null);
  }, [focus]);

  useEffect(() => {
    viewRef.current?.places.setWaypoints(waypoints);
  }, [waypoints]);

  useEffect(() => {
    viewRef.current?.places.setPin(pin);
  }, [pin]);

  useEffect(() => {
    if (!place || place.nonce === appliedPlace.current) return;
    appliedPlace.current = place.nonce;
    const y = place.y ?? viewRef.current?.fly.position.y ?? 0;
    flight.current = {
      position: new Vector3(place.x + 0.5, y + PLACE_UP, place.z + 0.5 + PLACE_BACK),
      yaw: 0,
      pitch: Math.atan2(1 - PLACE_UP, PLACE_BACK),
    };
  }, [place]);

  useEffect(() => {
    sessionRef.current?.stream.setLight(light);
    rendererRef.current?.setClearColor(backdrop(dimensionId, light));
  }, [light, dimensionId]);

  useEffect(() => {
    if (revisionRef.current === revision) {
      return;
    }
    revisionRef.current = revision;
    reloadRef.current?.();
  }, [revision]);

  const remember = (session: Session) => {
    const view = viewRef.current;
    // Until the camera is placed it sits at its default, which must not replace the remembered place.
    if (!view || !session.placed) {
      return;
    }
    const { x, y, z } = view.fly.position;
    const { yaw, pitch } = view.fly;
    const place = [x, y, z, yaw, pitch].join(",");
    if (place === session.lastPlace) {
      return;
    }
    session.lastPlace = place;
    placeRef.current({ x, y, z });
    rememberDimension(instanceRef.current, session.folder, { x, y, z, yaw, pitch });
  };

  useEffect(() => {
    const container = containerRef.current;
    if (!container) {
      return undefined;
    }
    let disposed = false;
    let raf = 0;
    let last = performance.now();
    let sinceRemembered = 0;
    let frames = 0;
    let windowMs = 0;
    let scriptMs = 0;
    let sinceStats = 0;

    const renderer = new WebGLRenderer({ antialias: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.setClearColor(backdrop(dimensionRef.current, lightRef.current));
    rendererRef.current = renderer;
    renderer.domElement.style.display = "block";
    container.appendChild(renderer.domElement);
    const scene = new Scene();
    const camera = new PerspectiveCamera(70, 1, 0.5, 4000);
    const fly = new FreeFlyCamera();
    const detachInput = fly.attach(renderer.domElement, {
      onInput: () => {
        focusState.current.gliding = false;
        flight.current = null;
        inputRef.current();
      },
      onCapture: setCaptured,
    });
    const places = new PlaceMarkers();
    scene.add(places.group);
    const press = { x: 0, y: 0, down: false };
    const onPress = (event: PointerEvent) => {
      if (event.button !== 0) return;
      press.x = event.clientX;
      press.y = event.clientY;
      press.down = true;
    };
    const onRelease = (event: PointerEvent) => {
      if (event.button !== 0 || !press.down) return;
      press.down = false;
      if (Math.hypot(event.clientX - press.x, event.clientY - press.y) >= CLICK_SLOP) return;
      const rect = renderer.domElement.getBoundingClientRect();
      const pointer = fly.holdsPointer()
        ? { x: 0, y: 0 }
        : { x: ((event.clientX - rect.left) / rect.width) * 2 - 1, y: 1 - ((event.clientY - rect.top) / rect.height) * 2 };
      const direction = new Vector3(pointer.x, pointer.y, 0.5).unproject(camera).sub(camera.position).normalize();
      const block = sessionRef.current?.stream.pick(camera.position, direction);
      if (block) pickRef.current({ x: block[0], y: block[1], z: block[2] });
    };
    renderer.domElement.addEventListener("pointerdown", onPress);
    renderer.domElement.addEventListener("pointerup", onRelease);
    const markers = new PlayerMarkers(skinBase);
    scene.add(markers.group);
    markers.update(playersIn(playersRef.current, dimensionRef.current));
    const viewport = { height: 1 };
    viewRef.current = { scene, camera, fly, markers, places, viewport };
    stats.set({ gpu: gpuName(renderer) });

    const resize = () => {
      const width = Math.max(1, container.clientWidth);
      const height = Math.max(1, container.clientHeight);
      viewport.height = height;
      renderer.setSize(width, height);
      camera.aspect = width / height;
      camera.updateProjectionMatrix();
    };
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(container);

    const publishStats = () => {
      const streamed = sessionRef.current?.stream.stats() ?? NO_CELLS;
      stats.set({
        fps: (frames * 1000) / Math.max(windowMs, 1),
        frameMs: windowMs / Math.max(frames, 1),
        scriptMs: scriptMs / Math.max(frames, 1),
        drawCalls: renderer.info.render.calls,
        triangles: renderer.info.render.triangles,
        textures: renderer.info.memory.textures,
        geometries: renderer.info.memory.geometries,
        heapMb: heapMegabytes(),
        cellsLoaded: streamed.loaded,
        cellsQueued: streamed.queued,
        cellsLoading: streamed.loading,
        cellsFailed: streamed.failed,
        workersBusy: streamed.busy,
        workersQueued: streamed.waiting,
      });
      frames = 0;
      windowMs = 0;
      scriptMs = 0;
      sinceStats = 0;
    };

    const tick = (now: number) => {
      if (disposed) {
        return;
      }
      const started = performance.now();
      const real = Math.max(0, now - last);
      const seconds = Math.min(real / 1000, 0.1);
      last = now;
      const session = sessionRef.current;
      if (session?.placed) {
        const current = focusRef.current;
        applyFocus(fly, current, current ? track.pose(current.name, now) : undefined, focusState.current, dimensionRef.current, seconds);
      }
      if (flight.current && follow(fly, flight.current, seconds)) {
        flight.current = null;
      }
      fly.update(seconds, camera);
      showCoords(coords.current, fly.position);
      session?.stream.refresh();
      if (session?.placed) {
        sinceRemembered += seconds;
        if (sinceRemembered >= REMEMBER_EVERY) {
          sinceRemembered = 0;
          remember(session);
        }
      }
      markers.frame(camera, viewport.height, (name) => track.pose(name, now), seconds);
      places.frame(camera, viewport.height);
      renderer.render(scene, camera);
      frames++;
      windowMs += real;
      scriptMs += performance.now() - started;
      sinceStats += seconds;
      if (sinceStats >= STATS_EVERY) {
        publishStats();
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);

    return () => {
      disposed = true;
      cancelAnimationFrame(raf);
      observer.disconnect();
      detachInput();
      renderer.domElement.removeEventListener("pointerdown", onPress);
      renderer.domElement.removeEventListener("pointerup", onRelease);
      places.dispose();
      const session = sessionRef.current;
      if (session) {
        remember(session);
      }
      viewRef.current = null;
      rendererRef.current = null;
      markers.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    };
  }, [skinBase, track, stats]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) {
      return undefined;
    }
    let disposed = false;
    const stream = new CellStream(
      {
        scene: view.scene,
        instanceId,
        position: view.fly.position,
        onProgress: (message, busy) => setProgress({ message, busy }),
        onNeedManifest: () => reloadRef.current?.(),
      },
      source,
      folder,
    );
    stream.setLight(lightRef.current);
    const session: Session = { folder, stream, placed: false, lastPlace: "" };
    sessionRef.current = session;

    const heights = new HeightMaps(source);
    const placeFirst = (manifest: MapManifest) => {
      const remembered = dimensionMemory(instanceId, folder);
      if (remembered.x !== undefined && remembered.z !== undefined) {
        view.fly.position.set(remembered.x, remembered.y ?? heightAboveTop(manifest), remembered.z);
        view.fly.yaw = remembered.yaw ?? 0;
        view.fly.pitch = remembered.pitch ?? DEFAULT_PITCH;
      } else {
        placeLookingDown(view.fly, manifest);
      }
      const underRoof = manifest.roofed === true && remembered.y === undefined;
      if (!groundRef.current && !underRoof) {
        return;
      }
      groundRef.current = false;
      const { x, z } = view.fly.position;
      view.fly.pitch = 0;
      void heights.at(x, z).then((surface) => {
        const moved = view.fly.position.x !== x || view.fly.position.z !== z;
        if (disposed || surface === undefined || moved) {
          return;
        }
        view.fly.position.y = surface + EYE_HEIGHT;
      });
    };

    let request = 0;
    let retry: number | undefined;
    const loadManifest = () => {
      window.clearTimeout(retry);
      request += 1;
      const current = request;
      source
        .loadManifest()
        .then((loaded) => {
          if (disposed || current !== request) {
            return;
          }
          stream.apply(loaded);
          heights.apply(loaded);
          if (!session.placed) {
            placeFirst(loaded);
            session.placed = true;
          }
        })
        .catch((error: unknown) => {
          if (disposed || current !== request) {
            return;
          }
          setProgress({ message: `Could not load the map: ${String(error)}`, busy: false });
          retry = window.setTimeout(loadManifest, MANIFEST_RETRY_MS);
        });
    };
    reloadRef.current = loadManifest;
    loadManifest();

    return () => {
      disposed = true;
      window.clearTimeout(retry);
      reloadRef.current = null;
      remember(session);
      sessionRef.current = null;
      stream.dispose();
    };
  }, [source, folder, instanceId]);

  const streaming = progress.message === "Streaming";
  return (
    <div className="absolute inset-0 overflow-hidden bg-black">
      <div ref={containerRef} className="absolute inset-0" />
      {captured && (
        <span aria-hidden className="pointer-events-none absolute top-1/2 left-1/2 size-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white/90 ring-1 ring-black/60" />
      )}
      <div className="pointer-events-none absolute top-3 right-3 flex flex-col items-end gap-2 font-mono text-[11px] text-ink-2">
        {!streaming && (
          <div className="flex items-center gap-2 rounded-control border border-line bg-canvas/80 px-2.5 py-1.5 shadow-lift backdrop-blur-md">
            {progress.busy && <span className="size-1.5 animate-pulse rounded-full bg-accent" />}
            {progress.message}
          </div>
        )}
        <span ref={coords} className="rounded-control border border-line bg-canvas/80 px-2.5 py-1.5 shadow-lift backdrop-blur-md" />
      </div>
      <div className="pointer-events-none absolute bottom-3 left-3 flex max-w-[calc(100%-1.5rem)] flex-wrap items-center gap-x-3 gap-y-1 rounded-control border border-line bg-canvas/80 px-2.5 py-1.5 text-[11px] text-ink-2 shadow-lift backdrop-blur-md">
        <Hint keys={["Right-drag"]} label="look" />
        <Hint keys={["Double-click"]} label="lock" />
        <Hint keys={["Esc", "Left Alt"]} label="unlock" />
        <Hint keys={["W", "A", "S", "D"]} label="fly" />
        <Hint keys={["Space", "Shift"]} label="up, down" />
        <Hint keys={["Ctrl"]} label="faster" />
        <Hint keys={["Wheel"]} label="speed" />
        <Hint keys={["Click"]} label="coordinates" />
      </div>
    </div>
  );
}

function Hint({ keys, label }: { keys: string[]; label: string }) {
  return (
    <span className="flex items-center gap-1">
      {keys.map((key) => (
        <kbd key={key} className="rounded border border-line-strong bg-input px-1 font-mono text-[10px] text-ink-1">
          {key}
        </kbd>
      ))}
      <span className="text-ink-3">{label}</span>
    </span>
  );
}

/** Moves the camera a step toward where it is flying. Returns whether it has arrived. */
function follow(fly: FreeFlyCamera, goal: Flight, seconds: number): boolean {
  const factor = easeFactor(PLACE_RATE, seconds);
  fly.velocity.set(0, 0, 0);
  fly.position.lerp(goal.position, factor);
  fly.yaw += wrapRadians(goal.yaw - fly.yaw) * factor;
  fly.pitch += (goal.pitch - fly.pitch) * factor;
  return fly.position.distanceTo(goal.position) < PLACE_SETTLED;
}

function showCoords(element: HTMLSpanElement | null, position: Vector3): void {
  if (!element) return;
  const text = `X ${Math.floor(position.x)}  Y ${Math.floor(position.y)}  Z ${Math.floor(position.z)}`;
  if (element.textContent !== text) element.textContent = text;
}

function backdrop(dimensionId: string, light: LightSettings): Color {
  if (dimensionId === "minecraft:the_nether") return new Color(BACKDROPS.nether);
  if (dimensionId === "minecraft:the_end") return new Color(BACKDROPS.end);
  return new Color(light.night ? BACKDROPS.night : BACKDROPS.day);
}

function playersIn(players: readonly LivePlayer[], dimensionId: string): LivePlayer[] {
  return players.filter((player) => player.dimension === dimensionId);
}

/** Looks down on the whole map from above its middle, for a dimension that has no remembered camera yet. */
function placeLookingDown(fly: FreeFlyCamera, manifest: MapManifest): void {
  const bounds = mapBounds(manifest);
  if (!bounds) {
    return;
  }
  fly.position.set((bounds.minX + bounds.maxX) / 2, heightAboveTop(manifest), (bounds.minZ + bounds.maxZ) / 2 + 80);
  fly.yaw = 0;
  fly.pitch = DEFAULT_PITCH;
}

/** The height that looks over the top of the map: the highest cell, and a margin above it. */
function heightAboveTop(manifest: MapManifest): number {
  return mapTop(regionCells(manifest).values()) + LOOK_DOWN_HEIGHT;
}

function gpuName(renderer: WebGLRenderer): string {
  const gl = renderer.getContext();
  const info = gl.getExtension("WEBGL_debug_renderer_info");
  return info ? String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL)) : "hidden by the browser";
}

function heapMegabytes(): number | null {
  const memory = (performance as Performance & { memory?: { usedJSHeapSize: number } }).memory;
  return memory ? memory.usedJSHeapSize / 1048576 : null;
}
