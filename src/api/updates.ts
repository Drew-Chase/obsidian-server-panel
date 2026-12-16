import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import type { Health } from "./types";

export interface UpdateStatus {
  current_version: string;
  latest_version: string | null;
  update_available: boolean;
  checked_at: string;
}

export interface ApplyResponse {
  updated: boolean;
  version: string | null;
  restarting: boolean;
}

export const updateStatusKey = ["updates"] as const;

export function useUpdateStatus() {
  return useQuery({
    queryKey: updateStatusKey,
    queryFn: () => api.get<UpdateStatus>("/updates"),
    retry: false,
  });
}

export function useCheckUpdates() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.get<UpdateStatus>("/updates?refresh=true"),
    onSuccess: (status) => queryClient.setQueryData(updateStatusKey, status),
  });
}

export function useApplyUpdate() {
  return useMutation({
    mutationFn: () => api.post<ApplyResponse>("/updates/apply"),
  });
}

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export const panelStart = () => api.get<Health>("/health").then((health) => health.started_at);

export async function waitForPanel(previousStart: string, timeoutMs = 60_000, intervalMs = 2_000): Promise<boolean> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    await sleep(intervalMs);
    try {
      if ((await panelStart()) !== previousStart) return true;
    } catch {
      continue;
    }
  }
  return false;
}
