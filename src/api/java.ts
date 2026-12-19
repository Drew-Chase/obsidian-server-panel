import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { isBedrock, type LoaderKind } from "./loaders";

export type JavaSource = "piston" | "system";

export interface JavaRuntime {
  id: number;
  source: JavaSource;
  component: string | null;
  version: string;
  path: string;
  arch: string;
  installed_at: string;
}

export interface TaskStarted {
  task_id: number;
}

export const JAVA_COMPONENTS = [
  "java-runtime-alpha",
  "java-runtime-beta",
  "java-runtime-gamma",
  "java-runtime-delta",
  "java-runtime-gamma-snapshot",
  "java-runtime-epsilon",
  "jre-legacy",
] as const;

export const javaKey = ["java"] as const;

export function useJavaRuntimes() {
  return useQuery({
    queryKey: javaKey,
    queryFn: () => api.get<JavaRuntime[]>("/java"),
  });
}

export function useInstallJava() {
  return useMutation({
    mutationFn: (component: string) => api.post<TaskStarted>("/java/install", { component }),
  });
}

export function useDetectJava() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.post<JavaRuntime[]>("/java/detect"),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: javaKey }),
  });
}

export function useRemoveJava() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => api.delete(`/java/${id}`),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: javaKey }),
  });
}

export interface AvailableJava {
  component: string;
  version: string;
  installed: boolean;
}

export function useAvailableJava() {
  return useQuery({
    queryKey: [...javaKey, "available"],
    queryFn: () => api.get<AvailableJava[]>("/java/available"),
    staleTime: 60 * 60 * 1000,
  });
}

export interface JavaRequirement {
  component: string;
  major_version: number;
}

/** A proxy's version is its own, so `loader` must be passed for one; without it the version is read as a Minecraft version. */
export function useJavaRequirement(mcVersion: string | null, loader: LoaderKind | null = null) {
  const params = new URLSearchParams({ mc_version: mcVersion ?? "" });
  if (loader) params.set("loader", loader);
  return useQuery({
    queryKey: [...javaKey, "requirement", mcVersion, loader],
    queryFn: () => api.get<JavaRequirement>(`/java/requirement?${params}`),
    enabled: mcVersion !== null && mcVersion !== "" && !isBedrock(loader),
    staleTime: Infinity,
  });
}

export type StartupPresetId = "aikar" | "generational_zgc" | "low_memory";

export interface StartupPreset {
  id: StartupPresetId;
  label: string;
  description: string;
  args: string;
  available: boolean;
  unavailable_reason: string | null;
  recommended: boolean;
  pin_memory: boolean;
}

export interface StartupPresetSource {
  runtimeId: number | null;
  component: string | null;
  mcVersion: string | null;
  loader?: LoaderKind | null;
}

export function useStartupPresets(source: StartupPresetSource, memoryMaxMb: number) {
  const params = new URLSearchParams({ memory_max_mb: String(memoryMaxMb) });
  if (source.runtimeId !== null) params.set("runtime_id", String(source.runtimeId));
  if (source.component) params.set("component", source.component);
  if (source.mcVersion) params.set("mc_version", source.mcVersion);
  if (source.loader) params.set("loader", source.loader);
  const hasSource = source.runtimeId !== null || !!source.component || !!source.mcVersion;
  return useQuery({
    queryKey: [...javaKey, "startup-presets", params.toString()],
    queryFn: () => api.get<StartupPreset[]>(`/java/startup-presets?${params}`),
    enabled: hasSource && Number.isInteger(memoryMaxMb) && memoryMaxMb > 0,
    staleTime: 5 * 60 * 1000,
    retry: false,
    placeholderData: (previous) => previous,
  });
}
