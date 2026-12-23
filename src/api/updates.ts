import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import type { Health } from "./types";

/** `install` updates in place, `docker` pulls a new image, `managed` is the hosting provider's job, `manual` is a build without the installer. */
export type UpdateMethod = "install" | "docker" | "managed" | "manual";

export interface UpdateStatus {
  current_version: string;
  latest_version: string | null;
  update_available: boolean;
  /** `null` while GitHub has not been asked or could not be reached. */
  checked_at: string | null;
  method: UpdateMethod;
  /** False when the update check is turned off in the settings or by `OBSIDIAN_UPDATE_CHECK`. */
  check_enabled: boolean;
}

export interface Release {
  version: string;
  published_at: string | null;
  /** Sanitised on the server. */
  html: string;
  url: string;
  /** Newer than the running panel. */
  newer: boolean;
}

export interface ReleasePage {
  releases: Release[];
  has_more: boolean;
}

export interface VersionEntry {
  version: string;
  published_at: string | null;
  newer: boolean;
  current: boolean;
}

export interface ApplyResponse {
  updated: boolean;
  version: string | null;
  restarting: boolean;
}

const STATUS_STALE_MS = 10 * 60_000;
const STATUS_REFETCH_MS = 60 * 60_000;
export const RELEASE_PAGE_SIZE = 10;

export const updateStatusKey = ["updates", "status"] as const;
const releasesKey = ["updates", "releases"] as const;
const versionsKey = ["updates", "versions"] as const;

export function useUpdateStatus() {
  return useQuery({
    queryKey: updateStatusKey,
    queryFn: () => api.get<UpdateStatus>("/updates"),
    retry: false,
    staleTime: STATUS_STALE_MS,
    refetchInterval: STATUS_REFETCH_MS,
  });
}

export function useCheckUpdates() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.get<UpdateStatus>("/updates?refresh=true"),
    onSuccess: (status) => {
      queryClient.setQueryData(updateStatusKey, status);
      void queryClient.invalidateQueries({ queryKey: releasesKey });
      void queryClient.invalidateQueries({ queryKey: versionsKey });
    },
  });
}

export function useReleases() {
  return useInfiniteQuery({
    queryKey: releasesKey,
    queryFn: ({ pageParam }) => {
      const params = new URLSearchParams({ limit: String(RELEASE_PAGE_SIZE) });
      if (pageParam) params.set("before", pageParam);
      return api.get<ReleasePage>(`/updates/releases?${params}`);
    },
    initialPageParam: "",
    getNextPageParam: (last) => (last.has_more ? last.releases[last.releases.length - 1]?.version : undefined),
    staleTime: STATUS_STALE_MS,
    retry: false,
  });
}

export function useVersions() {
  return useQuery({
    queryKey: versionsKey,
    queryFn: () => api.get<VersionEntry[]>("/updates/versions"),
    staleTime: STATUS_STALE_MS,
    retry: false,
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
