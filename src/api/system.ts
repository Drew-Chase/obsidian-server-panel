import { useQuery } from "@tanstack/react-query";
import { api } from "./client";

export interface MemoryLimits {
  total_mb: number;
  usable_mb: number;
  recommended_mb: number;
}

export function useMemoryLimits() {
  return useQuery({
    queryKey: ["system", "memory"],
    queryFn: () => api.get<MemoryLimits>("/system/memory"),
    staleTime: Infinity,
  });
}

export function useNextPort(enabled: boolean) {
  return useQuery({
    queryKey: ["instances", "next-port"],
    queryFn: () => api.get<{ port: number }>("/instances/next-port"),
    enabled,
    staleTime: 0,
  });
}

export interface MemoryAdvice {
  severity: "info" | "warning" | "error";
  code: string;
  message: string;
}

export function useMemoryAdvice(memoryMaxMb: number, instanceId?: number) {
  const params = new URLSearchParams({ memory_max_mb: String(memoryMaxMb) });
  if (instanceId !== undefined) params.set("instance_id", String(instanceId));
  return useQuery({
    queryKey: ["system", "memory-advice", params.toString()],
    queryFn: () => api.get<MemoryAdvice[]>(`/system/memory-advice?${params}`),
    enabled: Number.isInteger(memoryMaxMb) && memoryMaxMb > 0,
    staleTime: 30_000,
    placeholderData: (previous) => previous,
  });
}
