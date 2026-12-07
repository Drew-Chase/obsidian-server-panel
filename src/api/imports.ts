import { api } from "./client";
import type { ScriptReport } from "./scripts";

export interface LaunchCandidate {
  label: string;
  args: string[];
}

export interface ImportAnalysis {
  draft_id: string;
  name: string | null;
  mc_version: string | null;
  loader: string | null;
  loader_version: string | null;
  launch_candidates: LaunchCandidate[];
  bootstrap: boolean;
  report: ScriptReport | null;
  missing: string[];
}

export interface ImportRequest {
  name: string | null;
  mc_version: string | null;
  loader: string | null;
  loader_version: string | null;
  launch_index: number | null;
  accept_eula: boolean;
  script_ack: string | null;
}

export const IMPORT_LOADERS = [
  { value: "vanilla", label: "Vanilla" },
  { value: "fabric", label: "Fabric" },
  { value: "quilt", label: "Quilt" },
  { value: "forge", label: "Forge" },
  { value: "neo_forge", label: "NeoForge" },
  { value: "paper", label: "Paper" },
  { value: "purpur", label: "Purpur" },
  { value: "spigot", label: "Spigot" },
] as const;

export const createImportDraft = () => api.post<{ draft_id: string }>("/imports");

export const analyzeImport = (draftId: string) =>
  api.post<ImportAnalysis>(`/imports/${encodeURIComponent(draftId)}/analyze`);

export const startImport = (draftId: string, request: ImportRequest) =>
  api.post<{ task_id: number }>(`/imports/${encodeURIComponent(draftId)}/create`, request);

export const discardImport = (draftId: string) => api.delete(`/imports/${encodeURIComponent(draftId)}`);
