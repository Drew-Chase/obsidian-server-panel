import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { isInstanceId } from "./instances";
import type { LoaderKind } from "./loaders";

export type Forwarding = "modern" | "legacy" | "none";

export interface ForwardingSupport {
  modern: boolean;
  legacy: boolean;
}

export interface LinkedServer {
  server_id: number;
  name: string;
  fallback: boolean;
  server_name: string;
  loader: LoaderKind;
  mc_version: string;
  port: number;
  support: ForwardingSupport;
}

export interface ProxyNetwork {
  proxy_id: number;
  forwarding: Forwarding;
  servers: LinkedServer[];
}

export interface LinkedProxy {
  proxy_id: number;
  proxy_name: string;
  name: string;
}

export interface ProxyInfo {
  network: ProxyNetwork | null;
  linked_to: LinkedProxy | null;
}

export interface LinkRequest {
  server_id: number;
  name: string | null;
  fallback: boolean;
}

const proxyKey = (id: number) => ["instances", id, "proxy"] as const;

export function useProxyInfo(id: number, enabled = true) {
  return useQuery({
    queryKey: proxyKey(id),
    queryFn: () => api.get<ProxyInfo>(`/instances/${id}/proxy`),
    enabled: enabled && isInstanceId(id),
  });
}

export function useSetProxyLinks(id: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (links: LinkRequest[]) => api.put<ProxyNetwork>(`/instances/${id}/proxy/links`, { links }),
    onSuccess: (network, links) => {
      const touched = new Set([...links.map((link) => link.server_id), ...(queryClient.getQueryData<ProxyInfo>(proxyKey(id))?.network?.servers ?? []).map((server) => server.server_id)]);
      queryClient.setQueryData<ProxyInfo>(proxyKey(id), { network, linked_to: null });
      for (const server of touched) {
        void queryClient.invalidateQueries({ queryKey: proxyKey(server), exact: true });
        void queryClient.invalidateQueries({ queryKey: ["instances", server, "properties"] });
      }
    },
  });
}
