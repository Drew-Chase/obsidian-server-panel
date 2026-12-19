import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { REFRESH_MS } from "./polling";

export type WebhookEvent =
  | "server.started"
  | "server.stopped"
  | "server.crashed"
  | "backup.finished"
  | "backup.failed"
  | "player.joined"
  | "player.left";

export type WebhookFormat = "discord" | "slack" | "teams" | "mattermost" | "json";

export interface Webhook {
  id: number;
  instance_id: number;
  name: string;
  format: WebhookFormat;
  url_hint: string;
  events: WebhookEvent[];
  templates: Partial<Record<WebhookEvent, string>>;
  enabled: boolean;
  private_allowed: boolean;
  last_delivery: { ok: boolean; created_at: string } | null;
  created_at: string;
  updated_at: string;
}

export interface WebhookInput {
  name: string;
  format: WebhookFormat;
  /** Left out on update to keep the saved address. */
  url?: string;
  events: WebhookEvent[];
  templates: Partial<Record<WebhookEvent, string>>;
  enabled: boolean;
}

export interface WebhookDelivery {
  id: number;
  webhook_id: number;
  event: WebhookEvent;
  test: boolean;
  ok: boolean;
  status_code: number | null;
  error: string | null;
  attempts: number;
  duration_ms: number;
  message: string | null;
  created_at: string;
}

export interface WebhookEventInfo {
  event: WebhookEvent;
  label: string;
  default_template: string;
  variables: string[];
}

const webhooksKey = (instanceId: number) => ["instances", instanceId, "webhooks"] as const;
const deliveriesKey = (instanceId: number, webhookId: number) => [...webhooksKey(instanceId), webhookId, "deliveries"] as const;

export function useWebhooks(instanceId: number) {
  return useQuery({
    queryKey: webhooksKey(instanceId),
    queryFn: () => api.get<Webhook[]>(`/instances/${instanceId}/webhooks`),
    refetchInterval: REFRESH_MS.list,
  });
}

export function useWebhookEvents() {
  return useQuery({
    queryKey: ["webhooks", "events"],
    queryFn: () => api.get<WebhookEventInfo[]>("/webhooks/events"),
    staleTime: Infinity,
  });
}

export function useWebhookDeliveries(instanceId: number, webhookId: number) {
  return useQuery({
    queryKey: deliveriesKey(instanceId, webhookId),
    queryFn: () => api.get<WebhookDelivery[]>(`/instances/${instanceId}/webhooks/${webhookId}/deliveries`),
    refetchInterval: 5_000,
  });
}

function useInvalidateWebhooks(instanceId: number) {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: webhooksKey(instanceId) });
}

export function useSaveWebhook(instanceId: number) {
  const invalidate = useInvalidateWebhooks(instanceId);
  return useMutation({
    mutationFn: ({ id, input }: { id?: number; input: WebhookInput }) =>
      id === undefined
        ? api.post<Webhook>(`/instances/${instanceId}/webhooks`, input)
        : api.patch<Webhook>(`/instances/${instanceId}/webhooks/${id}`, input),
    onSettled: invalidate,
  });
}

export function useToggleWebhook(instanceId: number) {
  const invalidate = useInvalidateWebhooks(instanceId);
  return useMutation({
    mutationFn: ({ id, enabled }: { id: number; enabled: boolean }) =>
      api.patch<Webhook>(`/instances/${instanceId}/webhooks/${id}`, { enabled }),
    onSettled: invalidate,
  });
}

export function useDeleteWebhook(instanceId: number) {
  const invalidate = useInvalidateWebhooks(instanceId);
  return useMutation({
    mutationFn: (id: number) => api.delete(`/instances/${instanceId}/webhooks/${id}`),
    onSettled: invalidate,
  });
}

export function useTestWebhook(instanceId: number) {
  const invalidate = useInvalidateWebhooks(instanceId);
  return useMutation({
    mutationFn: ({ id, event }: { id: number; event?: WebhookEvent }) =>
      api.post<WebhookDelivery>(`/instances/${instanceId}/webhooks/${id}/test`, { event }),
    onSettled: invalidate,
  });
}

export function useWebhookPreview(instanceId: number, event: WebhookEvent | null, template: string) {
  return useQuery({
    queryKey: [...webhooksKey(instanceId), "preview", event, template],
    queryFn: () => api.post<{ message: string }>(`/instances/${instanceId}/webhooks/preview`, { event, template: template || undefined }),
    enabled: event !== null,
    placeholderData: keepPreviousData,
    retry: false,
  });
}
