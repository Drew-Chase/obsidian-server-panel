import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";

export interface PortRange {
  start: number;
  end: number;
}

export interface UsedPort {
  port: number;
  protocol: "tcp" | "udp";
  purpose: string;
  name: string | null;
  instance_id: number | null;
  instance_name: string | null;
  owned: boolean;
  in_range: boolean;
}

export interface PortOverview {
  range: PortRange | null;
  pinned: boolean;
  used: UsedPort[];
  free: number[];
  free_count: number | null;
  next_free: number | null;
}

export interface UserPortRange {
  user_id: number;
  username: string;
  range: PortRange;
  pinned: boolean;
}

export interface PortMove {
  instance_id: number;
  instance_name: string;
  purpose: string;
  from: number;
  to: number | null;
  error: string | null;
}

export interface PortRangeChange {
  overview: PortOverview;
  moved: PortMove[];
}

export const portsKey = ["ports"] as const;

export function useMyPorts() {
  return useQuery({
    queryKey: [...portsKey, "mine"],
    queryFn: () => api.get<PortOverview>("/ports"),
    staleTime: 0,
  });
}

export function useInstancePorts(id: number, enabled = true) {
  return useQuery({
    queryKey: [...portsKey, "instance", id],
    queryFn: () => api.get<PortOverview>(`/instances/${id}/ports`),
    enabled,
    staleTime: 0,
  });
}

export function useUserPorts(id: number | null) {
  return useQuery({
    queryKey: [...portsKey, "user", id],
    queryFn: () => api.get<PortOverview>(`/users/${id}/ports`),
    enabled: id !== null,
    staleTime: 0,
  });
}

export function usePortRanges() {
  return useQuery({
    queryKey: [...portsKey, "ranges"],
    queryFn: () => api.get<UserPortRange[]>("/port-ranges"),
  });
}

export function useSetPortRange() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ id, range }: { id: number; range: PortRange | null }) =>
      api.put<PortRangeChange>(`/users/${id}/port-range`, { range }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: portsKey });
      void queryClient.invalidateQueries({ queryKey: ["instances"] });
    },
  });
}

export function formatRange(range: PortRange): string {
  return range.start === range.end ? String(range.start) : `${range.start}–${range.end}`;
}

export function purposeLabel(purpose: string): string {
  if (purpose === "game") return "Server";
  if (purpose === "panel") return "Panel";
  if (purpose === "panel-https") return "Panel HTTPS";
  if (purpose === "sftp") return "SFTP";
  if (purpose === "rcon") return "RCON";
  if (purpose === "bedrock-v6") return "Bedrock IPv6";
  if (purpose.startsWith("map:")) return `${purpose.slice(4)} map`;
  if (purpose.startsWith("extra:")) return "Extra port";
  return purpose;
}

/** Says why a typed port is refused for the owner of this overview, or null when the range allows it. */
export function rangeError(port: number, overview: PortOverview | undefined): string | null {
  const range = overview?.range;
  if (!range || (port >= range.start && port <= range.end)) return null;
  return `Use a port in the range ${formatRange(range)}.`;
}

/** Reads "30000-30019" or a single port. Empty text means no range; null means the text is not a range. */
export function parseRange(text: string): PortRange | "none" | null {
  const trimmed = text.trim();
  if (trimmed === "") return "none";
  const match = /^(\d{1,5})\s*(?:[-–]\s*(\d{1,5}))?$/.exec(trimmed);
  if (!match) return null;
  const start = Number(match[1]);
  const end = Number(match[2] ?? match[1]);
  return start >= 1 && start <= end && end <= 65535 ? { start, end } : null;
}

export function sameRange(a: PortRange | null, b: PortRange | null): boolean {
  return a?.start === b?.start && a?.end === b?.end;
}
