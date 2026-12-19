import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { contentKeys, type InstalledContent } from "./content";

export type ReleaseChannel = "release" | "beta" | "alpha";

export interface ContentSettings {
  channel: ReleaseChannel;
}

export interface StagedFailure {
  filename: string;
  error: string;
}

export interface StagedReport {
  applied: string[];
  failed: StagedFailure[];
}

const settingsKey = (instanceId: number) => ["instances", instanceId, "content-settings"] as const;

function useRefreshContent(instanceId: number) {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: contentKeys.installed(instanceId) });
}

export function useContentSettings(instanceId: number) {
  return useQuery({
    queryKey: settingsKey(instanceId),
    queryFn: () => api.get<ContentSettings>(`/instances/${instanceId}/content/settings`),
  });
}

export function useSaveContentSettings(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (settings: ContentSettings) => api.put<ContentSettings>(`/instances/${instanceId}/content/settings`, settings),
    onSuccess: (settings) => {
      queryClient.setQueryData(settingsKey(instanceId), settings);
      void queryClient.invalidateQueries({ queryKey: contentKeys.updates(instanceId) });
    },
  });
}

export function useUndoContentUpdate(instanceId: number) {
  const refresh = useRefreshContent(instanceId);
  return useMutation({
    mutationFn: (modId: number) => api.post<InstalledContent>(`/instances/${instanceId}/content/${modId}/undo`),
    onSuccess: refresh,
  });
}

export function usePinContent(instanceId: number) {
  const refresh = useRefreshContent(instanceId);
  return useMutation({
    mutationFn: (input: { modId: number; pinned: boolean }) =>
      api.put<InstalledContent>(`/instances/${instanceId}/content/${input.modId}/pin`, { pinned: input.pinned }),
    onSuccess: refresh,
  });
}

export function useApplyStagedContent(instanceId: number) {
  const refresh = useRefreshContent(instanceId);
  return useMutation({
    mutationFn: () => api.post<StagedReport>(`/instances/${instanceId}/content/staged/apply`),
    onSuccess: refresh,
  });
}
