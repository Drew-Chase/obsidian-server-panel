import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useNavigate } from "react-router";
import { instancesKey } from "../../api/instances";
import { useCreateFromTemplate, type ServerTemplate } from "../../api/templates";
import { isPortValid } from "../instance/create/draft";
import { FormField } from "../instance/FormField";
import { CheckboxRow } from "../ui/CheckboxRow";
import { CopyDialog } from "./CopyDialog";
import { useTaskResult } from "./useTaskResult";

interface CreatedServer {
  instance_id: number;
}

export function CreateFromTemplateDialog({ template, onClose }: { template: ServerTemplate; onClose: () => void }) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const create = useCreateFromTemplate();
  const [name, setName] = useState(template.name);
  const [port, setPort] = useState("");
  const [acceptEula, setAcceptEula] = useState(false);
  const [taskId, setTaskId] = useState<number | null>(null);
  const task = useTaskResult<CreatedServer>(taskId, (result) => {
    void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
    onClose();
    navigate(`/instances/${result.instance_id}`);
  });

  const portValid = isPortValid(port.trim());
  const start = () =>
    create.mutate(
      {
        id: template.id,
        request: { name: name.trim(), port: port.trim() === "" ? null : Number(port), accept_eula: acceptEula },
      },
      { onSuccess: (started) => setTaskId(started.task_id) },
    );

  return (
    <CopyDialog
      icon="lucide:layout-template"
      title="New server from a template"
      subtitle={`Starts from ${template.name}: its software, settings, mods and configs${template.includes_world ? " and worlds" : ""}.`}
      taskId={taskId}
      task={task}
      confirmLabel="Create server"
      canConfirm={name.trim() !== "" && portValid && acceptEula}
      isPending={create.isPending}
      error={create.error?.message ?? null}
      onConfirm={start}
      onClose={onClose}
    >
      <FormField label="Name" value={name} onChange={setName} required />
      <FormField
        label="Port"
        value={port}
        onChange={setPort}
        placeholder="Next free port"
        error={portValid ? null : "Enter a port between 1 and 65535."}
      />
      <CheckboxRow isSelected={acceptEula} onChange={setAcceptEula}>
        I accept the Minecraft EULA (https://aka.ms/MinecraftEULA).
      </CheckboxRow>
    </CopyDialog>
  );
}
