import type { ResourceLimits } from "../../api/hosting";

/** The panel's own ceiling for a limit, in megabytes or gigabytes. */
export const MAX_LIMIT = 16 * 1024 * 1024;

export interface ResourceLimitsDraft {
  memoryMb: string;
  diskGb: string;
}

export function toResourceDraft(limits: ResourceLimits): ResourceLimitsDraft {
  return {
    memoryMb: limits.memory_limit_mb === null ? "" : String(limits.memory_limit_mb),
    diskGb: limits.disk_limit_gb === null ? "" : String(limits.disk_limit_gb),
  };
}

function parseOne(value: string): number | null | undefined {
  const trimmed = value.trim();
  if (trimmed === "") return null;
  const parsed = Number(trimmed);
  return Number.isInteger(parsed) && parsed >= 1 && parsed <= MAX_LIMIT ? parsed : undefined;
}

/** The limits to store, or why they cannot be. Blank means no limit. */
export function parseResourceLimits(draft: ResourceLimitsDraft): ResourceLimits | string {
  const memory = parseOne(draft.memoryMb);
  if (memory === undefined) return "The memory limit must be a whole number of megabytes, at least 1, or blank for none.";
  const disk = parseOne(draft.diskGb);
  if (disk === undefined) return "The disk limit must be a whole number of gigabytes, at least 1, or blank for none.";
  return { memory_limit_mb: memory, disk_limit_gb: disk };
}

export function sameLimits(a: ResourceLimits, b: ResourceLimits): boolean {
  return a.memory_limit_mb === b.memory_limit_mb && a.disk_limit_gb === b.disk_limit_gb;
}

/** How full a quota is, from 0 to 1. */
export function quotaShare(quota: { used_bytes: number; limit_bytes: number }): number {
  if (quota.limit_bytes <= 0) return 1;
  return Math.min(1, quota.used_bytes / quota.limit_bytes);
}

/** The quota closest to full, which is the one that refuses writes first. */
export function fullestQuota<T extends { used_bytes: number; limit_bytes: number }>(quotas: T[]): T | undefined {
  return quotas.reduce<T | undefined>((fullest, quota) => (!fullest || quotaShare(quota) > quotaShare(fullest) ? quota : fullest), undefined);
}
