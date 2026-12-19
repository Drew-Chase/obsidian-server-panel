import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useNavigate } from "react-router";
import type { InstanceView } from "../../api/instances";
import { instancesKey } from "../../api/instances";
import { useCloneInstance } from "../../api/templates";
import { FormField } from "../instance/FormField";
import { CheckboxRow } from "../ui/CheckboxRow";
import { CopyDialog } from "./CopyDialog";
import { useTaskResult } from "./useTaskResult";

interface CreatedServer {
  instance_id: number;
}

export function CloneServerDialog({ view, onClose }: { view: InstanceView; onClose: () => void }) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const clone = useCloneInstance(view.id);
  const [name, setName] = useState(`${view.name} copy`.slice(0, 64));
  const [includeWorld, setIncludeWorld] = useState(true);
  const [acceptEula, setAcceptEula] = useState(false);
  const [taskId, setTaskId] = useState<number | null>(null);
  const task = useTaskResult<CreatedServer>(taskId, (result) => {
    void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
    onClose();
    navigate(`/instances/${result.instance_id}`);
  });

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
      taskId={taskId}
      task={task}
      confirmLabel="Clone server"
      canConfirm={name.trim() !== "" && acceptEula}
      isPending={clone.isPending}
      error={clone.error?.message ?? null}
      onConfirm={start}
      onClose={onClose}
    >
      <FormField label="Name" value={name} onChange={setName} required />
      <CheckboxRow isSelected={includeWorld} onChange={setIncludeWorld}>
        Copy the worlds too. Without them the clone generates a new world when it first starts.
      </CheckboxRow>
      <p className="text-xs leading-relaxed text-ink-3">
        Logs, crash reports, backups and databases stay with the original. A running server pauses world saving while its
        worlds are copied.
      </p>
      <CheckboxRow isSelected={acceptEula} onChange={setAcceptEula}>
        I accept the Minecraft EULA (https://aka.ms/MinecraftEULA).
      </CheckboxRow>
    </CopyDialog>
  );
}
