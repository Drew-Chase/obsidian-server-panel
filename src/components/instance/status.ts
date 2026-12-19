import type { InstanceStatus, RunState } from "../../api/instances";
import type { Tone } from "../ui/tone";

const LABEL: Record<RunState, string> = {
  starting: "Starting",
  running: "Running",
  stopping: "Stopping",
  stopped: "Stopped",
  crashed: "Crashed",
};

const TONE: Record<RunState, Tone> = {
  starting: "amber",
  running: "green",
  stopping: "amber",
  stopped: "neutral",
  crashed: "rose",
};

export function isSleeping(status: InstanceStatus): boolean {
  return status.sleeping === true && !isActive(status);
}

export function statusLabel(status: InstanceStatus): string {
  if (status.installing) return "Installing";
  return isSleeping(status) ? "Sleeping" : LABEL[status.state];
}

export function statusTone(status: InstanceStatus): Tone {
  if (status.installing) return "amber";
  return isSleeping(status) ? "secondary" : TONE[status.state];
}

export function isRunning(status: InstanceStatus): boolean {
  return status.state === "running";
}

export function isTransitioning(status: InstanceStatus): boolean {
  return status.installing || status.state === "starting" || status.state === "stopping";
}

export function isPulsing(status: InstanceStatus): boolean {
  return isRunning(status) || isTransitioning(status);
}

export function isActive(status: InstanceStatus): boolean {
  return status.state === "starting" || status.state === "running" || status.state === "stopping";
}
