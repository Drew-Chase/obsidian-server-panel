import { useWebhookDeliveries, type WebhookDelivery, type WebhookEventInfo } from "../../../../api/webhooks";
import { formatDateTime } from "../../../backups/format";
import { Chip } from "../../../ui/Chip";

interface DeliveryHistoryProps {
  instanceId: number;
  webhookId: number;
  catalog: WebhookEventInfo[];
}

export function DeliveryHistory({ instanceId, webhookId, catalog }: DeliveryHistoryProps) {
  const deliveries = useWebhookDeliveries(instanceId, webhookId);
  const labelOf = (delivery: WebhookDelivery) => catalog.find((info) => info.event === delivery.event)?.label ?? delivery.event;

  if (deliveries.isError) return <p className="text-sm text-rose">{deliveries.error.message}</p>;
  if (!deliveries.data) return <p className="font-mono text-xs text-ink-3">LOADING DELIVERIES…</p>;
  if (deliveries.data.length === 0) return <p className="text-sm text-ink-3">Nothing sent yet. Send a test to check the address.</p>;

  return (
    <ul className="divide-y divide-line rounded-control border border-line">
      {deliveries.data.map((delivery) => (
        <li key={delivery.id} className="space-y-1 px-3 py-2">
          <div className="flex flex-wrap items-center gap-2">
            <Chip tone={delivery.ok ? "green" : "rose"}>{delivery.ok ? "Delivered" : "Failed"}</Chip>
            {delivery.test && <Chip>Test</Chip>}
            <span className="text-xs text-ink-1">{labelOf(delivery)}</span>
            <span className="font-mono text-[11px] text-ink-3">{formatDateTime(delivery.created_at)}</span>
            <span className="ml-auto font-mono text-[11px] text-ink-3">
              {[
                delivery.status_code ? `HTTP ${delivery.status_code}` : null,
                delivery.attempts > 1 ? `${delivery.attempts} TRIES` : null,
                `${delivery.duration_ms} MS`,
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </div>
          {delivery.error && <p className="text-xs break-words text-rose">{delivery.error}</p>}
          {delivery.message && <p className="line-clamp-2 text-xs break-words whitespace-pre-wrap text-ink-3">{delivery.message}</p>}
        </li>
      ))}
    </ul>
  );
}
