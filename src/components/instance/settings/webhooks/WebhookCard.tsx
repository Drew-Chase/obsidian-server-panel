import { Switch } from "@heroui/react";
import { useState } from "react";
import {
  useDeleteWebhook,
  useTestWebhook,
  useToggleWebhook,
  type Webhook,
  type WebhookDelivery,
  type WebhookEventInfo,
} from "../../../../api/webhooks";
import { ConfirmButton } from "../../../backups/ConfirmButton";
import { formatDateTime } from "../../../backups/format";
import { Chip } from "../../../ui/Chip";
import { GhostButton } from "../../../ui/GhostButton";
import { DeliveryHistory } from "./DeliveryHistory";
import { formatLabel } from "./formats";

interface WebhookCardProps {
  instanceId: number;
  webhook: Webhook;
  catalog: WebhookEventInfo[];
  onEdit: () => void;
}

export function WebhookCard({ instanceId, webhook, catalog, onEdit }: WebhookCardProps) {
  const [showHistory, setShowHistory] = useState(false);
  const [tested, setTested] = useState<WebhookDelivery | null>(null);
  const toggle = useToggleWebhook(instanceId);
  const test = useTestWebhook(instanceId);
  const remove = useDeleteWebhook(instanceId);
  const busy = toggle.isPending || remove.isPending;
  const labelOf = (event: string) => catalog.find((info) => info.event === event)?.label ?? event;
  const last = webhook.last_delivery;
  const error = toggle.error ?? test.error ?? remove.error;

  const sendTest = () => {
    setTested(null);
    test.mutate({ id: webhook.id }, { onSuccess: setTested });
  };

  return (
    <article className="space-y-3 rounded-panel border border-line bg-raised/30 p-4">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate text-base font-semibold text-ink-0">{webhook.name}</h3>
            <Chip tone="accent">{formatLabel(webhook.format)}</Chip>
            {webhook.private_allowed && <Chip tone="secondary">Private network allowed</Chip>}
          </div>
          <p className="truncate font-mono text-[11px] text-ink-3">{webhook.url_hint}</p>
          <p className="font-mono text-[11px] text-ink-3">
            {last ? `LAST SENT ${formatDateTime(last.created_at)} · ${last.ok ? "DELIVERED" : "FAILED"}` : "NOTHING SENT YET"}
          </p>
        </div>
        <Switch
          isSelected={webhook.enabled}
          isDisabled={busy}
          onChange={(enabled) => toggle.mutate({ id: webhook.id, enabled })}
        >
          <Switch.Content aria-label="Enabled">
            <Switch.Control>
              <Switch.Thumb />
            </Switch.Control>
          </Switch.Content>
        </Switch>
      </header>

      <div className="flex flex-wrap gap-1.5">
        {webhook.events.map((event) => (
          <Chip key={event}>{labelOf(event)}</Chip>
        ))}
      </div>

      <div className="flex flex-wrap gap-1.5">
        <GhostButton size="sm" isDisabled={test.isPending} onPress={sendTest}>
          {test.isPending ? "Sending…" : "Send test"}
        </GhostButton>
        <GhostButton size="sm" isDisabled={busy} onPress={onEdit}>
          Edit
        </GhostButton>
        <GhostButton size="sm" onPress={() => setShowHistory((open) => !open)}>
          {showHistory ? "Hide history" : "History"}
        </GhostButton>
        <ConfirmButton label="Delete" confirmLabel="Confirm delete" danger isDisabled={busy} onConfirm={() => remove.mutate(webhook.id)} />
      </div>

      {tested && (
        <p className={tested.ok ? "text-sm text-green" : "text-sm text-rose"}>
          {tested.ok ? "The test message was delivered." : `The test failed: ${tested.error ?? "unknown error"}`}
        </p>
      )}
      {error && <p className="text-sm text-rose">{error.message}</p>}
      {showHistory && <DeliveryHistory instanceId={instanceId} webhookId={webhook.id} catalog={catalog} />}
    </article>
  );
}
