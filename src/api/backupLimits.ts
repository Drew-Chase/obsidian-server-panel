import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { REFRESH_MS } from "./polling";

export interface BackupLimits {
  max_count: number | null;
  max_bytes: number | null;
}

export interface BackupUsage {
  count: number;
  stored_bytes: number;
}

export interface BackupQuota {
  server: BackupLimits;
  server_usage: BackupUsage;
  owner_id: number;
  owner: BackupLimits;
  owner_usage: BackupUsage | null;
}

export interface UserBackupQuota {
  limits: BackupLimits;
  usage: BackupUsage;
}

const quotaKey = (instanceId: number) => ["instances", instanceId, "backups", "limits"] as const;
const userQuotaKey = (userId: number) => ["users", userId, "backup-limits"] as const;

export function useBackupQuota(instanceId: number) {
  return useQuery({
    queryKey: quotaKey(instanceId),
    queryFn: () => api.get<BackupQuota>(`/instances/${instanceId}/backup-limits`),
    refetchInterval: REFRESH_MS.slow,
  });
}

export function useSaveServerBackupLimits(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (limits: BackupLimits) => api.put<BackupQuota>(`/instances/${instanceId}/backup-limits`, limits),
    onSuccess: (saved) => queryClient.setQueryData(quotaKey(instanceId), saved),
  });
}

export function useUserBackupQuota(userId: number | undefined) {
  return useQuery({
    queryKey: userQuotaKey(userId ?? 0),
    queryFn: () => api.get<UserBackupQuota>(`/users/${userId}/backup-limits`),
    enabled: userId !== undefined,
  });
}

export function useSaveUserBackupLimits() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ userId, limits }: { userId: number; limits: BackupLimits }) =>
      api.put<UserBackupQuota>(`/users/${userId}/backup-limits`, limits),
    onSuccess: (saved, { userId }) => {
      queryClient.setQueryData(userQuotaKey(userId), saved);
      void queryClient.invalidateQueries({ queryKey: ["instances"], predicate: (query) => query.queryKey.includes("limits") });
    },
  });
}
