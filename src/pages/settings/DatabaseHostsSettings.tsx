import { Icon } from "@iconify-icon/react";
import { useState, type FormEvent } from "react";
import {
  useCheckDatabaseHost,
  useDatabaseHosts,
  useRemoveDatabaseHost,
  useSetDefaultDatabaseLimit,
  type DatabaseHost,
  type DefaultLimit,
} from "../../api/databases";
import { HostFormModal } from "../../components/databases/HostFormModal";
import { ConfirmDialog } from "../../components/files/ConfirmDialog";
import { Chip } from "../../components/ui/Chip";
import { GhostButton } from "../../components/ui/GhostButton";
import { Panel } from "../../components/ui/Panel";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { Feedback } from "../account/Feedback";
import { FormField } from "../account/FormField";
import { errorMessage } from "../account/errorMessage";
import { useVisibility } from "../../api/hosting";

type Editing = { host: DatabaseHost | null } | null;

export function DatabaseHostsSettings() {
  const hosts = useDatabaseHosts();
  const check = useCheckDatabaseHost();
  const remove = useRemoveDatabaseHost();
  const [editing, setEditing] = useState<Editing>(null);
  const [removing, setRemoving] = useState<DatabaseHost | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { hosted } = useVisibility();

  const checkHost = (host: DatabaseHost) => {
    setNotice(null);
    setError(null);
    check.mutate(host.id, {
      onSuccess: (result) => setNotice(`${host.name} answered: ${result.version}`),
      onError: (failure) => setError(errorMessage(failure)),
    });
  };

  return (
    <>
      <Panel
        title="Database hosts"
        actions={
          <GhostButton size="sm" onPress={() => setEditing({ host: null })}>
            <Icon icon="lucide:plus" width={14} height={14} />
            Add host
          </GhostButton>
        }
      >
        <p className="text-xs leading-relaxed text-ink-3">
          MySQL or MariaDB servers that server owners can create databases on, for plugins such as LuckPerms or CoreProtect.
          Backups include the databases when <code className="font-mono text-ink-2">mariadb-dump</code> or{" "}
          <code className="font-mono text-ink-2">mysqldump</code> is installed next to the panel.
        </p>
        <div className="mt-4 empty:hidden">
          <Feedback error={error ?? (hosts.error ? errorMessage(hosts.error) : null)} saved={notice} />
        </div>
        {hosts.isSuccess && hosts.data.hosts.length === 0 && <p className="mt-4 text-sm text-ink-3">No hosts yet.</p>}
        <ul className="mt-4 divide-y divide-line">
          {hosts.data?.hosts.map((host) => (
            <li key={host.id} className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3">
              <div className="min-w-0 flex-1">
                <p className="text-sm text-ink-1">{host.name}</p>
                <p className="truncate font-mono text-xs text-ink-3">
                  {host.username}@{host.host}:{host.port}
                  {host.public_host ? ` · public ${host.public_host}` : ""}
                </p>
              </div>
              {host.managed && <Chip tone="secondary">{hosted ? "Hosting provider" : "Environment"}</Chip>}
              <Chip>
                {host.databases}
                {host.max_databases === null ? "" : ` / ${host.max_databases}`} DBs
              </Chip>
              <div className="flex items-center gap-2">
                <GhostButton size="sm" isDisabled={check.isPending} onPress={() => checkHost(host)}>
                  Test
                </GhostButton>
                {!host.managed && (
                  <>
                    <GhostButton size="sm" onPress={() => setEditing({ host })}>
                      Edit
                    </GhostButton>
                    <GhostButton size="sm" className="text-rose" onPress={() => setRemoving(host)}>
                      Remove
                    </GhostButton>
                  </>
                )}
              </div>
            </li>
          ))}
        </ul>
        {hosts.data && <DefaultLimitForm current={hosts.data.default_limit} />}
      </Panel>
      {editing && <HostFormModal host={editing.host} onClose={() => setEditing(null)} />}
      {removing && (
        <ConfirmDialog
          title={`Remove ${removing.name}?`}
          description="The panel forgets this host. Nothing on the host itself is changed. Hosts that still hold databases can't be removed."
          confirmLabel="Remove host"
          danger
          onConfirm={() => remove.mutateAsync(removing.id)}
          onClose={() => setRemoving(null)}
        />
      )}
    </>
  );
}

function DefaultLimitForm({ current }: { current: DefaultLimit }) {
  const save = useSetDefaultDatabaseLimit();
  const [value, setValue] = useState(String(current.limit));
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const locked = current.source === "env";

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const limit = Number(value);
    if (!(Number.isInteger(limit) && limit >= 0)) {
      setError("The limit must be a whole number.");
      return;
    }
    setError(null);
    setSaved(false);
    save.mutate(limit, { onSuccess: () => setSaved(true), onError: (failure) => setError(errorMessage(failure)) });
  };

  return (
    <form onSubmit={submit} className="mt-6 flex flex-wrap items-end gap-3 border-t border-line pt-5">
      <FormField
        label="Databases per server"
        inputMode="numeric"
        value={value}
        onChange={setValue}
        isDisabled={locked}
        className="max-w-60"
        description={
          locked ? "Set by OBSIDIAN_DATABASE_LIMIT, so it is read-only here." : "Administrators can change it for each server."
        }
      />
      {!locked && (
        <PrimaryButton type="submit" isPending={save.isPending} isDisabled={save.isPending}>
          Save limit
        </PrimaryButton>
      )}
      <div className="basis-full empty:hidden">
        <Feedback error={error} saved={saved ? "Default limit saved." : null} />
      </div>
    </form>
  );
}
