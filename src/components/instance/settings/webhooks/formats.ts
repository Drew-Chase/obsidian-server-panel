import type { WebhookEvent, WebhookFormat } from "../../../../api/webhooks";

export const FORMATS: { id: WebhookFormat; label: string; hint: string }[] = [
  { id: "discord", label: "Discord", hint: "Channel settings, Integrations, Webhooks, then Copy Webhook URL." },
  { id: "slack", label: "Slack", hint: "Create an app with Incoming Webhooks turned on and add one for the channel." },
  { id: "teams", label: "Microsoft Teams", hint: "Use the Workflows app's \"Post to a channel when a webhook request is received\" template." },
  { id: "mattermost", label: "Mattermost", hint: "Integrations, Incoming Webhooks, then Add Incoming Webhook." },
  { id: "json", label: "JSON", hint: "Sends the event and every value as JSON, for your own service." },
];

export const EVENT_ORDER: WebhookEvent[] = [
  "server.started",
  "server.stopped",
  "server.crashed",
  "backup.finished",
  "backup.failed",
  "player.joined",
  "player.left",
];

export function formatLabel(format: WebhookFormat): string {
  return FORMATS.find((entry) => entry.id === format)?.label ?? format;
}
