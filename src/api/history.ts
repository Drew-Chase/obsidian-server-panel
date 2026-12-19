import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { api } from "./client";
import { isInstanceId } from "./instances";

/** One bucket of a server's performance history. Times are Unix seconds. */
export interface HistoryPoint {
  at: number;
  span: number;
  cpu_avg: number;
  cpu_max: number;
  memory_avg: number;
  memory_max: number;
  players_avg: number | null;
  players_max: number | null;
  tps_avg: number | null;
  tps_min: number | null;
  mspt_avg: number | null;
  mspt_max: number | null;
}

export interface StatsHistory {
  from: number;
  to: number;
  resolution: number;
  points: HistoryPoint[];
}

const REFRESH_MS = 60_000;

export const statsHistoryKey = (id: number, rangeSecs: number) => ["instances", id, "history", rangeSecs] as const;

export function useStatsHistoryRange(id: number, rangeSecs: number) {
  return useQuery({
    queryKey: statsHistoryKey(id, rangeSecs),
    queryFn: () => {
      const to = Math.floor(Date.now() / 1000);
      return api.get<StatsHistory>(`/instances/${id}/stats/history?from=${to - rangeSecs}&to=${to}`);
    },
    enabled: isInstanceId(id),
    refetchInterval: REFRESH_MS,
    placeholderData: keepPreviousData,
  });
}
