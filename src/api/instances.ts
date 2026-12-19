import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api, upload } from "./client";
import { REFRESH_MS } from "./polling";
import { portsKey } from "./ports";
import type { LoaderKind } from "./loaders";

export type RunState = "starting" | "running" | "stopping" | "stopped" | "crashed";

export interface InstanceStatus {
  state: RunState;
  pid: number | null;
  started_at: string | null;
  installing: boolean;
  crash_hints?: string[];
  runner?: RunnerVersion;
  /** True while the server is stopped and a light listener on its port waits for a player to wake it. */
  sleeping?: boolean;
}

export interface RunnerVersion {
  protocol: number;
  build: string | null;
  /** The server runs confined to its own folder. */
  sandboxed: boolean;
  /** The panel confines the servers it starts, but this one started unconfined. */
  isolation_pending: boolean;
  restart_suggested: boolean;
}

export interface Instance {
  id: number;
  owner_id: number;
  name: string;
  /** The DNS label a hosted panel routes players by: `{slug}.{account}.{domain}`. Unique across the panel. */
  slug: string;
  loader: LoaderKind;
  mc_version: string;
  loader_version: string | null;
  java_runtime_id: number | null;
  jvm_args: string;
  minecraft_args: string;
  memory_min_mb: number;
  memory_max_mb: number;
  port: number;
  upnp_enabled: boolean;
  rcon_enabled: boolean;
  rcon_port: number | null;
  auto_start: boolean;
  crash_restart: boolean;
  wake_on_join: boolean;
  /** The largest maximum heap an administrator lets this server have. */
  memory_limit_mb: number | null;
  /** Gigabytes an administrator lets this server's folder and backups hold. */
  disk_limit_gb: number | null;
  imported: boolean;
  icon_path: string | null;
  banner_path: string | null;
  directory: string;
  created_at: string;
  updated_at: string;
}

export type InstancePermission =
  | "console.read"
  | "console.send"
  | "power.start"
  | "power.stop"
  | "power.restart"
  | "power.kill"
  | "files.read"
  | "files.write"
  | "files.delete"
  | "files.sftp"
  | "content.install"
  | "content.remove"
  | "backups.create"
  | "backups.restore"
  | "backups.download"
  | "backups.delete"
  | "schedules.manage"
  | "players.manage"
  | "settings.edit"
  | "members.manage"
  | "map.view"
  | "map.players"
  | "activity.read"
  | "databases.manage";

export interface Suspension {
  /** `account` when the owner's whole account is suspended. */
  scope: "server" | "account";
  reason: string | null;
  since: string;
}

export interface InstanceView extends Instance {
  status: InstanceStatus;
  permissions: string[];
  /** Set while the server, or its owner's account, is suspended. It can't start until the suspension is lifted. */
  suspension: Suspension | null;
  /** What players type to join. `null` for a server linked behind a proxy, which players join through the proxy. */
  join_address: string | null;
  /** How the host agent routes the address, on a hosted panel once the agent has answered. `null` for Bedrock. */
  route: RouteState | null;
}

export type RouteState = "routed" | "asleep" | "not_routed" | "unknown";

export function hasPermission(view: Pick<InstanceView, "permissions">, permission: InstancePermission): boolean {
  return view.permissions.includes(permission);
}

export interface InstanceStats {
  cpu_percent: number;
  memory_bytes: number;
  players_online: number | null;
  max_players: number | null;
  motd: string | null;
  ticks: TickStats;
}

export type TickSource = "tick_query" | "paper_mspt" | "bukkit_tps" | "forge_tps" | "neo_forge_tps" | "spark";
export type TickStatus = "idle" | "waiting" | "live" | "no_response" | "unavailable" | "disabled";
export type MsptStat = "average" | "median";

export interface TickSample {
  at: number;
  tps: number | null;
  mspt: number | null;
}

export interface TickStats {
  status: TickStatus;
  tps: number | null;
  mspt: number | null;
  mspt_stat: MsptStat | null;
  tps_source: TickSource | null;
  mspt_source: TickSource | null;
  console_tps: number | null;
  history: TickSample[];
  lag_markers: number[];
}

