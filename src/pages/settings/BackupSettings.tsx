import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState, type FormEvent } from "react";
import { settingsKey, useChangeBackupsDir, useSettings, type SettingsView } from "../../api/settings";
import { useCancelTask, useTaskById, wasCancelled, type TaskView } from "../../api/tasks";
import { BackupMoveDialog } from "../../components/backups/BackupMoveDialog";
import { DeletedServersPanel } from "../../components/backups/DeletedServersPanel";
import { OffsiteSettings } from "./OffsiteSettings";
import { GhostButton } from "../../components/ui/GhostButton";
import { Panel } from "../../components/ui/Panel";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { ProgressBar } from "../../components/ui/ProgressBar";
import { Feedback } from "../account/Feedback";
import { FormField } from "../account/FormField";
import { useVisibility } from "../../api/hosting";

export function BackupSettings() {
  const settings = useSettings();
  const { backupsDir } = useVisibility();
  if (settings.isPending) return <div className="h-48 animate-shimmer rounded-panel bg-raised" />;
  if (settings.isError) return <p className="text-sm text-rose">{settings.error.message}</p>;
  return (
    <div className="space-y-8">
      {backupsDir && <BackupLocationForm settings={settings.data} />}
      <OffsiteSettings />
      <DeletedServersPanel />
    </div>
  );
}

function BackupLocationForm({ settings }: { settings: SettingsView }) {
  const queryClient = useQueryClient();
  const change = useChangeBackupsDir();
  const [path, setPath] = useState(settings.backups_dir_source === "panel" ? settings.backups_dir : "");
  const [pending, setPending] = useState<string | null>(null);
  const [taskId, setTaskId] = useState<number | null>(null);
  const task = useTaskById(taskId);
  const locked = settings.backups_dir_source === "env";
  const running = task?.status === "running";
  const target = path.trim();

  useEffect(() => {
    if (task?.status !== "finished") return;
    void queryClient.invalidateQueries({ queryKey: settingsKey });
    void queryClient.invalidateQueries({ predicate: (query) => query.queryKey[2] === "backups" });
  }, [task?.id, task?.status, queryClient]);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setPending(target);
  };

  const start = async (moveExisting: boolean) => {
    const started = await change.mutateAsync({ path: pending ?? "", move_existing: moveExisting });
    setTaskId(started.task_id);
    if (!pending) setPath("");
  };

  return (
    <Panel title="Backups">
      <form onSubmit={submit} className="space-y-4">
        <p className="text-xs leading-relaxed text-ink-3">
          Every server's backups are saved in one folder on this machine:{" "}
          <code className="break-all font-mono text-ink-2">{settings.backups_dir}</code>
        </p>
        <FormField
          label="Backup folder"
          value={path}
          onChange={setPath}
          isDisabled={locked || running}
          placeholder={settings.default_backups_dir}
          description={
            locked
              ? "Set by OBSIDIAN_BACKUPS_DIR or the config file, so it is read-only here."
              : "An absolute path, for example a second drive. Leave blank to use the default folder."
          }
        />
        {task && <RelocationStatus task={task} />}
        <div className="flex flex-wrap gap-2">
          <PrimaryButton type="submit" isDisabled={locked || running || (!target && settings.backups_dir_source !== "panel")}>
            Change folder
          </PrimaryButton>
          {settings.backups_dir_source === "panel" && (
            <GhostButton isDisabled={running} onPress={() => setPending("")}>
              Use the default folder
            </GhostButton>
          )}
        </div>
      </form>
      {pending !== null && (
        <BackupMoveDialog
          from={settings.backups_dir}
          to={pending || settings.default_backups_dir}
          onChoose={start}
          onClose={() => setPending(null)}
        />
      )}
    </Panel>
  );
}

function RelocationStatus({ task }: { task: TaskView }) {
  const cancel = useCancelTask();
  if (task.status === "failed") {
    const error = wasCancelled(task) ? "Cancelled. The backups were left where they were." : (task.error ?? "The move failed.");
    return <Feedback error={error} saved={null} />;
  }
  if (task.status === "finished") return <Feedback error={null} saved="The backup folder was changed." />;
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-3">
        <p className="font-mono text-xs uppercase text-ink-3">{task.message || task.title}</p>
        {task.cancellable && (
          <GhostButton size="sm" isPending={cancel.isPending} onPress={() => cancel.mutate(task.id)}>
            Cancel
          </GhostButton>
        )}
      </div>
      <ProgressBar value={task.progress * 100} />
    </div>
  );
}
