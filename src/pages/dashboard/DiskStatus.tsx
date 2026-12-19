import { Icon } from "@iconify-icon/react";
import { cn } from "@heroui/react";
import { holdsLabel, usedPercent, worstVolume } from "../../api/disk";
import { useDiskUsage, type DiskLevel, type QuotaView } from "../../api/system";
import { fullestQuota, quotaShare } from "../../components/hosting/limits";
import { formatBytes } from "../../components/backups/format";
import { GlassCard } from "../../components/ui/GlassCard";

const LEVEL_TEXT: Record<DiskLevel, string> = { ok: "text-ink-0", low: "text-amber", critical: "text-rose" };
const LEVEL_BAR: Record<DiskLevel, string> = { ok: "bg-accent", low: "bg-amber", critical: "bg-rose" };
const QUOTA_LOW = 0.9;
const LEVEL_RANK: Record<DiskLevel, number> = { ok: 0, low: 1, critical: 2 };

function quotaLevel(quota: QuotaView): DiskLevel {
  const share = quotaShare(quota);
  return share >= 1 ? "critical" : share >= QUOTA_LOW ? "low" : "ok";
}

function QuotaTile({ quota }: { quota: QuotaView }) {
  const level = quotaLevel(quota);
  const share = quotaShare(quota) * 100;
  return (
    <GlassCard className="p-5">
      <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Disk quota</p>
      <p className={cn("mt-2 text-3xl font-semibold tracking-tight", LEVEL_TEXT[level])}>
        {formatBytes(Math.max(0, quota.limit_bytes - quota.used_bytes))}
      </p>
      <div
        role="progressbar"
        aria-label="Disk quota used"
        aria-valuenow={Math.round(share)}
        aria-valuemin={0}
        aria-valuemax={100}
        className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-raised"
      >
        <div className={cn("h-full rounded-full", LEVEL_BAR[level])} style={{ width: `${share}%` }} />
      </div>
      <p className="mt-1 truncate text-xs text-ink-4" title={quota.label}>
        free of {formatBytes(quota.limit_bytes)} · {quota.label}
      </p>
    </GlassCard>
  );
}

export function DiskTile() {
  const disk = useDiskUsage().data;
  const quota = fullestQuota(disk?.quotas ?? []);
  const volume = worstVolume(disk?.volumes ?? []);
  if (quota && (!volume || LEVEL_RANK[quotaLevel(quota)] >= LEVEL_RANK[volume.level])) return <QuotaTile quota={quota} />;
  if (!volume) {
    return (
      <GlassCard className="p-5">
        <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Disk free</p>
        <p className="mt-2 text-3xl font-semibold tracking-tight text-ink-4">—</p>
      </GlassCard>
    );
  }
  return (
    <GlassCard className="p-5">
      <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Disk free</p>
      <p className={cn("mt-2 text-3xl font-semibold tracking-tight", LEVEL_TEXT[volume.level])}>
        {formatBytes(volume.available_bytes)}
      </p>
      <div
        role="progressbar"
        aria-label="Disk used"
        aria-valuenow={Math.round(usedPercent(volume))}
        aria-valuemin={0}
        aria-valuemax={100}
        className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-raised"
      >
        <div className={cn("h-full rounded-full", LEVEL_BAR[volume.level])} style={{ width: `${usedPercent(volume)}%` }} />
      </div>
      <p className="mt-1 text-xs text-ink-4">
        of {formatBytes(volume.total_bytes)} · {holdsLabel(volume)}
      </p>
    </GlassCard>
  );
}

export function DiskBanner() {
  const disk = useDiskUsage().data;
  const quota = fullestQuota(disk?.quotas ?? []);
  const volume = worstVolume(disk?.volumes ?? []);
  const quotaBanner = quota && quotaLevel(quota) !== "ok" ? <QuotaBanner quota={quota} /> : null;
  if (!volume || volume.level === "ok") return quotaBanner;
  const critical = volume.level === "critical";
  return (
    <>
      {quotaBanner}
      <div
        role="alert"
        className={cn(
          "flex items-start gap-3 rounded-panel border bg-panel px-4 py-3 text-sm text-ink-2",
          critical ? "border-rose/40" : "border-amber/40",
        )}
      >
        <Icon
          icon="lucide:hard-drive"
          width={18}
          height={18}
          className={cn("mt-px shrink-0", critical ? "text-rose" : "text-amber")}
        />
        <p>
          <span className="font-semibold text-ink-0">
            {critical ? "Disk space is critically low." : "Disk space is running low."}
          </span>{" "}
          Only {formatBytes(volume.available_bytes)} of {formatBytes(volume.total_bytes)} is free on the disk that holds{" "}
          {holdsLabel(volume)}.
          {critical
            ? ` New backups, uploads and installs are refused until space is freed. ${formatBytes(volume.reserve_bytes)} is kept free for running servers.`
            : " Free some space before backups, uploads or installs start failing."}
        </p>
      </div>
    </>
  );
}

function QuotaBanner({ quota }: { quota: QuotaView }) {
  const full = quotaLevel(quota) === "critical";
  return (
    <div
      role="alert"
      className={cn(
        "flex items-start gap-3 rounded-panel border bg-panel px-4 py-3 text-sm text-ink-2",
        full ? "border-rose/40" : "border-amber/40",
      )}
    >
      <Icon icon="lucide:hard-drive" width={18} height={18} className={cn("mt-px shrink-0", full ? "text-rose" : "text-amber")} />
      <p>
        <span className="font-semibold text-ink-0">{full ? "The disk quota is full." : "The disk quota is almost full."}</span>{" "}
        {formatBytes(quota.used_bytes)} of {formatBytes(quota.limit_bytes)} is used by {quota.label}, backups included.
        {full
          ? " Uploads, installs and backups are refused until files or backups are removed."
          : " Remove old backups or files before uploads, installs and backups start failing."}
      </p>
    </div>
  );
}
