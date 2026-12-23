import { cn } from "@heroui/react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  dimensionLabel,
  renderSummary,
  useWorldMapManifest,
  useWorldMapPlayers,
  useWorldMapStatus,
  worldMapSkinBase,
  worldMapSource,
  type LivePlayer,
  type WorldMapStatus,
} from "../../api/worldmap";
import { EmptyState } from "../ui/EmptyState";
import { useFullscreen } from "../ui/useFullscreen";
import type { FollowMode, MapFocus } from "./map-focus";
import { mapMemory, rememberView, type MapView } from "./map-memory";
import type { MapWaypoint } from "./map-source";
import { PinReadout } from "./PinReadout";
import type { MapPlace, MapPoint } from "./waypoints";
import { WaypointsPanel } from "./WaypointsPanel";
import { MapStats } from "./map-stats";
import { MapStatsCard } from "./MapStatsCard";
import { DimensionsPanel } from "./DimensionsPanel";
import { LightingPanel } from "./LightingPanel";
import { DEFAULT_LIGHT, type LightSettings } from "./structure/light-shader";
import { followTargetFolder } from "./dimension-follow";
import { MapToolbarGroup } from "./MapToolbar";
import { MapToolbarButton } from "./MapToolbarButton";
import { PlayerTrack } from "./player-track";
import { type Following, PlayersPanel } from "./PlayersPanel";
import { TileView } from "./TileView";
import { useViewerHeartbeat } from "./use-viewer-heartbeat";
import { WorldMapViewer } from "./WorldMapViewer";

const NO_PLAYERS: readonly LivePlayer[] = [];
const NO_WAYPOINTS: readonly MapWaypoint[] = [];

