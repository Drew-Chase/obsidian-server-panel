import { useEffect, useRef } from "react";
import { useTaskById, type TaskView } from "../../api/tasks";

/** Follows a background task and calls `onFinished` once with its result. */
export function useTaskResult<T>(taskId: number | null, onFinished: (result: T) => void): TaskView | undefined {
  const task = useTaskById(taskId);
  const callback = useRef(onFinished);
  const reported = useRef<number | null>(null);

  useEffect(() => {
    callback.current = onFinished;
  });

  useEffect(() => {
    if (task?.status !== "finished" || reported.current === task.id) return;
    reported.current = task.id;
    callback.current(task.result as T);
  }, [task]);

  return task;
}
