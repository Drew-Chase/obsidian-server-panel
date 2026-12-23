import { useEffect, useRef, useState } from "react";
import { useCreateBackup } from "../../../api/backups";
import { useTaskById } from "../../../api/tasks";

/** Runs an action after a fresh backup of the server has finished, and never when that backup fails. */
export function useBackupThen(instanceId: number) {
  const create = useCreateBackup(instanceId);
  const [taskId, setTaskId] = useState<number | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const action = useRef<(() => void) | null>(null);
  const task = useTaskById(taskId);

  useEffect(() => {
    if (!task || task.status === "running") return;
    const next = action.current;
    action.current = null;
    setTaskId(null);
    if (task.status === "finished") next?.();
    else setFailure(task.error ?? "The backup failed.");
  }, [task]);

  const run = (next: () => void) => {
    setFailure(null);
    action.current = next;
    create.mutate(undefined, {
      onSuccess: (started) => setTaskId(started.task_id),
      onError: (error) => {
        action.current = null;
        setFailure(error.message);
      },
    });
  };

  return { run, isPending: create.isPending || taskId !== null, error: failure, progress: task?.progress ?? 0 };
}
