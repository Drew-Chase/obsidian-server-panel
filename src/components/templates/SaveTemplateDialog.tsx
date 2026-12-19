import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { InstanceView } from "../../api/instances";
import { templatesKey, useSaveTemplate } from "../../api/templates";
import { FormField } from "../instance/FormField";
import { CheckboxRow } from "../ui/CheckboxRow";
import { CopyDialog } from "./CopyDialog";
import { useTaskResult } from "./useTaskResult";

export function SaveTemplateDialog({ view, onClose }: { view: InstanceView; onClose: () => void }) {
  const queryClient = useQueryClient();
  const save = useSaveTemplate(view.id);
  const [name, setName] = useState(view.name);
  const [description, setDescription] = useState("");
  const [includeWorld, setIncludeWorld] = useState(false);
  const [shared, setShared] = useState(false);
  const [taskId, setTaskId] = useState<number | null>(null);
  const [saved, setSaved] = useState(false);
  const task = useTaskResult(taskId, () => {
    void queryClient.invalidateQueries({ queryKey: templatesKey });
    setSaved(true);
  });

  const start = () =>
    save.mutate(
      { name: name.trim(), description: description.trim(), include_world: includeWorld, shared },
      { onSuccess: (started) => setTaskId(started.task_id) },
    );

  return (
    <CopyDialog
      icon="lucide:layout-template"
      title={saved ? "Template saved" : "Save as template"}
      subtitle={
        saved
          ? "Pick it under New server, From a template."
          : `Keeps ${view.name}'s software, settings, mods and configs, so new servers can start from them.`
      }
      taskId={saved ? null : taskId}
      task={task}
      confirmLabel={saved ? "Done" : "Save template"}
      canConfirm={saved || name.trim() !== ""}
      isPending={save.isPending}
      error={save.error?.message ?? null}
      onConfirm={saved ? onClose : start}
      onClose={onClose}
      finished={saved}
    >
      {saved ? (
        <p className="text-sm text-ink-2">
          {name.trim()} is ready. {shared ? "Everyone on this panel can use it." : "Only you and administrators can see it."}
        </p>
      ) : (
        <>
          <FormField label="Name" value={name} onChange={setName} required />
          <FormField label="Description" value={description} onChange={setDescription} multiline rows={3} />
          <CheckboxRow isSelected={includeWorld} onChange={setIncludeWorld}>
            Include the worlds, so servers made from it start with them.
          </CheckboxRow>
          <CheckboxRow isSelected={shared} onChange={setShared}>
            Share with everyone on this panel. They get every file of the template, including plugin and mod configs.
          </CheckboxRow>
          <p className="text-xs leading-relaxed text-ink-3">
            Operators, the whitelist, bans, logs and backups are never part of a template. Templates are stored beside the
            backups and share their space.
          </p>
        </>
      )}
    </CopyDialog>
  );
}
