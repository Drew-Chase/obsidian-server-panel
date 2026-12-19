import type { DiskLevel, DiskVolume } from "./system";

const RANK: Record<DiskLevel, number> = { ok: 0, low: 1, critical: 2 };

export function worstVolume(volumes: DiskVolume[]): DiskVolume | undefined {
  return volumes.reduce<DiskVolume | undefined>((worst, volume) => {
    if (!worst) return volume;
    if (RANK[volume.level] !== RANK[worst.level]) return RANK[volume.level] > RANK[worst.level] ? volume : worst;
    return volume.available_bytes < worst.available_bytes ? volume : worst;
  }, undefined);
}

export function usedPercent(volume: DiskVolume): number {
  if (volume.total_bytes <= 0) return 0;
  return ((volume.total_bytes - volume.available_bytes) / volume.total_bytes) * 100;
}

export function holdsLabel(volume: DiskVolume): string {
  const names: Record<string, string> = { data: "panel data", instances: "servers", backups: "backups" };
  return volume.holds.map((hold) => names[hold] ?? hold).join(", ");
}
