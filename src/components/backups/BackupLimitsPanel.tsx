import { useState, type FormEvent } from "react";
import { useBackupQuota, useSaveServerBackupLimits, type BackupLimits, type BackupUsage } from "../../api/backupLimits";
import { useCurrentUser } from "../../api/session";
import { mergeEdits } from "../ui/mergeEdits";
import { Panel } from "../ui/Panel";
import { PrimaryButton } from "../ui/PrimaryButton";
import { ProgressBar } from "../ui/ProgressBar";
import { LimitFields } from "./LimitFields";
import { describeUsage, isUnlimited, parseLimits, toLimitsDraft, usageShare } from "./limits";

interface BackupLimitsPanelProps {
  instanceId: number;
}

export function BackupLimitsPanel({ instanceId }: BackupLimitsPanelProps) {
  const quota = useBackupQuota(instanceId);
  const user = useCurrentUser();
  const isAdmin = user.data?.is_admin === true;
  if (!quota.data) return null;
  const { server, server_usage, owner, owner_usage } = quota.data;
  if (!isAdmin && isUnlimited(server) && isUnlimited(owner)) return null;

  return (
    <Panel title="Backup limits">
      <div className="space-y-4">
        <UsageLine title="This server" usage={server_usage} limits={server} />
        {owner_usage && !isUnlimited(owner) && <UsageLine title="All of the owner's servers" usage={owner_usage} limits={owner} />}
        <p className="text-xs text-ink-3">
          When a limit is reached, scheduled backups remove the oldest unlocked backup of this server to make room, and
          other backups are refused. Locked backups are never removed. Backups taken before a restore do not count
          towards the number of backups.
        </p>
        {isAdmin && <ServerLimitsForm instanceId={instanceId} limits={server} />}
      </div>
    </Panel>
  );
}

function UsageLine({ title, usage, limits }: { title: string; usage: BackupUsage; limits: BackupLimits }) {
  const share = usageShare(usage, limits);
  return (
    <div className="space-y-1.5">
      <p className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="text-sm font-medium text-ink-1">{title}</span>
        <span className={share >= 1 ? "font-mono text-xs text-rose" : "font-mono text-xs text-ink-3"}>
          {describeUsage(usage, limits).toUpperCase()}
        </span>
      </p>
      {!isUnlimited(limits) && <ProgressBar value={share * 100} />}
    </div>
  );
}

function ServerLimitsForm({ instanceId, limits }: { instanceId: number; limits: BackupLimits }) {
  const save = useSaveServerBackupLimits(instanceId);
  const server = toLimitsDraft(limits);
  const [draft, setDraft] = useState(server);
  const [base, setBase] = useState(server);
  const [error, setError] = useState<string | null>(null);
  if (JSON.stringify(server) !== JSON.stringify(base)) {
    setBase(server);
    setDraft((current) => mergeEdits(base, current, server));
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const parsed = parseLimits(draft);
    if (typeof parsed === "string") {
      setError(parsed);
      return;
    }
    setError(null);
    save.mutate(parsed, { onSuccess: (saved) => setDraft(toLimitsDraft(saved.server)) });
  };

  const failure = error ?? save.error?.message;
  return (
    <form onSubmit={submit} className="space-y-3 border-t border-line pt-4">
      <LimitFields
        draft={draft}
        onChange={setDraft}
        isDisabled={save.isPending}
        countDescription="Leave blank for no limit."
        sizeDescription="Space on disk after deduplication. Leave blank for no limit."
      />
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          {failure && <p className="text-sm text-rose">{failure}</p>}
          {save.isSuccess && !save.isPending && !failure && <p className="text-sm text-green">Limits saved</p>}
        </div>
        <PrimaryButton type="submit" isDisabled={save.isPending}>
          Save limits
        </PrimaryButton>
      </div>
    </form>
  );
}
