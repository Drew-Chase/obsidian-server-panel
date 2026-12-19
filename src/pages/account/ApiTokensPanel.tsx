import { Button } from "@heroui/react";
import { formatDistanceToNow, isPast } from "date-fns";
import { useMemo, useState } from "react";
import { useApiTokens, useRevokeApiToken, type ApiTokenInfo, type NewApiToken } from "../../api/auth";
import { useInstances } from "../../api/instances";
import { Chip } from "../../components/ui/Chip";
import { CopyButton } from "../../components/ui/CopyButton";
import { EmptyState } from "../../components/ui/EmptyState";
import { CreateTokenForm } from "./tokens/CreateTokenForm";
import { isLimited, limitSummary } from "./tokens/tokenDraft";

function relative(iso: string | null): string {
  return iso ? formatDistanceToNow(new Date(iso), { addSuffix: true }) : "never";
}

export function ApiTokensPanel() {
  const tokens = useApiTokens();
  const instances = useInstances();
  const [created, setCreated] = useState<NewApiToken | null>(null);
  const serverNames = useMemo(
    () => new Map((instances.data ?? []).map((instance) => [instance.id, instance.name])),
    [instances.data],
  );

  return (
    <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
      <div className="space-y-5">
        {created && <CreatedToken token={created} onDismiss={() => setCreated(null)} />}
        <CreateTokenForm onCreated={setCreated} />
      </div>
      <div>
        {tokens.isPending && <div className="h-16 animate-shimmer rounded-control bg-raised" />}
        {tokens.isError && <p className="text-sm text-rose">{tokens.error.message}</p>}
        {tokens.data?.length === 0 && (
          <EmptyState icon="lucide:key-round" title="No API tokens" description="Tokens let scripts and tools act as you, within your permissions." className="py-10" />
        )}
        <ul className="divide-y divide-line">
          {tokens.data?.map((token) => <TokenRow key={token.id} token={token} serverNames={serverNames} />)}
        </ul>
      </div>
    </div>
  );
}

function TokenRow({ token, serverNames }: { token: ApiTokenInfo; serverNames: ReadonlyMap<number, string> }) {
  const revoke = useRevokeApiToken();
  const expired = token.expires_at !== null && isPast(new Date(token.expires_at));
  const used = token.last_used_ip ? `${relative(token.last_used_at)} from ${token.last_used_ip}` : relative(token.last_used_at);

  return (
    <li className="flex items-start justify-between gap-4 py-3">
      <div className="min-w-0 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          <p className="truncate text-sm font-medium text-ink-1">{token.name}</p>
          {isLimited(token) && <Chip tone="secondary">Limited</Chip>}
          {expired && <Chip tone="rose">Expired</Chip>}
        </div>
        <p className="font-mono text-[11px] text-ink-3 uppercase">
          created {relative(token.created_at)} · used {used}
          {token.expires_at ? ` · ${expired ? "expired" : "expires"} ${relative(token.expires_at)}` : ""}
        </p>
        <p className="text-xs text-ink-2">{limitSummary(token, serverNames).join(" · ")}</p>
      </div>
      <Button
        size="sm"
        variant="ghost"
        isPending={revoke.isPending}
        onPress={() => revoke.mutate(token.id)}
        className="shrink-0 rounded-control text-rose"
      >
        Revoke
      </Button>
    </li>
  );
}

function CreatedToken({ token, onDismiss }: { token: NewApiToken; onDismiss: () => void }) {
  return (
    <div className="space-y-3 rounded-panel border border-secondary/30 bg-secondary-tint p-4">
      <p className="text-sm font-semibold text-ink-0">Copy your new token</p>
      <p className="text-xs text-ink-2">It is shown only once. Store it somewhere safe.</p>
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
