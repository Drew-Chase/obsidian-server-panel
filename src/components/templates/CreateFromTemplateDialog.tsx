import { useState } from "react";
import { useCreateFromTemplate, type ServerTemplate } from "../../api/templates";
import { isPortValid } from "../instance/create/draft";
import { FormField } from "../instance/FormField";
import { CheckboxRow } from "../ui/CheckboxRow";
import { CopyDialog } from "./CopyDialog";
import { CopyNotes } from "./CopyNotes";
import { useCreatedServer } from "./useCreatedServer";
import { useVisibility } from "../../api/hosting";
import { showsGamePort } from "../hosting/visibility";

export function CreateFromTemplateDialog({ template, onClose }: { template: ServerTemplate; onClose: () => void }) {
  const create = useCreateFromTemplate();
  const [name, setName] = useState(template.name);
  const [port, setPort] = useState("");
  const [acceptEula, setAcceptEula] = useState(false);
  const [taskId, setTaskId] = useState<number | null>(null);
  const { task, created, open } = useCreatedServer(taskId, onClose);
  const withPort = showsGamePort(useVisibility(), template.loader);

  const portValid = !withPort || isPortValid(port.trim());
  const start = () =>
    create.mutate(
      {
        id: template.id,
        request: { name: name.trim(), port: !withPort || port.trim() === "" ? null : Number(port), accept_eula: acceptEula },
      },
      { onSuccess: (started) => setTaskId(started.task_id) },
    );

  return (
    <CopyDialog
      icon="lucide:layout-template"
      title="New server from a template"
      subtitle={`Starts from ${template.name}: its software, settings, mods and configs${template.includes_world ? " and worlds" : ""}.`}
      taskId={created ? null : taskId}
      task={task}
      confirmLabel={created ? "Open server" : "Create server"}
      canConfirm={created !== null || (name.trim() !== "" && portValid && acceptEula)}
      isPending={create.isPending}
      error={create.error?.message ?? null}
      onConfirm={created ? () => open(created.instance_id) : start}
      onClose={onClose}
      finished={created !== null}
    >
      {created ? (
        <CopyNotes notes={created.notes ?? []} />
      ) : (
        <>
          <FormField label="Name" value={name} onChange={setName} required />
          {withPort && (
            <FormField
              label="Port"
              value={port}
              onChange={setPort}
              placeholder="Next free port"
              error={portValid ? null : "Enter a port between 1 and 65535."}
            />
          )}
          <CheckboxRow isSelected={acceptEula} onChange={setAcceptEula}>
            I accept the Minecraft EULA (https://aka.ms/MinecraftEULA).
          </CheckboxRow>
        </>
      )}
    </CopyDialog>
  );
}
