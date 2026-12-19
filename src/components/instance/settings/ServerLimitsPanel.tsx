import { useState, type FormEvent } from "react";
import { useSetInstanceLimits } from "../../../api/hosting";
import type { InstanceView } from "../../../api/instances";
import { useCurrentUser } from "../../../api/session";
import { Feedback } from "../../../pages/account/Feedback";
import { errorMessage } from "../../../pages/account/errorMessage";
import { parseResourceLimits, sameLimits, toResourceDraft } from "../../hosting/limits";
import { ResourceLimitFields } from "../../hosting/ResourceLimitFields";
import { Panel } from "../../ui/Panel";
import { PrimaryButton } from "../../ui/PrimaryButton";

export function ServerLimitsPanel({ view }: { view: InstanceView }) {
  const me = useCurrentUser();
  if (me.data?.is_admin !== true) return null;
  return <LimitsForm view={view} />;
}

function LimitsForm({ view }: { view: InstanceView }) {
  const stored = { memory_limit_mb: view.memory_limit_mb, disk_limit_gb: view.disk_limit_gb };
  const save = useSetInstanceLimits(view.id);
  const [draft, setDraft] = useState(() => toResourceDraft(stored));
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const parsed = parseResourceLimits(draft);
  const dirty = typeof parsed === "string" || !sameLimits(parsed, stored);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setSaved(false);
    if (typeof parsed === "string") {
      setError(parsed);
      return;
    }
    setError(null);
    save.mutate(parsed, { onSuccess: () => setSaved(true), onError: (failure) => setError(errorMessage(failure)) });
  };

  return (
    <Panel title="Resource limits">
      <form onSubmit={submit} className="space-y-4">
        <p className="text-xs leading-relaxed text-ink-3">
          Only administrators see these. They apply on top of the owner&apos;s limits and any panel-wide limit, whichever is lowest.
        </p>
        <ResourceLimitFields
          draft={draft}
          onChange={setDraft}
          isDisabled={save.isPending}
          memoryDescription="The largest maximum memory this server may be given. Applies from its next start."
          diskDescription="What the server folder and its backups may hold together. Blank for no limit."
        />
        <Feedback error={error} saved={saved ? "Limits saved." : null} />
        <PrimaryButton type="submit" isPending={save.isPending} isDisabled={!dirty}>
          Save limits
        </PrimaryButton>
      </form>
    </Panel>
  );
}
