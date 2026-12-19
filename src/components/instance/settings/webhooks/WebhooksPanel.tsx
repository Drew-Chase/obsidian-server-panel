import { useState } from "react";
import { useWebhookEvents, useWebhooks, type Webhook } from "../../../../api/webhooks";
import { Panel } from "../../../ui/Panel";
import { PrimaryButton } from "../../../ui/PrimaryButton";
import { WebhookCard } from "./WebhookCard";
import { WebhookEditor } from "./WebhookEditor";

type Editing = { webhook: Webhook | null } | null;

export function WebhooksPanel({ instanceId }: { instanceId: number }) {
  const webhooks = useWebhooks(instanceId);
  const catalog = useWebhookEvents();
  const [editing, setEditing] = useState<Editing>(null);

  return (
    <Panel
      title="Webhooks"
      actions={
        <PrimaryButton size="sm" onPress={() => setEditing({ webhook: null })}>
          Add webhook
        </PrimaryButton>
      }
    >
      <div className="space-y-3">
        <p className="text-sm text-ink-3">
          Post to Discord, Slack, Microsoft Teams, Mattermost or your own service when the server starts, stops or crashes,
          when a backup finishes or fails, and when players join or leave.
        </p>
        {webhooks.isError && <p className="text-sm text-rose">{webhooks.error.message}</p>}
        {catalog.isError && <p className="text-sm text-rose">{catalog.error.message}</p>}
        {webhooks.data?.length === 0 && <p className="text-sm text-ink-3">No webhooks yet.</p>}
        {catalog.data &&
          webhooks.data?.map((webhook) => (
            <WebhookCard
              key={webhook.id}
              instanceId={instanceId}
              webhook={webhook}
              catalog={catalog.data}
              onEdit={() => setEditing({ webhook })}
            />
          ))}
      </div>
      {editing && <WebhookEditor instanceId={instanceId} webhook={editing.webhook} onClose={() => setEditing(null)} />}
    </Panel>
  );
}