export interface BanDetails {
  reason: string | null;
  source: string | null;
  created: number | null;
  expires: number | null;
}

export interface Player {
  name: string;
  uuid: string | null;
  online: boolean;
  op: boolean;
  whitelisted: boolean;
  banned: boolean;
  ban: BanDetails | null;
}

export interface IpBan extends BanDetails {
  ip: string;
}

export type UuidSource = "usercache" | "mojang" | "offline";

export interface PlayerLookup {
  name: string;
  uuid: string;
  source: UuidSource;
}

export interface BanOptions {
  reason?: string;
  duration_secs?: number;
}

export type PlayerAction = "op" | "deop" | "whitelist" | "unwhitelist" | "kick" | "ban" | "pardon";

export type PowerAction = "start" | "stop" | "restart" | "kill";

export interface UpnpMapping {
  mapped: boolean;
  external_ip: string | null;
  external_port: number | null;
  permanent_lease: boolean;
  error: string | null;
}

export interface MapUpnpInfo extends UpnpMapping {
  port: number;
}

export type NatKind = "single" | "double" | "carrier_grade" | "unknown";

export interface UpnpNetwork {
  router_found: boolean;
  external_ip: string | null;
  nat: NatKind;
  error: string | null;
}

export interface UpnpInfo extends UpnpMapping {
  enabled: boolean;
  map_enabled: boolean;
  maps: MapUpnpInfo[];
}

export interface CreateInstanceInput {
  name: string;
  /** The address label. Made from the name when omitted. */
  slug?: string;
  loader: LoaderKind;
  mc_version: string;
  loader_version?: string | null;
  java_runtime_id?: number | null;
  java_component?: string | null;
  port?: number | null;
  upnp_enabled?: boolean | null;
  accept_eula: boolean;
}

export type UpdateInstanceInput = Partial<
  Pick<
    Instance,
    | "name"
    | "slug"
    | "jvm_args"
    | "minecraft_args"
    | "memory_min_mb"
    | "memory_max_mb"
    | "java_runtime_id"
    | "port"
    | "upnp_enabled"
    | "rcon_enabled"
    | "auto_start"
    | "crash_restart"
    | "wake_on_join"
    | "loader"
    | "mc_version"
    | "loader_version"
  >
> & { override_import?: boolean };

export type Properties = Record<string, string>;

export const instancesKey = ["instances"] as const;
export const instanceKey = (id: number) => ["instances", id] as const;
export const instanceStatsKey = (id: number) => ["instances", id, "stats"] as const;
export const consoleKey = (id: number) => ["instances", id, "console"] as const;
export const playersKey = (id: number) => ["instances", id, "players"] as const;
export const ipBansKey = (id: number) => ["instances", id, "ip-bans"] as const;
export const propertiesKey = (id: number) => ["instances", id, "properties"] as const;
export const upnpKey = (id: number) => ["instances", id, "upnp"] as const;
export const instanceSlugKey = (id: number) => ["instances", id, "slug"] as const;

export const CONSOLE_BACKLOG_LINES = 500;

export interface ConsoleEntry {
  seq: number;
  text: string;
}

let consoleSeq = 0;

export function consoleEntries(lines: readonly string[]): ConsoleEntry[] {
  return lines.map((text) => ({ seq: consoleSeq++, text }));
}
const PLAYER_REFRESH_MS = 15_000;
const UPNP_REFRESH_MS = 15_000;
const UPNP_NETWORK_REFRESH_MS = 60_000;

export function isInstanceId(id: number): boolean {
  return Number.isInteger(id) && id > 0;
}

export function iconUrl(id: number, version: string): string {
  return `/api/v1/instances/${id}/icon?v=${encodeURIComponent(version)}`;
}

export function bannerUrl(id: number, version: string): string {
  return `/api/v1/instances/${id}/banner?v=${encodeURIComponent(version)}`;
}

