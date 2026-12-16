import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import {
  databaseCopyUrl,
  useCancelDatabaseRestore,
  useCreateDatabaseCopy,
  useDatabase,
  useRestoreDatabaseCopy,
  type DatabaseCopy,
  type DatabaseCopyKind,
} from "../../api/database";
import { useHealth } from "../../api/session";
import { waitForPanel } from "../../api/updates";
import { formatBytes } from "../../components/backups/format";
import { ConfirmDialog } from "../../components/files/ConfirmDialog";
import { Chip } from "../../components/ui/Chip";
import { GhostButton } from "../../components/ui/GhostButton";
import { Panel } from "../../components/ui/Panel";
import type { Tone } from "../../components/ui/tone";
import { Feedback } from "../account/Feedback";
import { errorMessage } from "../account/errorMessage";

const KINDS: Record<DatabaseCopyKind, { label: string; tone: Tone }> = {
  daily: { label: "Daily", tone: "neutral" },
  manual: { label: "Manual", tone: "accent" },
  "before-update": { label: "Before update", tone: "secondary" },
  "before-restore": { label: "Before restore", tone: "amber" },
};

const RESTART_TIMEOUT_MESSAGE = "The panel did not come back within 60 seconds. Check that it is running, then refresh the page.";

export function DatabaseSettings() {
  const database = useDatabase();
  const health = useHealth();
  const create = useCreateDatabaseCopy();
  const restore = useRestoreDatabaseCopy();
  const cancel = useCancelDatabaseRestore();
  const [chosen, setChosen] = useState<DatabaseCopy | null>(null);
  const [restarting, setRestarting] = useState(false);
  const [timedOut, setTimedOut] = useState(false);
  const failure = create.error ?? cancel.error ?? database.error;
  const copies = database.data?.copies ?? [];

  const confirmRestore = async (copy: DatabaseCopy) => {
    const result = await restore.mutateAsync(copy.name);
    if (!result.restarting) return;
    setTimedOut(false);
    setRestarting(true);
    void waitForPanel(health.data?.version ?? "").then((back) => {
      if (back) window.location.reload();
      setRestarting(false);
      setTimedOut(!back);
    });
  };

  return (
    <>
      <Panel
        title="Panel database"
        actions={
          <GhostButton size="sm" isPending={create.isPending} onPress={() => create.mutate()}>
            <Icon icon="lucide:copy-plus" width={14} height={14} />
            Copy now
          </GhostButton>
        }
      >
        <p className="text-xs leading-relaxed text-ink-3">
          The database holds accounts, server settings, schedules and sharing. It is copied every day and before each update. Copies
          contain password hashes, so keep downloads private. To use one on another machine, also keep{" "}
          <code className="font-mono text-ink-2">secret.key</code> from the data directory.
        </p>
        <div className="mt-4 empty:hidden">
          <Feedback
            error={timedOut ? RESTART_TIMEOUT_MESSAGE : failure ? errorMessage(failure) : null}
            saved={restarting ? "Restoring. The panel is restarting…" : null}
          />
        </div>
        {database.data?.restore_pending && !restarting && (
          <div className="mt-4 flex flex-wrap items-center justify-between gap-3 rounded-control border border-amber/30 bg-amber/10 p-3">
            <p className="text-sm text-ink-1">A copy is waiting to be restored. Restart the panel to finish.</p>
            <GhostButton size="sm" isPending={cancel.isPending} onPress={() => cancel.mutate()}>
              Keep the current database
            </GhostButton>
          </div>
        )}
        {database.isSuccess && copies.length === 0 && <p className="mt-4 text-sm text-ink-3">There are no copies yet.</p>}
        <ul className="mt-4 divide-y divide-line">
          {copies.map((copy) => (
            <li key={copy.name} className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3">
              <div className="min-w-0 flex-1">
                <p className="text-sm text-ink-1">{new Date(copy.created_at).toLocaleString()}</p>
                <p className="font-mono text-xs text-ink-3">{formatBytes(copy.size)}</p>
              </div>
              <Chip tone={KINDS[copy.kind].tone}>{KINDS[copy.kind].label}</Chip>
              <div className="flex items-center gap-2">
                <a
                  href={databaseCopyUrl(copy.name)}
                  download
                  className="rounded-control px-3 py-1.5 text-xs font-medium text-ink-1 hover:bg-raised"
                >
                  Download
                </a>
                <GhostButton size="sm" isDisabled={restarting} onPress={() => setChosen(copy)}>
                  Restore
                </GhostButton>
              </div>
            </li>
          ))}
        </ul>
      </Panel>
      {chosen && (
        <ConfirmDialog
          title="Restore this copy?"
          description={`Accounts, passwords, API tokens, server settings and schedules go back to ${new Date(chosen.created_at).toLocaleString()}. Servers created since then stay on disk but disappear from the panel. Everyone has to sign in again. The current database is kept as a copy, and world files are not touched.`}
          confirmLabel="Restore and restart"
          danger
          onConfirm={() => confirmRestore(chosen)}
          onClose={() => setChosen(null)}
        />
      )}
    </>
  );
}
