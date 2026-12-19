import { Icon } from "@iconify-icon/react";
import { cn } from "@heroui/react";
import { holdsLabel, usedPercent, worstVolume } from "../../api/disk";
import { useDiskUsage, type DiskLevel } from "../../api/system";
import { formatBytes } from "../../components/backups/format";
import { GlassCard } from "../../components/ui/GlassCard";

const LEVEL_TEXT: Record<DiskLevel, string> = { ok: "text-ink-0", low: "text-amber", critical: "text-rose" };
const LEVEL_BAR: Record<DiskLevel, string> = { ok: "bg-accent", low: "bg-amber", critical: "bg-rose" };

export function DiskTile() {
  const volume = worstVolume(useDiskUsage().data?.volumes ?? []);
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
  const volume = worstVolume(useDiskUsage().data?.volumes ?? []);
  if (!volume || volume.level === "ok") return null;
  const critical = volume.level === "critical";
  return (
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
  );
}
