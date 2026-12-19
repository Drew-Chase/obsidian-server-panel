import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { REFRESH_MS } from "./polling";
import { useTopic } from "./ws";

export interface SnapshotInfo {
  id: string;
  label: string;
  file_count: number;
  size_bytes: number;
  created_at: string;
  damaged: boolean;
  locked: boolean;
}

export interface TreeEntry {
  path: string;
  name: string;
  is_dir: boolean;
  size_bytes: number;
}

export interface StoreStats {
  snapshots: number;
  locked: number;
  total_bytes: number;
  stored_bytes: number;
  dedup_ratio: number;
}

export interface BackupPolicy {
  keep_hourly: number;
  keep_daily: number;
  keep_weekly: number;
  keep_monthly: number;
  excludes: string[];
}

export interface BackupStarted {
  task_id: number;
}

export const backupsKey = (instanceId: number) => ["instances", instanceId, "backups"] as const;
const policyKey = (instanceId: number) => ["instances", instanceId, "backup-policy"] as const;

export function useSnapshots(instanceId: number, enabled = true) {
  return useQuery({
    queryKey: [...backupsKey(instanceId), "list"],
    queryFn: () => api.get<SnapshotInfo[]>(`/instances/${instanceId}/backups`),
    enabled,
    refetchInterval: REFRESH_MS.slow,
  });
}

export function useBackupStats(instanceId: number) {
  return useQuery({
    queryKey: [...backupsKey(instanceId), "stats"],
    queryFn: () => api.get<StoreStats>(`/instances/${instanceId}/backups/stats`),
    refetchInterval: REFRESH_MS.slow,
  });
}

export function useSnapshotTree(instanceId: number, snapshot: string, path: string) {
  return useQuery({
    queryKey: [...backupsKey(instanceId), "tree", snapshot, path],
    queryFn: () =>
      api.get<TreeEntry[]>(
        `/instances/${instanceId}/backups/${encodeURIComponent(snapshot)}/tree?path=${encodeURIComponent(path)}`,
      ),
  });
}

export function useBackupPolicy(instanceId: number) {
  return useQuery({
    queryKey: policyKey(instanceId),
    queryFn: () => api.get<BackupPolicy>(`/instances/${instanceId}/backup-policy`),
    refetchInterval: REFRESH_MS.slow,
  });
}

export function useSaveBackupPolicy(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (policy: BackupPolicy) => api.put<BackupPolicy>(`/instances/${instanceId}/backup-policy`, policy),
    onSuccess: (saved) => queryClient.setQueryData(policyKey(instanceId), saved),
  });
}

export function useCreateBackup(instanceId: number) {
  return useMutation({
    mutationFn: () => api.post<BackupStarted>(`/instances/${instanceId}/backups`),
  });
}

export function useRestoreBackup(instanceId: number) {
  return useMutation({
    mutationFn: ({ snapshot, path }: { snapshot: string; path?: string }) =>
      api.post<BackupStarted>(
        `/instances/${instanceId}/backups/${encodeURIComponent(snapshot)}/restore`,
        path === undefined ? undefined : { path },
      ),
  });
}

export function useLockBackup(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ snapshot, locked }: { snapshot: string; locked: boolean }) =>
      api.put<SnapshotInfo>(`/instances/${instanceId}/backups/${encodeURIComponent(snapshot)}/lock`, { locked }),
    onSettled: () => queryClient.invalidateQueries({ queryKey: backupsKey(instanceId) }),
  });
}

export function useDeleteBackup(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (snapshot: string) => api.delete(`/instances/${instanceId}/backups/${encodeURIComponent(snapshot)}`),
    onSettled: () => queryClient.invalidateQueries({ queryKey: backupsKey(instanceId) }),
  });
}

export function snapshotDownloadUrl(instanceId: number, snapshot: string): string {
  return `/api/v1/instances/${instanceId}/backups/${encodeURIComponent(snapshot)}/download`;
}

export function useBackupEvents(instanceId: number) {
  const queryClient = useQueryClient();
  useTopic(`instance.${instanceId}.backups`, () => {
    void queryClient.invalidateQueries({ queryKey: backupsKey(instanceId) });
  });
}

export interface ServerRecord {
  name: string;
  owner_id: number | null;
  loader: string | null;
  mc_version: string | null;
  loader_version: string | null;
  imported: boolean;
  memory_min_mb: number | null;
  memory_max_mb: number | null;
  jvm_args: string | null;
  minecraft_args: string | null;
}

export interface ArchivedServer {
  key: string;
  instance_id: number;
  deleted_at: string;
  server: ServerRecord | null;
  snapshots: SnapshotInfo[];
  stored_bytes: number;
}

export interface RecoverRequest {
  name: string | null;
  loader: string | null;
  mc_version: string | null;
  loader_version: string | null;
  accept_eula: boolean;
}

export const deletedServersKey = ["backups", "deleted"] as const;

export function useDeletedServers(enabled = true) {
  return useQuery({
    queryKey: deletedServersKey,
    queryFn: () => api.get<ArchivedServer[]>("/backups/deleted"),
    enabled,
    refetchInterval: REFRESH_MS.slow,
  });
}

export function useRemoveDeletedServer() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (key: string) => api.delete(`/backups/deleted/${encodeURIComponent(key)}`),
    onSettled: () => queryClient.invalidateQueries({ queryKey: deletedServersKey }),
  });
}

export function useRecoverDeletedServer() {
  return useMutation({
    mutationFn: ({ key, snapshot, request }: { key: string; snapshot: string; request: RecoverRequest }) =>
      api.post<BackupStarted>(
        `/backups/deleted/${encodeURIComponent(key)}/${encodeURIComponent(snapshot)}/restore`,
        request,
      ),
  });
}

export function deletedSnapshotDownloadUrl(key: string, snapshot: string): string {
  return `/api/v1/backups/deleted/${encodeURIComponent(key)}/${encodeURIComponent(snapshot)}/download`;
}
