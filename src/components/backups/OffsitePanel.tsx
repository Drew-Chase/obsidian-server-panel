import type { BackupStarted } from "../../api/backups";
import {
  useDeleteOffsite,
  usePullOffsite,
  useRefreshOffsite,
  useRestoreOffsite,
  type OffsiteListing,
  type OffsiteSnapshot,
} from "../../api/offsite";
import { Chip } from "../ui/Chip";
import { GhostButton } from "../ui/GhostButton";
import { Panel } from "../ui/Panel";
import { ConfirmButton } from "./ConfirmButton";
import { formatBytes, formatDateTime, labelTone } from "./format";

interface OffsitePanelProps {
  instanceId: number;
  listing: OffsiteListing;
  locked: Set<string>;
  disabled: boolean;
  onStarted: (started: BackupStarted) => void;
}

export function OffsitePanel({ instanceId, listing, locked, disabled, onStarted }: OffsitePanelProps) {
  const refresh = useRefreshOffsite(instanceId);
  const restore = useRestoreOffsite(instanceId);
  const pull = usePullOffsite(instanceId);
  const remove = useDeleteOffsite(instanceId);
  const busy = disabled || restore.isPending || pull.isPending || remove.isPending;
  const failure = refresh.error ?? restore.error ?? pull.error ?? remove.error;

  return (
    <Panel
      title="Off-site copies"
      actions={
        <GhostButton size="sm" isPending={refresh.isPending} onPress={() => refresh.mutate()}>
          Check the bucket
        </GhostButton>
      }
    >
      <p className="mb-4 text-xs leading-relaxed text-ink-3">
        {listing.auto_upload
          ? "New manual and scheduled backups are copied to encrypted off-site storage when they finish."
          : "Copy a backup off-site from its row above. Copies are encrypted before they leave this machine."}{" "}
        A copy can be restored even after the backup is gone from this panel.
      </p>
      {listing.error && <p className="mb-3 font-mono text-xs text-amber">BUCKET UNREACHABLE · {listing.error}</p>}
      {failure && <p className="mb-3 text-sm text-rose">{failure.message}</p>}
      {listing.snapshots.length === 0 ? (
        <p className="font-mono text-xs text-ink-3">NO OFF-SITE COPIES YET</p>
      ) : (
        <ul className="divide-y divide-line">
          {listing.snapshots.map((snapshot) => (
            <OffsiteRow
              key={snapshot.id}
              snapshot={snapshot}
              locked={locked.has(snapshot.id)}
              disabled={busy}
              onRestore={() => restore.mutate(snapshot.id, { onSuccess: onStarted })}
              onPull={() => pull.mutate(snapshot.id, { onSuccess: onStarted })}
              onDelete={() => remove.mutate(snapshot.id)}
            />
          ))}
        </ul>
      )}
    </Panel>
  );
}

interface OffsiteRowProps {
  snapshot: OffsiteSnapshot;
  locked: boolean;
  disabled: boolean;
  onRestore: () => void;
  onPull: () => void;
  onDelete: () => void;
}

function OffsiteRow({ snapshot, locked, disabled, onRestore, onPull, onDelete }: OffsiteRowProps) {
  return (
    <li className="flex flex-wrap items-center gap-3 py-3">
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex items-center gap-2">
          <span className="truncate font-mono text-xs text-ink-1">{snapshot.id.slice(0, 16)}</span>
          <Chip tone={labelTone(snapshot.label)}>{snapshot.label}</Chip>
          {snapshot.local ? <Chip tone="green">Also here</Chip> : <Chip tone="amber">Off-site only</Chip>}
        </div>
        <p className="font-mono text-[11px] text-ink-3">
          {formatDateTime(snapshot.created_at)} · {snapshot.file_count} files · {formatBytes(snapshot.size_bytes)} · copied{" "}
          {formatDateTime(snapshot.uploaded_at)}
        </p>
      </div>
      <div className="flex flex-wrap items-center gap-1.5">
        <ConfirmButton label="Restore" confirmLabel="Confirm restore" isDisabled={disabled} onConfirm={onRestore} />
        {!snapshot.local && (
          <GhostButton size="sm" isDisabled={disabled} onPress={onPull}>
            Copy back
          </GhostButton>
        )}
        <ConfirmButton
          label="Delete copy"
          confirmLabel="Confirm delete"
          danger
          isDisabled={disabled || locked}
          onConfirm={onDelete}
        />
      </div>
    </li>
  );
}
