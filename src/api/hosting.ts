import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { visibility, type Visibility } from "../components/hosting/visibility";
import { api } from "./client";
import { instanceKey, instanceSlugKey, instancesKey } from "./instances";
import { useHealth } from "./session";
import type { HostingInfo } from "./types";

export interface ResourceLimits {
  /** The largest maximum heap, in megabytes. `null` for no limit. */
  memory_limit_mb: number | null;
  /** Gigabytes the folders may hold, backups included. `null` for no limit. */
  disk_limit_gb: number | null;
}

export interface SlugCheck {
  /** The slug as it would be stored. */
  slug: string;
  available: boolean;
  reason: string | null;
}

export interface SlugView {
  slug: string;
  /** Earlier slugs that still lead to the server, newest first. */
  aliases: string[];
  alias_days: number;
}

export function useVisibility(): Visibility {
  return visibility(useHealth().data);
}

export function useHostingInfo(): HostingInfo | null {
  return useHealth().data?.hosting ?? null;
}

export function useSlugCheck(slug: string, instanceId: number | undefined, enabled: boolean) {
  const params = new URLSearchParams({ slug });
  if (instanceId !== undefined) params.set("instance_id", String(instanceId));
  return useQuery({
    queryKey: ["instances", "slug-check", params.toString()],
    queryFn: () => api.get<SlugCheck>(`/instances/slug-check?${params}`),
    enabled: enabled && slug !== "",
    staleTime: 10_000,
  });
}

export function useInstanceSlug(id: number, enabled: boolean) {
  return useQuery({
    queryKey: instanceSlugKey(id),
    queryFn: () => api.get<SlugView>(`/instances/${id}/slug`),
    enabled,
  });
}

const userLimitsKey = (id: number) => ["users", id, "limits"] as const;

export function useUserLimits(id: number | undefined) {
  return useQuery({
    queryKey: userLimitsKey(id ?? 0),
    queryFn: () => api.get<ResourceLimits>(`/users/${id}/limits`),
    enabled: id !== undefined,
  });
}

export function useSetUserLimits() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ userId, limits }: { userId: number; limits: ResourceLimits }) =>
      api.put<ResourceLimits>(`/users/${userId}/limits`, limits),
    onSuccess: (saved, { userId }) => {
      queryClient.setQueryData(userLimitsKey(userId), saved);
      void queryClient.invalidateQueries({ queryKey: ["system"] });
    },
  });
}

export function useSetInstanceLimits(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (limits: ResourceLimits) => api.put<ResourceLimits>(`/instances/${id}/limits`, limits),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: instanceKey(id), exact: true });
      void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
      void queryClient.invalidateQueries({ queryKey: ["system"] });
    },
  });
}
