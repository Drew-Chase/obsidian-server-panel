import { useState } from "react";
import type { LoaderKind } from "../../api/loaders";
import { useDeleteTemplate, useTemplates, type ServerTemplate } from "../../api/templates";
import { ConfirmButton } from "../backups/ConfirmButton";
import { formatBytes, formatDateTime } from "../backups/format";
import { LOADER_META } from "../runtime/loaderMeta";
import { Chip } from "../ui/Chip";
import { GhostButton } from "../ui/GhostButton";
import { Panel } from "../ui/Panel";
import { PrimaryButton } from "../ui/PrimaryButton";
import { CreateFromTemplateDialog } from "./CreateFromTemplateDialog";
import { EditTemplateDialog } from "./EditTemplateDialog";

type Dialog = { kind: "create" | "edit"; template: ServerTemplate } | null;

export function TemplatesPanel() {
  const templates = useTemplates();
  const [dialog, setDialog] = useState<Dialog>(null);
  const list = templates.data?.templates ?? [];
  const stored = templates.data?.stored_bytes;
  const close = () => setDialog(null);

  return (
    <Panel
      title="Server templates"
      actions={
        stored != null &&
        list.length > 0 && <span className="font-mono text-xs uppercase text-ink-3">{formatBytes(stored)} on disk</span>
      }
    >
      {templates.isPending ? (
        <div className="h-16 animate-shimmer rounded-control bg-raised" />
      ) : templates.isError ? (
        <p className="text-sm text-rose">{templates.error.message}</p>
      ) : list.length === 0 ? (
        <p className="text-sm text-ink-3">
          No templates yet. Open a server and choose Save as template beside its power buttons to start one.
        </p>
      ) : (
        <ul className="divide-y divide-line">
          {list.map((template) => (
            <TemplateRow
              key={template.id}
              template={template}
              onCreate={() => setDialog({ kind: "create", template })}
              onEdit={() => setDialog({ kind: "edit", template })}
            />
          ))}
        </ul>
      )}
      {dialog?.kind === "create" && <CreateFromTemplateDialog template={dialog.template} onClose={close} />}
      {dialog?.kind === "edit" && <EditTemplateDialog template={dialog.template} onClose={close} />}
    </Panel>
  );
}

function loaderLabel(loader: string): string {
  return LOADER_META[loader as LoaderKind]?.label ?? loader;
}

interface TemplateRowProps {
  template: ServerTemplate;
  onCreate: () => void;
  onEdit: () => void;
}

function TemplateRow({ template, onCreate, onEdit }: TemplateRowProps) {
  const remove = useDeleteTemplate();
  const contents = [
    template.content_count > 0 && `${template.content_count} content ${template.content_count === 1 ? "file" : "files"}`,
    template.includes_world ? "with worlds" : "without worlds",
    formatBytes(template.size_bytes),
  ].filter(Boolean);
  return (
    <li className="space-y-2 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate text-sm font-medium text-ink-0">{template.name}</span>
            <Chip tone="secondary">
              {loaderLabel(template.loader)}
              {template.loader_version ? ` ${template.loader_version}` : ""}
            </Chip>
            <Chip>MC {template.mc_version}</Chip>
            {template.shared && <Chip tone="accent">Shared</Chip>}
          </div>
          {template.description && <p className="text-xs text-ink-2">{template.description}</p>}
          <p className="font-mono text-[11px] text-ink-3">
            {contents.join(" · ")} · from {template.source_name}
            {template.creator_name ? ` by ${template.creator_name}` : ""} · {formatDateTime(template.created_at)}
          </p>
          {!template.available && (
            <p className="text-xs text-amber">This template's files are missing from the backup folder.</p>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {template.can_manage && (
            <>
              <GhostButton size="sm" onPress={onEdit}>
                Edit
              </GhostButton>
              <ConfirmButton
                label="Delete"
                confirmLabel="Confirm delete"
                danger
                isDisabled={remove.isPending}
                onConfirm={() => remove.mutate(template.id)}
              />
            </>
          )}
          <PrimaryButton size="sm" isDisabled={!template.available} onPress={onCreate}>
            Create server
          </PrimaryButton>
        </div>
      </div>
      {remove.error && <p className="text-sm text-rose">{remove.error.message}</p>}
    </li>
  );
}
