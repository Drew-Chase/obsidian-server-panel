import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { MapManifest, MapSource, MapTile } from "../components/worldmap/map-source";
import { api, BASE } from "./client";
import { isInstanceId } from "./instances";
import { useTopic } from "./ws";

export interface WorldMapSettings {
  enabled: boolean;
  consent: boolean;
  watchWhileRunning: boolean;
  renderAfterStop: boolean;
  fullPassHours: number;
  rcon: boolean;
}

export interface WorldMapDimension {
  id: string;
  folder: string;
  regions: number;
}

export interface WorldMapStatus {
  enabled: boolean;
  rendering: boolean;
  /** How far the running render is, in words, such as "Rendering 12 of 80 regions". */
  progress: string | null;
  lastError: string | null;
  packKey: string | null;
  lastFullPass: number | null;
  regions: number;
  revision: number;
  dimensions: WorldMapDimension[];
}

export type WorldMapTile = MapTile;

export type WorldMapManifest = MapManifest;

export type LiveState = "pending" | "live" | "offline" | "unavailable";

export interface LivePlayer {
  name: string;
  uuid: string | null;
  dimension: string;
  position: [number, number, number];
  yaw: number;
  pitch: number;
  skin: string;
  model: "wide" | "slim";
}

export interface WorldMapPlayers {
  state: LiveState;
  source: "rcon" | "console" | null;
  message: string | null;
  updatedAt: number;
  players: LivePlayer[];
}

export const worldMapKey = (instanceId: number) => ["instances", instanceId, "worldmap"] as const;

export function useWorldMapSettings(instanceId: number) {
  return useQuery({
    queryKey: [...worldMapKey(instanceId), "settings"] as const,
    queryFn: () => api.get<WorldMapSettings>(`/instances/${instanceId}/worldmap/settings`),
    enabled: isInstanceId(instanceId),
  });
}

export function useUpdateWorldMapSettings(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (settings: WorldMapSettings) => api.put<WorldMapSettings>(`/instances/${instanceId}/worldmap/settings`, settings),
    onSuccess: (saved) => {
      queryClient.setQueryData([...worldMapKey(instanceId), "settings"], saved);
      void queryClient.invalidateQueries({ queryKey: [...worldMapKey(instanceId), "status"] });
    },
  });
}

export function useWorldMapStatus(instanceId: number, enabled = true) {
  return useQuery({
    queryKey: [...worldMapKey(instanceId), "status"] as const,
    queryFn: () => api.get<WorldMapStatus>(`/instances/${instanceId}/worldmap/status`),
    enabled: enabled && isInstanceId(instanceId),
    // An empty map is a page someone is waiting on, so it looks as often as a running render does.
    refetchInterval: (query) => (query.state.data && (query.state.data.rendering || query.state.data.regions === 0) ? 2000 : 30000),
  });
}

export function useRenderWorldMap(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.post(`/instances/${instanceId}/worldmap/render`),
    onSettled: () => void queryClient.invalidateQueries({ queryKey: [...worldMapKey(instanceId), "status"] }),
  });
}

export function useWorldMapManifest(instanceId: number, folder: string, revision: number) {
  return useQuery({
    queryKey: [...worldMapKey(instanceId), "manifest", folder, revision] as const,
    queryFn: () => api.get<WorldMapManifest>(`/instances/${instanceId}/worldmap/dimensions/${folder}`),
    enabled: isInstanceId(instanceId) && folder !== "",
    // The key names the render revision, so a manifest stays current until the revision moves.
    staleTime: Infinity,
    placeholderData: keepPreviousData,
  });
}

/** The viewer's source for one dimension. Files are served from the instance's map folder. */
export function worldMapSource(instanceId: number, folder: string): MapSource {
  const root = `/instances/${instanceId}/worldmap`;
  const dimension = `${root}/dimensions/${folder}`;
  return {
    loadManifest: () => api.get<WorldMapManifest>(dimension),
    fileUrl: (file, version) => `${BASE}${root}/files/${file}${versionQuery(version)}`,
    structureCellUrl: ([cx, cy, cz], version) => `${BASE}${dimension}/structure/cells/${cx}/${cy}/${cz}${versionQuery(version)}`,
  };
}

/** What a map view reports about itself, so the server counts it as a viewer and knows where it is looking. */
export interface ViewReport {
  viewer: string;
  folder: string;
  x: number;
  y: number;
  z: number;
  mode: "top" | "free";
  follow: string | null;
}

export function reportWorldMapView(instanceId: number, report: ViewReport): Promise<void> {
  return api.post<void>(`/instances/${instanceId}/worldmap/focus`, report);
}

export function leaveWorldMapView(instanceId: number, viewer: string): Promise<void> {
  return api.delete(`/instances/${instanceId}/worldmap/focus/${encodeURIComponent(viewer)}`);
}

/** A textured detail tile: block tile `tileX`, `tileZ` inside region `regionX`, `regionZ`. The server draws it on first request. */
export function worldMapDetailUrl(
  instanceId: number,
  folder: string,
  regionX: number,
  regionZ: number,
  tileX: number,
  tileZ: number,
  version: number,
): string {
  return `${BASE}/instances/${instanceId}/worldmap/dimensions/${folder}/detail/${regionX}/${regionZ}/${tileX}/${tileZ}${versionQuery(version)}`;
}

function versionQuery(version: number | string | undefined): string {
  return version === undefined ? "" : `?v=${version}`;
}

export function worldMapSkinBase(instanceId: number): string {
  return `${BASE}/instances/${instanceId}/worldmap/skins/`;
}

export function useWorldMapPlayers(instanceId: number, enabled: boolean) {
  const queryClient = useQueryClient();
  const active = enabled && isInstanceId(instanceId);
  const queryKey = [...worldMapKey(instanceId), "players"] as const;
  const query = useQuery({
    queryKey,
    queryFn: () => api.get<WorldMapPlayers>(`/instances/${instanceId}/worldmap/players`),
    enabled: active,
  });
  useTopic(active ? `instance.${instanceId}.players` : null, (payload) => {
    queryClient.setQueryData(queryKey, payload as WorldMapPlayers);
  });
  return query;
}

export function dimensionLabel(id: string): string {
  switch (id) {
    case "minecraft:overworld":
      return "Overworld";
    case "minecraft:the_nether":
      return "Nether";
    case "minecraft:the_end":
      return "End";
    default:
      return id.replace(/^minecraft:/, "").replace(/_/g, " ");
  }
}

export function renderSummary(status: WorldMapStatus): string {
  if (status.rendering) return status.progress ?? "Rendering…";
  if (status.lastError) return "Last render failed";
  if (status.lastFullPass) return `Full render ${new Date(status.lastFullPass * 1000).toLocaleString()}`;
  return "Waiting for the first full render";
}

export function playersSummary(live: WorldMapPlayers | undefined): string {
  if (!live || live.state === "pending") return "Reading players…";
  if (live.state !== "live") return live.message ?? "";
  const count = `${live.players.length} online · read over ${live.source === "rcon" ? "RCON" : "the console"}`;
  return live.message ? `${count}. ${live.message}` : count;
}