export function putInstance(queryClient: QueryClient, view: InstanceView) {
  queryClient.setQueryData(instanceKey(view.id), view);
  queryClient.setQueryData<InstanceView[]>(instancesKey, (list) => {
    if (!list) return list;
    return list.some((item) => item.id === view.id)
      ? list.map((item) => (item.id === view.id ? view : item))
      : [...list, view];
  });
}

export function patchInstanceStatus(queryClient: QueryClient, id: number, status: InstanceStatus) {
  queryClient.setQueryData<InstanceView>(instanceKey(id), (view) => view && { ...view, status });
  queryClient.setQueryData<InstanceView[]>(instancesKey, (list) =>
    list?.map((item) => (item.id === id ? { ...item, status } : item)),
  );
}

export function useInstances() {
  return useQuery({
    queryKey: instancesKey,
    queryFn: () => api.get<InstanceView[]>("/instances"),
    refetchInterval: REFRESH_MS.list,
  });
}

export function useInstance(id: number) {
  return useQuery({
    queryKey: instanceKey(id),
    queryFn: () => api.get<InstanceView>(`/instances/${id}`),
    refetchInterval: REFRESH_MS.list,
    enabled: isInstanceId(id),
  });
}

export function instanceStatsOptions(id: number) {
  return {
    queryKey: instanceStatsKey(id),
    queryFn: () => api.get<InstanceStats>(`/instances/${id}/stats`),
    staleTime: Infinity,
  };
}

export function useInstanceStats(id: number, enabled = true) {
  return useQuery({ ...instanceStatsOptions(id), enabled: enabled && isInstanceId(id) });
}

export function useUpdateInstance(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (patch: UpdateInstanceInput) => api.patch<InstanceView>(`/instances/${id}`, patch),
    onSuccess: (view, patch) => {
      putInstance(queryClient, view);
      void queryClient.invalidateQueries({ queryKey: portsKey });
      if (patch.slug !== undefined) void queryClient.invalidateQueries({ queryKey: instanceSlugKey(id), exact: true });
    },
  });
}

export type BackupsOnDelete = "keep" | "delete";

export function useDeleteInstance(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (backups: BackupsOnDelete) => api.delete(`/instances/${id}?backups=${backups}`),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["backups", "deleted"] });
      queryClient.removeQueries({ queryKey: instanceKey(id) });
      queryClient.setQueryData<InstanceView[]>(instancesKey, (list) => list?.filter((item) => item.id !== id));
    },
    onError: () => queryClient.invalidateQueries({ queryKey: instancesKey }),
  });
}

export interface TransferInput {
  username: string;
  keepAccessAs: string | null;
}

export function useTransferInstance(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ username, keepAccessAs }: TransferInput) =>
      api.post<void>(`/instances/${id}/transfer`, { username, keep_access_as: keepAccessAs }),
    onSettled: () => queryClient.invalidateQueries({ queryKey: instancesKey }),
  });
}

export function useReinstallInstance(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (scriptAck: string | null) =>
      api.post<InstanceView>(`/instances/${id}/install`, scriptAck ? { script_ack: scriptAck } : {}),
    onSuccess: (view) => putInstance(queryClient, view),
  });
}

export function usePowerAction(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (action: PowerAction) => api.post<InstanceStatus>(`/instances/${id}/power`, { action }),
    onSuccess: (status) => patchInstanceStatus(queryClient, id, status),
  });
}

export function useSendCommand(id: number) {
  return useMutation({
    mutationFn: (line: string) => api.post<void>(`/instances/${id}/command`, { line }),
  });
}

export function useConsoleBacklog(id: number) {
  return useQuery({
    queryKey: consoleKey(id),
    queryFn: async () => consoleEntries(await api.get<string[]>(`/instances/${id}/console?lines=${CONSOLE_BACKLOG_LINES}`)),
    staleTime: Infinity,
    enabled: isInstanceId(id),
  });
}

export function usePlayers(id: number) {
  return useQuery({
    queryKey: playersKey(id),
    queryFn: () => api.get<Player[]>(`/instances/${id}/players`),
    refetchInterval: PLAYER_REFRESH_MS,
    enabled: isInstanceId(id),
  });
}

