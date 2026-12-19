import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { backupsKey, type BackupStarted } from "./backups";
import { api } from "./client";
import { REFRESH_MS } from "./polling";

export interface OffsiteSnapshot {
  id: string;
  label: string;
  file_count: number;
  size_bytes: number;
  created_at: string;
  uploaded_at: string;
  local: boolean;
}

export interface OffsiteListing {
  configured: boolean;
  auto_upload: boolean;
  snapshots: OffsiteSnapshot[];
  error: string | null;
}

export interface OffsiteRetention {
  keep_hourly: number;
  keep_daily: number;
  keep_weekly: number;
  keep_monthly: number;
}

export interface OffsiteView extends OffsiteRetention {
  endpoint: string | null;
  region: string;
  bucket: string;
  prefix: string;
  access_key_id: string;
  secret_set: boolean;
  path_style: boolean;
  passphrase_set: boolean;
  bandwidth_mbps: number;
  auto_upload: boolean;
}

export interface OffsiteInput extends OffsiteRetention {
  endpoint: string | null;
  region: string;
  bucket: string;
  prefix: string;
  access_key_id: string;
  secret_access_key: string;
  path_style: boolean;
  passphrase: string;
  bandwidth_mbps: number;
  auto_upload: boolean;
}

export interface OffsiteState {
  configured: boolean;
  connected: boolean;
  error: string | null;
}

export interface OffsiteSettingsView {
  source: "config" | "panel" | null;
  target: OffsiteView | null;
  state: OffsiteState;
}

export interface OffsiteCheck {
  existing: boolean;
  round_trip_ms: number;
}

const offsiteKey = (instanceId: number) => [...backupsKey(instanceId), "offsite"] as const;
const offsiteSettingsKey = ["settings", "offsite"] as const;
const isOffsiteListing = (query: { queryKey: readonly unknown[] }) => query.queryKey[3] === "offsite";

export function useOffsiteBackups(instanceId: number) {
  return useQuery({
    queryKey: offsiteKey(instanceId),
    queryFn: () => api.get<OffsiteListing>(`/instances/${instanceId}/backups/offsite`),
    refetchInterval: REFRESH_MS.slow,
  });
}

export function useRefreshOffsite(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.get<OffsiteListing>(`/instances/${instanceId}/backups/offsite?refresh=true`),
    onSuccess: (listing) => queryClient.setQueryData(offsiteKey(instanceId), listing),
  });
}

export function useUploadBackup(instanceId: number) {
  return useMutation({
    mutationFn: (snapshot: string) =>
      api.post<BackupStarted>(`/instances/${instanceId}/backups/${encodeURIComponent(snapshot)}/upload`),
  });
}

export function useRestoreOffsite(instanceId: number) {
  return useMutation({
    mutationFn: (snapshot: string) =>
      api.post<BackupStarted>(`/instances/${instanceId}/backups/offsite/${encodeURIComponent(snapshot)}/restore`),
  });
}

export function usePullOffsite(instanceId: number) {
  return useMutation({
    mutationFn: (snapshot: string) =>
      api.post<BackupStarted>(`/instances/${instanceId}/backups/offsite/${encodeURIComponent(snapshot)}/pull`),
  });
}

export function useDeleteOffsite(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (snapshot: string) =>
      api.delete(`/instances/${instanceId}/backups/offsite/${encodeURIComponent(snapshot)}`),
    onSettled: () => queryClient.invalidateQueries({ queryKey: offsiteKey(instanceId) }),
  });
}

export function useOffsiteSettings() {
  return useQuery({ queryKey: offsiteSettingsKey, queryFn: () => api.get<OffsiteSettingsView>("/settings/offsite") });
}

export function useSaveOffsite() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (body: OffsiteInput) => api.put<OffsiteSettingsView>("/settings/offsite", body),
    onSuccess: (saved) => {
      queryClient.setQueryData(offsiteSettingsKey, saved);
      void queryClient.invalidateQueries({ predicate: isOffsiteListing });
    },
  });
}

export function useRemoveOffsite() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.delete("/settings/offsite"),
    onSettled: () =>
      Promise.all([
        queryClient.invalidateQueries({ queryKey: offsiteSettingsKey }),
        queryClient.invalidateQueries({ predicate: isOffsiteListing }),
      ]),
  });
}

export function useTestOffsite() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (body: OffsiteInput | undefined) => api.post<OffsiteCheck>("/settings/offsite/test", body),
    onSettled: () => queryClient.invalidateQueries({ queryKey: offsiteSettingsKey }),
  });
}
