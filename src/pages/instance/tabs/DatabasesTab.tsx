import { Icon } from "@iconify-icon/react";
import { useState, type FormEvent } from "react";
import { Link } from "react-router";
import { ApiError } from "../../../api/client";
import {
  useImportDatabaseDump,
  useInstanceDatabases,
  useRemoveDatabase,
  useRotateDatabasePassword,
  useSetDatabaseLimit,
  type DatabaseLimit,
  type InstanceDatabase,
} from "../../../api/databases";
import { useCurrentUser } from "../../../api/session";
import { useTasks, type TaskView } from "../../../api/tasks";
import { CreateDatabaseModal } from "../../../components/databases/CreateDatabaseModal";
import { DatabaseCard } from "../../../components/databases/DatabaseCard";
import { ConfirmDialog } from "../../../components/files/ConfirmDialog";
import { useInstanceId } from "../../../components/instance/useInstanceId";
import { EmptyState } from "../../../components/ui/EmptyState";
import { GhostButton } from "../../../components/ui/GhostButton";
import { Panel } from "../../../components/ui/Panel";
import { PrimaryButton } from "../../../components/ui/PrimaryButton";
import { ProgressBar } from "../../../components/ui/ProgressBar";
import { FormField } from "../../account/FormField";
import { errorMessage } from "../../account/errorMessage";

const HOST_FAILED = 502;

type Pending = { kind: "rotate" | "import" | "remove"; database: InstanceDatabase } | null;

export function DatabasesTab() {
  const id = useInstanceId();
  const overview = useInstanceDatabases(id);
  const isAdmin = useCurrentUser().data?.is_admin === true;
  const rotate = useRotateDatabasePassword(id);
  const importDump = useImportDatabaseDump(id);
  const remove = useRemoveDatabase(id);
  const tasks = useTasks();
  const [creating, setCreating] = useState(false);
  const [pending, setPending] = useState<Pending>(null);
  const [taskId, setTaskId] = useState<number | null>(null);
  const [forgetting, setForgetting] = useState<InstanceDatabase | null>(null);
  const task = tasks.data?.find((item) => item.id === taskId);

  if (overview.isError) {
    return (
      <div className="px-4 sm:px-8 pb-8">
        <EmptyState icon="lucide:database-zap" title="Databases unavailable" description={overview.error.message} />
      </div>
    );
  }
  if (!overview.data) return <p className="px-4 sm:px-8 font-mono text-xs text-ink-3">LOADING DATABASES…</p>;
  const { databases, limit, hosts, dumps_available } = overview.data;
  const full = databases.length >= limit.limit;
  const noHostFree = !hosts.some((host) => host.available);

  const confirm = async () => {
    if (!pending) return;
    const { kind, database } = pending;
    if (kind === "rotate") await rotate.mutateAsync(database.id);
    if (kind === "import") setTaskId((await importDump.mutateAsync(database.id)).task_id);
    if (kind === "remove") {
      await remove.mutateAsync({ id: database.id }).catch((failure: unknown) => {
        if (isAdmin && failure instanceof ApiError && failure.status === HOST_FAILED) setForgetting(database);
        throw failure;
      });
    }
  };

  return (
    <div className="space-y-5 px-4 sm:px-8 pb-8">
      <Panel
        title={
          <span className="flex items-center gap-3">
            Databases
            <span className="font-mono text-xs font-normal text-ink-3">
              {databases.length} / {limit.limit}
            </span>
          </span>
        }
        actions={
          <PrimaryButton isDisabled={full || noHostFree} onPress={() => setCreating(true)}>
            <Icon icon="lucide:plus" width={16} height={16} />
            New database
          </PrimaryButton>
        }
      >
        <p className="mb-4 text-xs leading-relaxed text-ink-3">
          MySQL databases for plugins and mods. Put the credentials in the plugin's config.{" "}
          {dumps_available
            ? "Backups include a dump of each database, and Load dump puts a restored one back."
            : "Backups don't include databases, because mariadb-dump or mysqldump isn't installed next to the panel."}
        </p>
        {task && (
          <div className="mb-4 space-y-2">
            <p className={task.status === "failed" ? "font-mono text-xs text-rose" : "font-mono text-xs text-ink-3"}>
              {task.status === "finished" ? "DUMP LOADED" : taskText(task).toUpperCase()}
            </p>
            {task.status === "running" && <ProgressBar value={task.progress * 100} />}
          </div>
        )}
        {hosts.length === 0 ? (
          <EmptyState
            icon="lucide:database"
            title="No database hosts"
            description={
              isAdmin ? "Add a MySQL or MariaDB host in the panel settings first." : "Ask an administrator to add a database host."
            }
            action={
              isAdmin ? (
                <Link to="/settings/database-hosts" className="text-sm font-medium text-accent hover:underline">
                  Open database hosts
                </Link>
              ) : undefined
            }
          />
        ) : databases.length === 0 ? (
          <EmptyState
            icon="lucide:database"
            title="No databases yet"
            description={limit.limit === 0 ? "This server may not have databases. Ask an administrator to raise its limit." : undefined}
          />
        ) : (
          <div className="space-y-3">
            {databases.map((database) => (
              <DatabaseCard
                key={database.id}
                database={database}
                busy={pending !== null}
                onRotate={() => setPending({ kind: "rotate", database })}
                onImport={() => setPending({ kind: "import", database })}
                onRemove={() => setPending({ kind: "remove", database })}
              />
            ))}
          </div>
        )}
      </Panel>
      {isAdmin && <LimitPanel instanceId={id} limit={limit} />}
      {creating && <CreateDatabaseModal instanceId={id} hosts={hosts} onClose={() => setCreating(false)} />}
      {pending && <PendingDialog pending={pending} onConfirm={confirm} onClose={() => setPending(null)} />}
      {!pending && forgetting && (
        <ConfirmDialog
          title="Forget this database?"
          description={`The host could not remove ${forgetting.name}. Forgetting it frees the slot here, but the database and its account stay on the host until someone removes them there.`}
          confirmLabel="Forget database"
          danger
          onConfirm={() => remove.mutateAsync({ id: forgetting.id, force: true })}
          onClose={() => setForgetting(null)}
        />
      )}
    </div>
  );
}