/** The built-in map: the top-down tiles or the free-fly 3D view, a dimension picker, the render status and the players. */
export function WorldMapPanel({ instanceId, canViewPlayers }: { instanceId: number; canViewPlayers: boolean }) {
  const status = useWorldMapStatus(instanceId);
  const live = useWorldMapPlayers(instanceId, canViewPlayers);
  const players = live.data?.players ?? NO_PLAYERS;
  const [track] = useState(() => new PlayerTrack());
  useEffect(() => {
    track.record(players, performance.now());
  }, [players, track]);
  const [picked, setPicked] = useState<string | null>(() => mapMemory(instanceId).folder ?? null);
  const [view, setViewState] = useState<MapView>(() => mapMemory(instanceId).view ?? "top");
  const [request, setRequest] = useState<{ name: string; nonce: number; zoom: boolean } | null>(null);
  const [following, setFollowing] = useState<Following | null>(null);
  const [playersOpen, setPlayersOpen] = useState(false);
  const [statsOpen, setStatsOpen] = useState(false);
  const [dimensionsOpen, setDimensionsOpen] = useState(false);
  const [lightingOpen, setLightingOpen] = useState(false);
  const [waypointsOpen, setWaypointsOpen] = useState(false);
  const [pin, setPin] = useState<(MapPoint & { folder: string }) | null>(null);
  const [place, setPlace] = useState<MapPlace | null>(null);
  /** Whether the 3D view opens standing on the ground: when it opens from the top-down view, not when the page loads. */
  const [startOnGround, setStartOnGround] = useState(false);
  const [light, setLightState] = useState<LightSettings>(() => mapMemory(instanceId).light ?? DEFAULT_LIGHT);
  const nonce = useRef(0);
  const frame = useRef<HTMLDivElement>(null);
  const stats = useMemo(() => new MapStats(), []);
  const fullscreen = useFullscreen(frame);
  const attachFrame = useCallback((node: HTMLDivElement | null) => {
    frame.current = node;
    return keepWheelInside(node);
  }, []);

  const dimensions = status.data?.dimensions.filter((dimension) => dimension.regions > 0) ?? [];
  const dimension = dimensions.find((entry) => entry.folder === picked) ?? dimensions[0];
  const manifest = useWorldMapManifest(instanceId, dimension?.folder ?? "", status.data?.revision ?? 0);
  const waypoints = manifest.data?.waypoints ?? NO_WAYPOINTS;
  const reportView = useViewerHeartbeat(instanceId, {
    folder: dimension?.folder ?? "",
    mode: view,
    follow: following?.name ?? null,
  });
  const focus = useMemo<MapFocus | null>(
    () =>
      request
        ? {
            name: request.name,
            nonce: request.nonce,
            follow: following && following.name === request.name ? following.mode : null,
            zoom: request.zoom,
          }
        : null,
    [request, following],
  );

  const followedFolder = followTargetFolder(following?.name, players, status.data?.dimensions ?? []);
  useEffect(() => {
    if (followedFolder === undefined || followedFolder === picked) return;
    showDimension(followedFolder);
    setRequest((current) => (current ? { ...current, zoom: false } : current));
  }, [followedFolder, picked]);

  if (status.isPending) return <p className="text-sm text-ink-3">Loading world map…</p>;
  if (status.isError) return <p className="text-sm text-rose">{status.error.message}</p>;
  if (!dimension) {
    return (
      <EmptyState
        icon="lucide:map"
        title={status.data.rendering ? (status.data.progress ?? "Rendering the first map") : "Nothing rendered yet"}
        description={
          status.data.rendering
            ? "The map appears here as soon as the first regions are done, and grows while the rest render."
            : "The map renders from the world files. Turn updates on in Settings, or render now."
        }
      />
    );
  }

  const showDimension = (folder: string) => {
    setPicked(folder);
    rememberView(instanceId, { folder });
  };
  const chooseDimension = (folder: string) => {
    setFollowing(null);
    showDimension(folder);
  };
  const chooseLight = (next: LightSettings) => {
    setLightState(next);
    rememberView(instanceId, { light: next });
  };
  const hasSky = dimension.id !== "minecraft:the_nether" && dimension.id !== "minecraft:the_end";
  const chooseView = (next: MapView) => {
    if (next === view) return;
    setStartOnGround(next === "free");
    setViewState(next);
    rememberView(instanceId, { view: next });
  };
  const chooseWaypoint = (waypoint: MapWaypoint) => {
    setFollowing(null);
    nonce.current += 1;
    setPlace({ x: waypoint.x, y: waypoint.y, z: waypoint.z, nonce: nonce.current });
  };
  const pick = (point: MapPoint) => setPin({ ...point, folder: dimension.folder });
  const shownPin = pin?.folder === dimension.folder ? pin : null;
  const focusPlayer = (player: LivePlayer) => {
    const home = dimensions.find((entry) => entry.id === player.dimension);
    if (home && home.folder !== dimension.folder) showDimension(home.folder);
    nonce.current += 1;
    setRequest({ name: player.name, nonce: nonce.current, zoom: true });
  };
  const followPlayer = (player: LivePlayer, mode: FollowMode) => {
    if (following?.name === player.name && following.mode === mode) {
      setFollowing(null);
      return;
    }
    setFollowing({ name: player.name, mode });
    focusPlayer(player);
  };

  return (
    <div className="flex min-h-[32rem] flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="font-mono text-xs text-ink-3 uppercase">{dimensionLabel(dimension.id)}</p>
        <RenderLine status={status.data} />
      </div>
      <div
        ref={attachFrame}
        data-native-scroll
        className="relative h-[65vh] min-h-[24rem] flex-1 overflow-hidden rounded-panel border border-line bg-canvas lg:h-[72vh] lg:min-h-[32rem]"
      >
        {view === "top" ? (
          <TileView
            key={dimension.folder}
            instanceId={instanceId}
            folder={dimension.folder}
            dimensionId={dimension.id}
            players={players}
            track={track}
            revision={status.data.revision}
            focus={focus}
            waypoints={waypoints}
            pin={shownPin}
            place={place}
            onPick={pick}
            onPan={() => setFollowing(null)}
            onPlace={reportView}
          />
        ) : (
          <FreeView
            instanceId={instanceId}
            folder={dimension.folder}
            dimensionId={dimension.id}
            players={players}
            track={track}
            revision={status.data.revision}
            focus={focus}
            stats={stats}
            light={light}
            waypoints={waypoints}
            pin={shownPin}
            place={place}
            startOnGround={startOnGround}
            onPick={pick}
            onPlace={reportView}
            onInput={() => setFollowing(null)}
          />
        )}
        <div className="absolute top-3 left-3 flex items-start gap-2">
          <MapToolbarGroup label="View">
            <MapToolbarButton label="Top-down" icon="lucide:map" pressed={view === "top"} onPress={() => chooseView("top")} />
            <MapToolbarButton label="3D" icon="lucide:box" pressed={view === "free"} onPress={() => chooseView("free")} />
          </MapToolbarGroup>
          <MapToolbarGroup label="Panels">
            <MapToolbarButton
              label="Map statistics"
              icon="lucide:info"
              pressed={statsOpen}
              onPress={() => setStatsOpen((open) => !open)}
            />
            <MapToolbarButton
              label="Dimensions"
              icon="lucide:layers"
              pressed={dimensionsOpen}
              onPress={() => setDimensionsOpen((open) => !open)}
            />
            <MapToolbarButton
              label="Waypoints"
              icon="lucide:flag"
              pressed={waypointsOpen}
              badge={waypoints.length}
              onPress={() => setWaypointsOpen((open) => !open)}
            />
            {view === "free" && (
              <MapToolbarButton label="Lighting" icon="lucide:sun" pressed={lightingOpen} onPress={() => setLightingOpen((open) => !open)} />
            )}
            {canViewPlayers && (
              <MapToolbarButton
                label="Players"
                icon="lucide:users"
                pressed={playersOpen}
                badge={players.length}
                onPress={() => setPlayersOpen((open) => !open)}
              />
            )}
          </MapToolbarGroup>
          {fullscreen.supported && (
            <MapToolbarGroup label="Fullscreen">
              <MapToolbarButton
                label="Fullscreen"
                icon={fullscreen.active ? "lucide:minimize" : "lucide:maximize"}
                pressed={fullscreen.active}
                onPress={fullscreen.toggle}
              />
            </MapToolbarGroup>
          )}
        </div>
        {shownPin && <PinReadout point={shownPin} onClear={() => setPin(null)} />}
        {(statsOpen || dimensionsOpen || waypointsOpen || (view === "free" && lightingOpen) || (canViewPlayers && playersOpen)) && (
          <div
            className={cn(
              "pointer-events-none absolute top-14 left-3 z-10 flex w-80 max-w-[calc(100%-1.5rem)] flex-col",
              view === "free" ? "bottom-16" : "bottom-3",
            )}
          >
            <div data-native-scroll className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto">
              {statsOpen && (
                <div className="pointer-events-auto shrink-0 self-start">
                  <MapStatsCard instanceId={instanceId} stats={stats} live={view === "free"} />
                </div>
              )}
              {dimensionsOpen && (
                <DimensionsPanel
                  dimensions={status.data.dimensions}
                  players={players}
                  current={dimension.folder}
                  onChoose={chooseDimension}
                  onClose={() => setDimensionsOpen(false)}
                />
              )}
              {waypointsOpen && <WaypointsPanel waypoints={waypoints} onChoose={chooseWaypoint} onClose={() => setWaypointsOpen(false)} />}
              {view === "free" && lightingOpen && (
                <LightingPanel light={light} hasSky={hasSky} onChange={chooseLight} onClose={() => setLightingOpen(false)} />
              )}
              {canViewPlayers && playersOpen && (
                <PlayersPanel
                  live={live.data}
                  dimensionId={dimension.id}
                  skinBase={worldMapSkinBase(instanceId)}
                  focused={request?.name ?? null}
                  following={following}
                  onClose={() => setPlayersOpen(false)}
                  onFocus={focusPlayer}
                  onFollow={followPlayer}
                />
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function RenderLine({ status }: { status: WorldMapStatus }) {
  return (
    <p className="flex items-center gap-2 font-mono text-xs text-ink-3">
      {status.rendering && <span className="size-1.5 animate-pulse rounded-full bg-accent" />}
      {status.regions} regions · {renderSummary(status)}
    </p>
  );
}

/** Wheel input over the map zooms or sets the flying speed, so the page around it must not scroll as well. */
function keepWheelInside(node: HTMLDivElement | null) {
  if (!node) return undefined;
  const stop = (event: WheelEvent) => {
    if (event.target instanceof Element && event.target.closest("[data-native-scroll]")) return;
    event.preventDefault();
  };
  node.addEventListener("wheel", stop, { passive: false });
  return () => node.removeEventListener("wheel", stop);
}

interface FreeViewProps {
  instanceId: number;
  folder: string;
  dimensionId: string;
  players: readonly LivePlayer[];
  track: PlayerTrack;
  revision: number;
  focus: MapFocus | null;
  stats: MapStats;
  light: LightSettings;
  waypoints: readonly MapWaypoint[];
  pin: MapPoint | null;
  place: MapPlace | null;
  startOnGround: boolean;
  onPick: (point: MapPoint) => void;
  onPlace: (place: { x: number; y: number; z: number }) => void;
  onInput: () => void;
}

function FreeView({ instanceId, folder, dimensionId, ...rest }: FreeViewProps) {
  const source = useMemo(() => worldMapSource(instanceId, folder), [instanceId, folder]);
  return (
    <WorldMapViewer
      source={source}
      instanceId={instanceId}
      folder={folder}
      dimensionId={dimensionId}
      skinBase={worldMapSkinBase(instanceId)}
      {...rest}
    />
  );
}
