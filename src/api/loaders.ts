import { useQuery } from "@tanstack/react-query";
import { api } from "./client";

export type LoaderKind =
  | "vanilla"
  | "fabric"
  | "quilt"
  | "forge"
  | "neo_forge"
  | "paper"
  | "purpur"
  | "folia"
  | "spigot"
  | "craft_bukkit"
  | "velocity"
  | "waterfall"
  | "bungee_cord"
  | "bedrock"
  | "custom";

export const PROXY_LOADERS: readonly LoaderKind[] = ["velocity", "waterfall", "bungee_cord"];

/** A proxy forwards players to game servers. Its version is its own, and it has no world or server.properties. */
export function isProxy(kind: LoaderKind | null | undefined): boolean {
  return kind != null && PROXY_LOADERS.includes(kind);
}

/** Bedrock Dedicated Server is a native program: no Java, mods, plugins, RCON or world map, and its game port is UDP. */
export function isBedrock(kind: LoaderKind | null | undefined): boolean {
  return kind === "bedrock";
}

export const loaderKindsKey = ["loaders"] as const;

export function useLoaderKinds() {
  return useQuery({
    queryKey: loaderKindsKey,
    queryFn: () => api.get<LoaderKind[]>("/loaders"),
    staleTime: Infinity,
  });
}

export function useMinecraftVersions(kind: LoaderKind | null, includeSnapshots = false) {
  return useQuery({
    queryKey: ["loaders", kind, "minecraft-versions", includeSnapshots],
    queryFn: () => api.get<string[]>(`/loaders/${kind}/versions${includeSnapshots ? "?include_snapshots=true" : ""}`),
    enabled: kind !== null,
    staleTime: Infinity,
  });
}

export interface UnavailableVersion {
  version: string;
  reason: string;
}

/** The listed versions that cannot be installed, such as releases Mojang never published a server for. */
export function useUnavailableVersions(kind: LoaderKind | null) {
  return useQuery({
    queryKey: ["loaders", kind, "unavailable"],
    queryFn: () => api.get<UnavailableVersion[]>(`/loaders/${kind}/unavailable`),
    enabled: kind !== null,
    staleTime: Infinity,
  });
}

export interface LoaderBuild {
  version: string;
  stable: boolean;
}

export function useLoaderBuilds(kind: LoaderKind | null, mcVersion: string | null) {
  return useQuery({
    queryKey: ["loaders", kind, "builds", mcVersion],
    queryFn: () => api.get<LoaderBuild[]>(`/loaders/${kind}/builds/${encodeURIComponent(mcVersion ?? "")}`),
    enabled: kind !== null && mcVersion !== null,
    staleTime: Infinity,
  });
}

/** An empty build resolves to the newest stable one, so it is only ambiguous when every build is unstable. */
export function useBuildChoiceRequired(kind: LoaderKind | null, mcVersion: string | null, chosen: string | null) {
  const { data } = useLoaderBuilds(kind, mcVersion);
  return chosen === null && data !== undefined && data.length > 0 && !data.some((build) => build.stable);
}
