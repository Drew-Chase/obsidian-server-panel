import { useState } from "react";
import { useWebhookPreview, type WebhookEvent, type WebhookEventInfo } from "../../../../api/webhooks";
import { OptionSelect } from "../../../runtime/OptionSelect";
import { GhostButton } from "../../../ui/GhostButton";
import { useDebouncedValue } from "../../../ui/useDebouncedValue";
import { FormField } from "../../FormField";

const MAX_TEMPLATE = 2000;
const PREVIEW_DELAY_MS = 400;

type Templates = Partial<Record<WebhookEvent, string>>;

interface TemplateEditorProps {
  instanceId: number;
  events: WebhookEvent[];
  catalog: WebhookEventInfo[];
  templates: Templates;
  onChange: (templates: Templates) => void;
}

export function TemplateEditor({ instanceId, events, catalog, templates, onChange }: TemplateEditorProps) {
  const [picked, setPicked] = useState<WebhookEvent>(events[0]);
  const event = events.includes(picked) ? picked : events[0];
  const info = catalog.find((entry) => entry.event === event);
  const template = templates[event] ?? "";

  const setTemplate = (value: string) => onChange({ ...templates, [event]: value.slice(0, MAX_TEMPLATE) });
  const reset = () => {
    const next = { ...templates };
    delete next[event];
    onChange(next);
  };

  return (
    <section className="space-y-3 rounded-panel border border-line bg-input/40 p-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <OptionSelect
          label="Message for"
          className="min-w-56"
          options={events.map((id) => ({ id, label: catalog.find((entry) => entry.event === id)?.label ?? id }))}
          value={event}
          onChange={(value) => value && setPicked(value as WebhookEvent)}
        />
        {template && (
          <GhostButton size="sm" onPress={reset}>
            Use the default
          </GhostButton>
        )}
      </div>
      <FormField
        label="Template"
        multiline
        rows={3}
        value={template}
        onChange={setTemplate}
        placeholder={info?.default_template}
        hint="Leave it empty to use the default shown here. Use values, if and for tags, and filters such as upper, default or join. Discord, Mattermost and Teams understand Markdown."
      />
      {info && (
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="font-mono text-[10px] tracking-wider text-ink-3 uppercase">Values</span>
          {info.variables.map((name) => (
            <button
              key={name}
              type="button"
              onClick={() => setTemplate(`${template}{{ ${name} }}`)}
              className="rounded-md bg-raised/60 px-1.5 py-0.5 font-mono text-[11px] text-ink-2 hover:text-ink-0"
            >
              {`{{ ${name} }}`}
            </button>
          ))}
        </div>
      )}
      <TemplatePreview key={event} instanceId={instanceId} event={event} template={template} />
    </section>
  );
}

/** Keyed by event, so switching events never previews one event's template against another. */
function TemplatePreview({ instanceId, event, template }: { instanceId: number; event: WebhookEvent; template: string }) {
  const debounced = useDebouncedValue(template, PREVIEW_DELAY_MS);
  const preview = useWebhookPreview(instanceId, event, debounced);

  return (
    <div className="space-y-1">
      <p className="font-mono text-[10px] tracking-wider text-ink-3 uppercase">Preview with sample values</p>
      {preview.isError ? (
        <p className="text-xs text-rose">{preview.error.message}</p>
      ) : (
        <pre className="whitespace-pre-wrap rounded-control border border-line bg-panel px-3 py-2 font-sans text-sm text-ink-1">
          {preview.data?.message ?? "…"}
        </pre>
      )}
    </div>
  );
}
