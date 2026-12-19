import { useState } from "react";
import {
  deletedSnapshotDownloadUrl,
  useRemoveDeletedServer,
  type ArchivedServer,
  type SnapshotInfo,
} from "../../api/backups";
import { IMPORT_LOADERS } from "../../api/imports";
import { Chip } from "../ui/Chip";
import { GhostButton } from "../ui/GhostButton";
import { ConfirmButton } from "./ConfirmButton";
import { archivedName, formatBytes, formatDateTime, labelTone } from "./format";
import { RestoreDeletedDialog } from "./RestoreDeletedDialog";

function loaderLabel(loader: string): string {
  return IMPORT_LOADERS.find((option) => option.value === loader)?.label ?? loader.replace(/_/g, " ");
}

export function DeletedServerList({ archived }: { archived: ArchivedServer[] }) {
  const [restoring, setRestoring] = useState<{ archived: ArchivedServer; snapshot: SnapshotInfo } | null>(null);
  return (
    <>
      <ul className="divide-y divide-line">
        {archived.map((entry) => (
          <DeletedServerRow
            key={entry.key}
            archived={entry}
            onRestore={(snapshot) => setRestoring({ archived: entry, snapshot })}
          />
        ))}
      </ul>
      {restoring && (
        <RestoreDeletedDialog
          archived={restoring.archived}
          snapshot={restoring.snapshot}
          onClose={() => setRestoring(null)}
        />
      )}
    </>
  );
}

function DeletedServerRow({ archived, onRestore }: { archived: ArchivedServer; onRestore: (snapshot: SnapshotInfo) => void }) {
  const [open, setOpen] = useState(false);
  const remove = useRemoveDeletedServer();
  const server = archived.server;
  const count = archived.snapshots.length;
  return (
    <li className="space-y-3 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate text-sm font-medium text-ink-0">{archivedName(archived)}</span>
            {server?.loader && <Chip tone="secondary">{loaderLabel(server.loader)}</Chip>}
            {server?.mc_version && <Chip>MC {server.mc_version}</Chip>}
          </div>
          <p className="font-mono text-[11px] text-ink-3">
            Deleted {formatDateTime(archived.deleted_at)} · {count} {count === 1 ? "snapshot" : "snapshots"} ·{" "}
            {formatBytes(archived.stored_bytes)} on disk
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <GhostButton size="sm" onPress={() => setOpen((value) => !value)}>
            {open ? "Hide snapshots" : "Show snapshots"}
          </GhostButton>
          <ConfirmButton
            label="Delete backups"
            confirmLabel="Confirm delete"
            danger
            isDisabled={remove.isPending}
            onConfirm={() => remove.mutate(archived.key)}
          />
        </div>
      </div>
      {remove.error && <p className="text-sm text-rose">{remove.error.message}</p>}
      {open && (
        <ul className="divide-y divide-line rounded-control border border-line bg-input px-3">
          {archived.snapshots.map((snapshot) => (
            <li key={snapshot.id} className="flex flex-wrap items-center gap-3 py-2.5">
              <div className="min-w-0 flex-1 space-y-1">
                <div className="flex items-center gap-2">
                  <span className="truncate font-mono text-xs text-ink-1">{formatDateTime(snapshot.created_at)}</span>
                  <Chip tone={snapshot.damaged ? "rose" : labelTone(snapshot.label)}>{snapshot.label}</Chip>
                </div>
                <p className="font-mono text-[11px] text-ink-3">
                  {snapshot.damaged
                    ? "Can't be restored because its index is unreadable."
                    : `${snapshot.file_count} files · ${formatBytes(snapshot.size_bytes)}`}
                </p>
              </div>
              {!snapshot.damaged && (
                <div className="flex flex-wrap items-center gap-1.5">
                  <a
                    href={deletedSnapshotDownloadUrl(archived.key, snapshot.id)}
                    download
                    className="inline-flex h-8 items-center rounded-control border border-line-strong bg-input px-3 text-sm font-medium text-ink-1 hover:bg-raised"
                  >
                    Zip
                  </a>
                  <GhostButton size="sm" onPress={() => onRestore(snapshot)}>
                    Restore to new server
                  </GhostButton>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}
