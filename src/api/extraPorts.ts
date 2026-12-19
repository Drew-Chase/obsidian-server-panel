import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { isInstanceId, upnpKey, type UpnpMapping } from "./instances";
import { portsKey } from "./ports";

export type PortProtocol = "tcp" | "udp";

export interface ExtraPort {
  id: number;
  name: string;
  port: number;
  protocol: PortProtocol;
  upnp: boolean;
  conflict: string | null;
  status: UpnpMapping;
}

export interface NewExtraPort {
  name: string;
  protocol: PortProtocol;
  port?: number;
  upnp?: boolean;
}

export type ExtraPortUpdate = Partial<Pick<ExtraPort, "name" | "protocol" | "port" | "upnp">>;

export interface ExtraPortPreset {
  name: string;
  protocol: PortProtocol;
  port: number;
}

export const EXTRA_PORT_PRESETS: ExtraPortPreset[] = [
  { name: "Simple Voice Chat", protocol: "udp", port: 24454 },
  { name: "Plasmo Voice", protocol: "udp", port: 60606 },
  { name: "Geyser", protocol: "udp", port: 19132 },
  { name: "Votifier", protocol: "tcp", port: 8192 },
];

const EXTRA_PORTS_REFRESH_MS = 30_000;

export const extraPortsKey = (id: number) => ["instances", id, "extra-ports"] as const;

export function useExtraPorts(id: number) {
  return useQuery({
    queryKey: extraPortsKey(id),
    queryFn: () => api.get<ExtraPort[]>(`/instances/${id}/extra-ports`),
    refetchInterval: EXTRA_PORTS_REFRESH_MS,
    enabled: isInstanceId(id),
  });
}

function useInvalidate(id: number) {
  const queryClient = useQueryClient();
  return () => {
    void queryClient.invalidateQueries({ queryKey: extraPortsKey(id), exact: true });
    void queryClient.invalidateQueries({ queryKey: upnpKey(id), exact: true });
    void queryClient.invalidateQueries({ queryKey: portsKey });
  };
}

export function useAddExtraPort(id: number) {
  const invalidate = useInvalidate(id);
  return useMutation({
    mutationFn: (port: NewExtraPort) => api.post<ExtraPort>(`/instances/${id}/extra-ports`, port),
    onSuccess: invalidate,
  });
}

export function useUpdateExtraPort(id: number) {
  const invalidate = useInvalidate(id);
  return useMutation({
    mutationFn: ({ portId, update }: { portId: number; update: ExtraPortUpdate }) =>
      api.patch<ExtraPort>(`/instances/${id}/extra-ports/${portId}`, update),
    onSuccess: invalidate,
  });
}

export function useRemoveExtraPort(id: number) {
  const invalidate = useInvalidate(id);
  return useMutation({
    mutationFn: (portId: number) => api.delete(`/instances/${id}/extra-ports/${portId}`),
    onSuccess: invalidate,
  });
}

export function protocolLabel(protocol: PortProtocol): string {
  return protocol.toUpperCase();
}

const UFW_PORTS_PER_RULE = 15;

/** `ufw allow` lines that let players reach the game port and every extra port; ufw takes at most 15 ports a rule. Bedrock servers take players over UDP. */
export function firewallCommands(gamePort: number, extras: Pick<ExtraPort, "port" | "protocol">[], gameProtocol: PortProtocol = "tcp"): string[] {
  const byProtocol: Record<PortProtocol, Set<number>> = { tcp: new Set(), udp: new Set() };
  byProtocol[gameProtocol].add(gamePort);
  for (const extra of extras) byProtocol[extra.protocol].add(extra.port);
  return (["tcp", "udp"] as const).flatMap((protocol) => {
    const ports = [...byProtocol[protocol]].sort((a, b) => a - b);
    const rules: string[] = [];
    for (let start = 0; start < ports.length; start += UFW_PORTS_PER_RULE) {
      rules.push(`sudo ufw allow ${ports.slice(start, start + UFW_PORTS_PER_RULE).join(",")}/${protocol}`);
    }
    return rules;
  });
}
