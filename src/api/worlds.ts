import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback } from "react";
import { BASE, api } from "./client";
import { propertiesKey } from "./instances";
import { worldMapKey } from "./worldmap";

export interface LevelSummary {
  level_name: string | null;
  version: string | null;
  seed: string | null;
  last_played: number | null;
  game_mode: string | null;
  hardcore: boolean;
}

export interface WorldInfo {
  name: string;
  folders: string[];
  size_bytes: number;
  modified: number;
  active: boolean;
  level: LevelSummary | null;
}

export interface WorldList {
  active: string;
  active_exists: boolean;
  seed: string;
  worlds: WorldInfo[];
}

export interface WorldTaskStarted {
  task_id: number;
}

export type WorldAction =
  | { kind: "reset"; seed: string; backup: boolean }
  | { kind: "create"; name: string; seed: string; backup: boolean }
  | { kind: "activate"; name: string; backup: boolean }
  | { kind: "delete"; name: string; backup: boolean }
  | { kind: "import"; uploadId: string; name: string; replace: boolean; activate: boolean; backup: boolean };

export const worldsKey = (instanceId: number) => ["instances", instanceId, "worlds"] as const;

export function useWorlds(instanceId: number) {
  return useQuery({
    queryKey: worldsKey(instanceId),
    queryFn: () => api.get<WorldList>(`/instances/${instanceId}/worlds`),
  });
}

function startAction(instanceId: number, action: WorldAction): Promise<WorldTaskStarted> {
  const base = `/instances/${instanceId}/worlds`;
  switch (action.kind) {
    case "reset":
      return api.post(`${base}/reset`, { seed: action.seed, backup: action.backup });
    case "create":
      return api.post(base, { name: action.name, seed: action.seed, backup: action.backup });
    case "activate":
      return api.post(`${base}/${encodeURIComponent(action.name)}/activate`, { backup: action.backup });
    case "delete":
      return api.delete(`${base}/${encodeURIComponent(action.name)}?backup=${action.backup}`);
    case "import":
      return api.post(`${base}/import`, {
        upload_id: action.uploadId,
        name: action.name,
        replace: action.replace,
        activate: action.activate,
        backup: action.backup,
      });
  }
}

export function useWorldAction(instanceId: number) {
  return useMutation({ mutationFn: (action: WorldAction) => startAction(instanceId, action) });
}

/** A finished change moves the world, the properties that name it and the backups it took. */
export function useRefreshAfterWorldChange(instanceId: number) {
  const queryClient = useQueryClient();
  return useCallback(() => {
    for (const queryKey of [
      worldsKey(instanceId),
      ["instances", instanceId, "world"],
      ["instances", instanceId, "backups"],
      worldMapKey(instanceId),
      propertiesKey(instanceId),
    ]) {
      void queryClient.invalidateQueries({ queryKey });
    }
  }, [queryClient, instanceId]);
}

export const worldDownloadUrl = (instanceId: number, name: string) =>
  `${BASE}/instances/${instanceId}/worlds/${encodeURIComponent(name)}/download`;

const NAME_PATTERN = /^[A-Za-z0-9 ._-]+$/;
const RESERVED = new Set([
  "mods", "plugins", "config", "defaultconfigs", "libraries", "versions", "logs", "crash-reports",
  "cache", "resourcepacks", "datapacks", "kubejs", "scripts", "obsidian-map", ".fabric",
]);

/** Mirrors the server's rules, so a bad name is caught before an upload starts. */
export function worldNameProblem(name: string, taken: string[]): string | null {
  if (!name) return "Enter a name.";
  if (name.length > 64) return "Use at most 64 characters.";
  if (!NAME_PATTERN.test(name)) return "Use letters, digits, spaces, dots, dashes and underscores.";
  if (/^[. ]|[. ]$/.test(name)) return "The name cannot start or end with a dot or a space.";
  if (/_(nether|the_end)$/.test(name)) return "The name cannot end in _nether or _the_end.";
  if (RESERVED.has(name.toLowerCase()) || /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(name)) {
    return "That name is reserved for the server.";
  }
  if (taken.includes(name)) return "A world with this name already exists.";
  return null;
}

/** A folder name from an uploaded file name: `My World (1).zip` becomes `My World 1`. */
export function worldNameFromFile(fileName: string): string {
  const stem = fileName.replace(/\.zip$/i, "");
  const cleaned = stem
    .replace(/[^A-Za-z0-9 ._-]+/g, " ")
    .replace(/_(nether|the_end)$/, "")
    .replace(/\s+/g, " ")
    .replace(/^[. ]+|[. ]+$/g, "")
    .slice(0, 64);
  return cleaned || "world";
}