export function usePlayerAction(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ name, action, ...ban }: { name: string; action: PlayerAction } & BanOptions) =>
      api.post<void>(`/instances/${id}/players/${action}`, { name, ...ban }),
    onSettled: () => queryClient.invalidateQueries({ queryKey: playersKey(id), exact: true }),
  });
}

export function usePlayerLookup(id: number) {
  return useMutation({
    mutationFn: (name: string) => api.get<PlayerLookup>(`/instances/${id}/players/lookup?name=${encodeURIComponent(name)}`),
  });
}

export function useIpBans(id: number, enabled: boolean) {
  return useQuery({
    queryKey: ipBansKey(id),
    queryFn: () => api.get<IpBan[]>(`/instances/${id}/ip-bans`),
    refetchInterval: PLAYER_REFRESH_MS,
    enabled: enabled && isInstanceId(id),
  });
}

export function useIpBanAction(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (request: { ip: string; pardon?: boolean } & BanOptions) => {
      const { pardon, ...ban } = request;
      return pardon
        ? api.post<void>(`/instances/${id}/ip-bans/pardon`, { ip: request.ip })
        : api.post<void>(`/instances/${id}/ip-bans`, ban);
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: ipBansKey(id), exact: true }),
  });
}

export function useProperties(id: number) {
  return useQuery({
    queryKey: propertiesKey(id),
    queryFn: () => api.get<Properties>(`/instances/${id}/properties`),
    enabled: isInstanceId(id),
  });
}

export function useSaveProperties(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (properties: Properties) => api.put<void>(`/instances/${id}/properties`, properties),
    onSuccess: (_, properties) => {
      queryClient.setQueryData(propertiesKey(id), properties);
      void queryClient.invalidateQueries({ queryKey: propertiesKey(id), exact: true });
      void queryClient.invalidateQueries({ queryKey: instanceKey(id), exact: true });
    },
  });
}

export function useUpnp(id: number, enabled = true) {
  return useQuery({
    queryKey: upnpKey(id),
    queryFn: () => api.get<UpnpInfo>(`/instances/${id}/upnp`),
    refetchInterval: UPNP_REFRESH_MS,
    enabled: enabled && isInstanceId(id),
  });
}

export function useUpnpNetwork(id: number, enabled = true) {
  return useQuery({
    queryKey: ["instances", id, "upnp-network"] as const,
    queryFn: () => api.get<UpnpNetwork>(`/instances/${id}/upnp/network`),
    refetchInterval: UPNP_NETWORK_REFRESH_MS,
    enabled: enabled && isInstanceId(id),
  });
}

function invalidateInstanceViews(queryClient: QueryClient, id: number) {
  void queryClient.invalidateQueries({ queryKey: instanceKey(id), exact: true });
  void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
}

export function useUploadIcon(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (image: Blob) => {
      const form = new FormData();
      form.append("icon", image, "icon.png");
      return upload<void>(`/instances/${id}/icon`, form, undefined, undefined, "PUT");
    },
    onSuccess: () => invalidateInstanceViews(queryClient, id),
  });
}

export function useUploadBanner(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (image: Blob) => {
      const form = new FormData();
      form.append("banner", image, "banner.png");
      return upload<void>(`/instances/${id}/banner`, form, undefined, undefined, "PUT");
    },
    onSuccess: () => invalidateInstanceViews(queryClient, id),
  });
}

export function useRemoveBanner(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.delete(`/instances/${id}/banner`),
    onSuccess: () => invalidateInstanceViews(queryClient, id),
  });
}

export interface LaunchPreviewInput {
  jvm_args: string;
  minecraft_args: string;
  memory_min_mb: number;
  memory_max_mb: number;
}

export function useLaunchPreview(id: number, input: LaunchPreviewInput, enabled = true) {
  return useQuery({
    queryKey: ["instances", id, "launch-preview", input],
    queryFn: () => api.post<{ command: string }>(`/instances/${id}/launch-preview`, input),
    enabled: enabled && isInstanceId(id),
    retry: false,
    placeholderData: (previous) => previous,
  });
}
