import type { InstallStep, UnfinishedInstall } from "../../api/modpackInstalls";
import type { Tone } from "../ui/tone";

const STOPPED_AT: Record<InstallStep, string> = {
  files: "while downloading its files",
  overrides: "before applying the pack's configuration",
  extract: "before unpacking the server pack",
  install: "while installing the server",
  build: "while building the server pack",
  done: "",
};

export function stoppedAt(step: InstallStep): string {
  return STOPPED_AT[step];
}

export function installStatus(install: UnfinishedInstall): { label: string; tone: Tone } {
  if (install.running) return { label: "Running", tone: "secondary" };
  if (install.step !== "done") return { label: "Stopped", tone: "amber" };
  return { label: `${install.files.length} missing`, tone: "amber" };
}
