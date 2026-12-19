import { cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import type { SnapshotInfo } from "../../api/backups";
import { snapshotDownloadUrl } from "../../api/backups";
import { Chip } from "../ui/Chip";
import { ConfirmButton } from "./ConfirmButton";
import { GhostButton } from "../ui/GhostButton";
import { formatBytes, formatDateTime, labelTone } from "./format";

interface SnapshotListProps {
  instanceId: number;
  snapshots: SnapshotInfo[];
  browsing: string | null;
  disabled: boolean;
  onBrowse: (snapshot: string) => void;
  onRestore: (snapshot: string) => void;
  onDelete: (snapshot: string) => void;
  onLock: (snapshot: string, locked: boolean) => void;
  offsite?: Set<string>;
  onUpload?: (snapshot: string) => void;
}

export function SnapshotList({
  instanceId,
  snapshots,
  browsing,
  disabled,
  onBrowse,
  onRestore,
  onDelete,
  onLock,
  offsite,
  onUpload,
}: SnapshotListProps) {
  return (
    <ul className="divide-y divide-line">
      {snapshots.map((snapshot) => (
        <li
          key={snapshot.id}
          className={cn("flex flex-wrap items-center gap-3 py-3", browsing === snapshot.id && "bg-raised/60")}
        >
          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex items-center gap-2">
              <span className="truncate font-mono text-xs text-ink-1">{snapshot.id.slice(0, 16)}</span>
              <Chip tone={snapshot.damaged ? "rose" : labelTone(snapshot.label)}>{snapshot.label}</Chip>
              {snapshot.locked && (
                <Chip tone="amber">
                  <Icon icon="lucide:lock" width={11} height={11} aria-hidden />
                  Locked
                </Chip>
              )}
              {offsite?.has(snapshot.id) && (
                <Chip tone="accent">
                  <Icon icon="lucide:cloud" width={11} height={11} aria-hidden />
                  Off-site
                </Chip>
              )}
            </div>
            <p className="font-mono text-[11px] text-ink-3">
              {formatDateTime(snapshot.created_at)}{" "}
              {snapshot.damaged
                ? "· Can't be restored because its index is unreadable. Delete it to free the space."
                : `· ${snapshot.file_count} files · ${formatBytes(snapshot.size_bytes)}`}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            {!snapshot.damaged && (
              <>
                <GhostButton size="sm" onPress={() => onBrowse(snapshot.id)}>
                  Browse
                </GhostButton>
                <a
                  href={snapshotDownloadUrl(instanceId, snapshot.id)}
                  download
                  className="inline-flex h-8 items-center rounded-control border border-line-strong bg-input px-3 text-sm font-medium text-ink-1 hover:bg-raised"
                >
                  Zip
                </a>
                <ConfirmButton
                  label="Restore"
                  confirmLabel="Confirm restore"
                  isDisabled={disabled}
                  onConfirm={() => onRestore(snapshot.id)}
                />
                <GhostButton
                  size="sm"
                  isDisabled={disabled}
                  onPress={() => onLock(snapshot.id, !snapshot.locked)}
                >
                  {snapshot.locked ? "Unlock" : "Lock"}
                </GhostButton>
                {onUpload && !offsite?.has(snapshot.id) && (
                  <GhostButton size="sm" isDisabled={disabled} onPress={() => onUpload(snapshot.id)}>
                    Copy off-site
                  </GhostButton>
                )}
              </>
            )}
            <ConfirmButton
              label="Delete"
              confirmLabel="Confirm delete"
              danger
              isDisabled={disabled || snapshot.locked}
              onConfirm={() => onDelete(snapshot.id)}
            />
          </div>
        </li>
      ))}
    </ul>
  );
}
