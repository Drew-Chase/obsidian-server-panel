import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { contentKeys } from "./content";
import { extraPortsKey, type ExtraPort } from "./extraPorts";
import { isInstanceId, upnpKey } from "./instances";
import { portsKey } from "./ports";

export type GeyserFlavor = "spigot" | "velocity" | "bungee" | "fabric" | "neo_forge";

export interface GeyserStatus {
  /** Null when Geyser has no build for the server type. */
  flavor: GeyserFlavor | null;
  port: ExtraPort | null;
  geyser_installed: boolean;
  floodgate_installed: boolean;
  /** The proxy this server is linked to; Bedrock players then join through Geyser on the proxy. */
  linked_proxy: number | null;
}

export interface GeyserSetup {
  port?: number;
  floodgate: boolean;
}

export const geyserKey = (id: number) => ["instances", id, "geyser"] as const;

export function useGeyserStatus(id: number, enabled = true) {
  return useQuery({
    queryKey: geyserKey(id),
    queryFn: () => api.get<GeyserStatus>(`/instances/${id}/geyser`),
    enabled: enabled && isInstanceId(id),
  });
}

function useInvalidate(id: number) {
  const queryClient = useQueryClient();
  return () => {
    void queryClient.invalidateQueries({ queryKey: geyserKey(id), exact: true });
    void queryClient.invalidateQueries({ queryKey: extraPortsKey(id), exact: true });
    void queryClient.invalidateQueries({ queryKey: upnpKey(id), exact: true });
    void queryClient.invalidateQueries({ queryKey: contentKeys.installed(id) });
    void queryClient.invalidateQueries({ queryKey: portsKey });
  };
}

export function useSetupGeyser(id: number) {
  const invalidate = useInvalidate(id);
  return useMutation({
    mutationFn: (setup: GeyserSetup) => api.put<GeyserStatus>(`/instances/${id}/geyser`, setup),
    onSettled: invalidate,
  });
}

export function useRemoveGeyser(id: number) {
  const invalidate = useInvalidate(id);
  return useMutation({
    mutationFn: () => api.delete(`/instances/${id}/geyser`),
    onSuccess: invalidate,
  });
}
