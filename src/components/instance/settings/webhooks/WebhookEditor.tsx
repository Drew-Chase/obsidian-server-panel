import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { useCurrentUser } from "../../../../api/session";
import {
  useSaveWebhook,
  useWebhookEvents,
  type Webhook,
  type WebhookEvent,
  type WebhookFormat,
  type WebhookInput,
} from "../../../../api/webhooks";
import { OptionSelect } from "../../../runtime/OptionSelect";
import { CheckboxRow } from "../../../ui/CheckboxRow";
import { GhostButton } from "../../../ui/GhostButton";
import { PrimaryButton } from "../../../ui/PrimaryButton";
import { FormField } from "../../FormField";
import { EVENT_ORDER, FORMATS } from "./formats";
import { TemplateEditor } from "./TemplateEditor";

const DEFAULT_EVENTS: WebhookEvent[] = ["server.started", "server.stopped", "server.crashed", "backup.failed"];

interface WebhookEditorProps {
  instanceId: number;
  webhook: Webhook | null;
  onClose: () => void;
}

export function WebhookEditor({ instanceId, webhook, onClose }: WebhookEditorProps) {
  const me = useCurrentUser();
  const catalog = useWebhookEvents();
  const save = useSaveWebhook(instanceId);
  const [name, setName] = useState(webhook?.name ?? "");
  const [format, setFormat] = useState<WebhookFormat>(webhook?.format ?? "discord");
  const [url, setUrl] = useState("");
  const [events, setEvents] = useState<WebhookEvent[]>(webhook?.events ?? DEFAULT_EVENTS);
  const [templates, setTemplates] = useState(webhook?.templates ?? {});
  const [error, setError] = useState<string | null>(null);

  const isAdmin = me.data?.is_admin === true;
  const formatInfo = FORMATS.find((entry) => entry.id === format);
  const labelOf = (event: WebhookEvent) => catalog.data?.find((info) => info.event === event)?.label ?? event;

  const toggle = (event: WebhookEvent, selected: boolean) =>
    setEvents((current) =>
      selected ? EVENT_ORDER.filter((known) => known === event || current.includes(known)) : current.filter((known) => known !== event),
    );

  const submit = async () => {
    if (!name.trim()) return setError("Give the webhook a name.");
    if (!webhook && !url.trim()) return setError("Enter the webhook address.");
    if (events.length === 0) return setError("Choose at least one event.");
    setError(null);
    const enabled = webhook?.enabled ?? true;
    const input: WebhookInput = { name, format, events, templates, enabled, ...(url.trim() ? { url: url.trim() } : {}) };
    try {
      await save.mutateAsync({ id: webhook?.id, input });
      onClose();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="lg">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex items-center gap-3">
            <span className="grid size-10 place-items-center rounded-control bg-accent-tint text-accent">
              <Icon icon="lucide:webhook" width={18} height={18} />
            </span>
            <Modal.Heading className="text-lg font-semibold text-ink-0">{webhook ? "Edit webhook" : "Add webhook"}</Modal.Heading>
          </Modal.Header>
          <Modal.Body className="space-y-5 text-sm text-ink-2">
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <FormField label="Name" value={name} onChange={(value) => setName(value.slice(0, 64))} placeholder="Discord alerts" required />
              <OptionSelect
                label="Service"
                options={FORMATS.map(({ id, label }) => ({ id, label }))}
                value={format}
                onChange={(value) => value && setFormat(value as WebhookFormat)}
              />
            </div>
            <FormField
              label="Webhook address"
              value={url}
              onChange={setUrl}
              placeholder={webhook ? `Leave blank to keep ${webhook.url_hint}` : "https://"}
              required={!webhook}
              hint={
                <>
                  {formatInfo?.hint} The address is stored encrypted and never shown again.
                  {!isAdmin && " Addresses on a private network can only be added by an administrator."}
                </>
              }
            />
            <fieldset className="space-y-2">
              <legend className="mb-2 text-sm font-medium text-ink-2">Send a message when</legend>
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                {EVENT_ORDER.map((event) => (
                  <CheckboxRow key={event} isSelected={events.includes(event)} onChange={(selected) => toggle(event, selected)}>
                    {labelOf(event)}
                  </CheckboxRow>
                ))}
              </div>
            </fieldset>
            {events.length > 0 && catalog.data && (
              <TemplateEditor
                instanceId={instanceId}
                events={events}
                catalog={catalog.data}
                templates={templates}
                onChange={setTemplates}
              />
            )}
            {error && <p className="text-rose">{error}</p>}
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            <GhostButton onPress={onClose}>Cancel</GhostButton>
            <PrimaryButton isDisabled={save.isPending} onPress={submit}>
              {save.isPending ? "Saving…" : "Save"}
            </PrimaryButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
