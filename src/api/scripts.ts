import { api } from "./client";

export interface ScriptView {
  name: string;
  platform: "unix" | "windows";
  sha256: string;
  size: number;
  text: string;
  truncated: boolean;
  commands: string[];
  urls: string[];
  unpinned: boolean;
}

export interface ScriptReport {
  digest: string;
  scripts: ScriptView[];
}

export function fetchInstallScripts(instanceId: number): Promise<ScriptReport | null> {
  return api.get<ScriptReport | null>(`/instances/${instanceId}/install-scripts`);
}
