import type { BackupLimits, BackupUsage } from "../../api/backupLimits";
import { formatBytes } from "./format";

const GIB = 1024 ** 3;

export interface LimitsDraft {
  count: string;
  gigabytes: string;
}

export function toLimitsDraft(limits: BackupLimits): LimitsDraft {
  return {
    count: limits.max_count === null ? "" : String(limits.max_count),
    gigabytes: limits.max_bytes === null ? "" : String(Number((limits.max_bytes / GIB).toFixed(3))),
  };
}

export function parseLimits(draft: LimitsDraft): BackupLimits | string {
  const count = draft.count.trim();
  const gigabytes = draft.gigabytes.trim();
  const maxCount = count === "" ? null : Number(count);
  const size = gigabytes === "" ? null : Number(gigabytes);
  if (maxCount !== null && !(Number.isInteger(maxCount) && maxCount >= 0 && maxCount <= 0xffff_ffff)) {
    return "The backup count limit must be a whole number.";
  }
  if (size !== null && !(Number.isFinite(size) && size >= 0)) {
    return "The backup storage limit must be a number of gigabytes.";
  }
  return { max_count: maxCount, max_bytes: size === null ? null : Math.round(size * GIB) };
}

export function isUnlimited(limits: BackupLimits): boolean {
  return limits.max_count === null && limits.max_bytes === null;
}

export function describeUsage(usage: BackupUsage, limits: BackupLimits): string {
  const count = limits.max_count === null ? `${usage.count} backups` : `${usage.count} of ${limits.max_count} backups`;
  const bytes =
    limits.max_bytes === null
      ? `${formatBytes(usage.stored_bytes)} stored`
      : `${formatBytes(usage.stored_bytes)} of ${formatBytes(limits.max_bytes)} stored`;
  return `${count} · ${bytes}`;
}

export function usageShare(usage: BackupUsage, limits: BackupLimits): number {
  const shares = [
    limits.max_count === null ? 0 : limits.max_count === 0 ? 1 : usage.count / limits.max_count,
    limits.max_bytes === null ? 0 : limits.max_bytes === 0 ? 1 : usage.stored_bytes / limits.max_bytes,
  ];
  return Math.min(1, Math.max(...shares));
}
