import { Button } from "@heroui/react";
import { formatDistanceToNow } from "date-fns";
import { useState, type FormEvent } from "react";
import {
  useCreateServiceToken,
  useRevokeServiceToken,
  useServiceTokens,
  type NewServiceToken,
} from "../../api/provisioning";
import { CopyButton } from "../../components/ui/CopyButton";
import { EmptyState } from "../../components/ui/EmptyState";
import { Panel } from "../../components/ui/Panel";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { Feedback } from "../account/Feedback";
import { FormField } from "../account/FormField";
import { errorMessage } from "../account/errorMessage";

function relative(iso: string | null): string {
  return iso ? formatDistanceToNow(new Date(iso), { addSuffix: true }) : "never";
}

export function ProvisioningSettings() {
  const tokens = useServiceTokens();
  const revoke = useRevokeServiceToken();
  const [created, setCreated] = useState<NewServiceToken | null>(null);

  return (
    <Panel title="Provisioning">
      <div className="space-y-6">
        <p className="text-sm text-ink-3">
          Service tokens let a billing system create accounts, set their server limits, suspend and remove them through{" "}
          <span className="font-mono text-xs text-ink-2">/api/v1/provisioning</span>. Calls can be repeated safely. See{" "}
          <a href="/api/docs" target="_blank" rel="noreferrer" className="text-accent hover:underline">
            the API docs
          </a>{" "}
          under Provisioning.
        </p>
        <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
          <div className="space-y-5">
            <CreateToken onCreated={setCreated} />
            {created && <CreatedToken token={created} onDismiss={() => setCreated(null)} />}
          </div>
          <div>
            {tokens.isPending && <div className="h-16 animate-shimmer rounded-control bg-raised" />}
            {tokens.isError && <p className="text-sm text-rose">{tokens.error.message}</p>}
            {tokens.data?.environment_token && (
              <p className="mb-3 font-mono text-[11px] text-ink-3 uppercase">
                OBSIDIAN_SERVICE_TOKEN is set and can't be revoked here
              </p>
            )}
            {tokens.data?.tokens.length === 0 && (
              <EmptyState icon="lucide:key-square" title="No service tokens" description="Create one for each billing system." className="py-10" />
            )}
            <ul className="divide-y divide-line">
              {tokens.data?.tokens.map((token) => (
                <li key={token.id} className="flex items-center justify-between gap-4 py-3">
                  <div className="min-w-0 space-y-0.5">
                    <p className="truncate text-sm font-medium text-ink-1">{token.name}</p>
                    <p className="font-mono text-[11px] text-ink-3 uppercase">
                      created {relative(token.created_at)} · used {relative(token.last_used_at)}
                    </p>
                  </div>
                  <Button
                    size="sm"
                    variant="ghost"
                    isPending={revoke.isPending && revoke.variables === token.id}
                    onPress={() => revoke.mutate(token.id)}
                    className="rounded-control text-rose"
                  >
                    Revoke
                  </Button>
                </li>
              ))}
            </ul>
          </div>
        </div>
      </div>
    </Panel>
  );
}

function CreateToken({ onCreated }: { onCreated: (token: NewServiceToken) => void }) {
  const create = useCreateServiceToken();
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    create.mutate(name.trim(), {
      onSuccess: (token) => {
        setName("");
        onCreated(token);
      },
      onError: (err) => setError(errorMessage(err)),
    });
  };

  return (
    <form onSubmit={submit} className="space-y-4">
      <FormField label="Token name" value={name} onChange={setName} placeholder="billing" isRequired />
      <Feedback error={error} saved={null} />
      <PrimaryButton type="submit" isPending={create.isPending} isDisabled={!name.trim()}>
        Create service token
      </PrimaryButton>
    </form>
  );
}

function CreatedToken({ token, onDismiss }: { token: NewServiceToken; onDismiss: () => void }) {
  return (
    <div className="space-y-3 rounded-panel border border-secondary/30 bg-secondary-tint p-4">
      <p className="text-sm font-semibold text-ink-0">Copy your new service token</p>
      <p className="text-xs text-ink-2">
        It is shown only once. Send it as <span className="font-mono">Authorization: Bearer</span> from the billing system.
      </p>
      <code className="block break-all rounded-control bg-input px-3 py-2 font-mono text-xs text-ink-1">{token.token}</code>
      <div className="flex justify-between gap-3">
        <CopyButton value={token.token} label="Copy token" />
        <Button size="sm" variant="ghost" onPress={onDismiss} className="rounded-control">
          Done
        </Button>
      </div>
    </div>
  );
}
