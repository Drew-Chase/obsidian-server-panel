import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { instanceKey, instancesKey, type Suspension } from "./instances";
import { currentUserKey } from "./session";

export interface ServiceTokenInfo {
  id: number;
  name: string;
  created_by: number | null;
  created_at: string;
  last_used_at: string | null;
}

export interface NewServiceToken extends ServiceTokenInfo {
  /** Shown once; only its hash is stored. */
  token: string;
}

export interface ServiceTokensView {
  tokens: ServiceTokenInfo[];
  /** True when `OBSIDIAN_SERVICE_TOKEN` sets a token that can't be revoked here. */
  environment_token: boolean;
}

const serviceTokensKey = ["service-tokens"] as const;
const usersKey = ["users"] as const;

export function useServiceTokens() {
  return useQuery({ queryKey: serviceTokensKey, queryFn: () => api.get<ServiceTokensView>("/service-tokens") });
}

export function useCreateServiceToken() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => api.post<NewServiceToken>("/service-tokens", { name }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: serviceTokensKey }),
  });
}

export function useRevokeServiceToken() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => api.delete(`/service-tokens/${id}`),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: serviceTokensKey }),
  });
}

function useRefreshSuspended() {
  const queryClient = useQueryClient();
  return () => {
    void queryClient.invalidateQueries({ queryKey: usersKey });
    void queryClient.invalidateQueries({ queryKey: instancesKey });
    void queryClient.invalidateQueries({ queryKey: currentUserKey });
  };
}

export function useSuspendUser() {
  const refresh = useRefreshSuspended();
  return useMutation({
    mutationFn: ({ id, reason }: { id: number; reason: string }) =>
      api.put<unknown>(`/users/${id}/suspension`, { reason: reason.trim() || null }),
    onSuccess: refresh,
  });
}

export function useUnsuspendUser() {
  const refresh = useRefreshSuspended();
  return useMutation({
    mutationFn: (id: number) => api.delete<unknown>(`/users/${id}/suspension`),
    onSuccess: refresh,
  });
}

export function useSuspendInstance(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (reason: string) => api.put<Suspension>(`/instances/${id}/suspension`, { reason: reason.trim() || null }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: instanceKey(id), exact: true });
      void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
    },
  });
}

export function useUnsuspendInstance(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.delete<Suspension | null>(`/instances/${id}/suspension`),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: instanceKey(id), exact: true });
      void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
    },
  });
}
