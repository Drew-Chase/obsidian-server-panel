import { useState } from "react";
import type { InstanceView } from "../../api/instances";
import { useCloneInstance } from "../../api/templates";
import { FormField } from "../instance/FormField";
import { CheckboxRow } from "../ui/CheckboxRow";
import { CopyDialog } from "./CopyDialog";
import { CopyNotes } from "./CopyNotes";
import { useCreatedServer } from "./useCreatedServer";

export function CloneServerDialog({ view, onClose }: { view: InstanceView; onClose: () => void }) {
  const clone = useCloneInstance(view.id);
  const [name, setName] = useState(`${view.name} copy`.slice(0, 64));
  const [includeWorld, setIncludeWorld] = useState(true);
  const [acceptEula, setAcceptEula] = useState(false);
  const [taskId, setTaskId] = useState<number | null>(null);
  const { task, created, open } = useCreatedServer(taskId, onClose);

  const start = () =>
    clone.mutate(
      { name: name.trim(), include_world: includeWorld, accept_eula: acceptEula },
      { onSuccess: (started) => setTaskId(started.task_id) },
    );

  return (
    <CopyDialog
      icon="lucide:copy"
      title="Clone server"
      subtitle={`A new server with ${view.name}'s software, settings, mods and configs, on its own port.`}
      taskId={created ? null : taskId}
      task={task}
      confirmLabel={created ? "Open server" : "Clone server"}
      canConfirm={created !== null || (name.trim() !== "" && acceptEula)}
      isPending={clone.isPending}
      error={clone.error?.message ?? null}
      onConfirm={created ? () => open(created.instance_id) : start}
      onClose={onClose}
      finished={created !== null}
    >
      {created ? (
        <CopyNotes notes={created.notes ?? []} />
      ) : (
        <>
          <FormField label="Name" value={name} onChange={setName} required />
          <CheckboxRow isSelected={includeWorld} onChange={setIncludeWorld}>
            Copy the worlds too. Without them the clone generates a new world when it first starts.
          </CheckboxRow>
          <p className="text-xs leading-relaxed text-ink-3">
            Logs, crash reports, backups and databases stay with the original. A running server pauses world saving while
            its worlds are copied.
          </p>
          <CheckboxRow isSelected={acceptEula} onChange={setAcceptEula}>
            I accept the Minecraft EULA (https://aka.ms/MinecraftEULA).
          </CheckboxRow>
        </>
      )}
    </CopyDialog>
  );
}