const DIALOGS = {
  rotate: {
    title: "Set a new password?",
    body: "The old password stops working at once. Update the plugin configs that use it, then restart the server.",
    label: "Set new password",
  },
  import: {
    title: "Load the dump?",
    body: "Tables in the dump replace the ones in the database. Stop the server first, so plugins don't write in between.",
    label: "Load dump",
  },
  remove: {
    title: "Delete this database?",
    body: "The database, its data and its account are removed from the host. This cannot be undone.",
    label: "Delete database",
  },
} as const;

interface PendingDialogProps {
  pending: NonNullable<Pending>;
  onConfirm: () => Promise<void>;
  onClose: () => void;
}

function PendingDialog({ pending, onConfirm, onClose }: PendingDialogProps) {
  const dialog = DIALOGS[pending.kind];
  return (
    <ConfirmDialog
      title={dialog.title}
      description={
        <>
          <span className="font-mono text-ink-1">{pending.database.name}</span>: {dialog.body}
        </>
      }
      confirmLabel={dialog.label}
      danger={pending.kind !== "rotate"}
      onConfirm={onConfirm}
      onClose={onClose}
    />
  );
}

function LimitPanel({ instanceId, limit }: { instanceId: number; limit: DatabaseLimit }) {
  const save = useSetDatabaseLimit(instanceId);
  const [value, setValue] = useState(limit.custom ? String(limit.limit) : "");
  const [error, setError] = useState<string | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const trimmed = value.trim();
    const next = trimmed === "" ? null : Number(trimmed);
    if (next !== null && !(Number.isInteger(next) && next >= 0)) {
      setError("The limit must be a whole number, or blank for the panel default.");
      return;
    }
    setError(null);
    save.mutate(next, { onError: (failure) => setError(errorMessage(failure)) });
  };

  return (
    <Panel title="Database limit">
      <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
        <FormField
          label="Databases this server may have"
          inputMode="numeric"
          value={value}
          onChange={setValue}
          placeholder={limit.custom ? undefined : `Panel default (${limit.limit})`}
          className="max-w-72"
          description="Only administrators see this. Blank uses the panel default."
        />
        <GhostButton type="submit" isPending={save.isPending} isDisabled={save.isPending}>
          Save limit
        </GhostButton>
        {error && <p className="basis-full text-sm text-rose">{error}</p>}
      </form>
    </Panel>
  );
}

function taskText(task: TaskView): string {
  return task.status === "failed" ? (task.error ?? task.title) : task.title;
}
