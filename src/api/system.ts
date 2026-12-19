import { useQuery } from "@tanstack/react-query";
import { api } from "./client";
import { REFRESH_MS } from "./polling";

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

export type DiskLevel = "ok" | "low" | "critical";

export interface DiskVolume {
  id: string;
  total_bytes: number;
  available_bytes: number;
  reserve_bytes: number;
  level: DiskLevel;
  holds: string[];
  path: string | null;
}

export interface InstanceDisk {
  id: number;
  bytes: number;
  backup_bytes: number | null;
}

export interface DiskView {
  warn_gb: number;
  volumes: DiskVolume[];
  instances: InstanceDisk[];
}

export function useDiskUsage() {
  return useQuery({
    queryKey: ["system", "disk"],
    queryFn: () => api.get<DiskView>("/system/disk"),
    refetchInterval: REFRESH_MS.slow,
    staleTime: REFRESH_MS.slow,
  });
}

export function useInstanceDisk(id: number): InstanceDisk | undefined {
  const { data } = useDiskUsage();
  return data?.instances.find((entry) => entry.id === id);
}

/** How servers started from now on are confined to their own folder (Linux Landlock). */
export interface IsolationView {
  platform_supported: boolean;
  enabled: boolean;
  landlock_abi: number;
  filesystem: boolean;
  tcp_bind: boolean;
  signals: boolean;
  unix_sockets: boolean;
}

export function useIsolation() {
  return useQuery({
    queryKey: ["system", "isolation"],
    queryFn: () => api.get<IsolationView>("/system/isolation"),
    staleTime: Infinity,
  });
}
