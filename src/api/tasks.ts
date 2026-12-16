import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { api } from "./client";
import { useTopic, useWebSocket } from "./ws";

export type TaskStatus = "running" | "finished" | "failed";

export interface TaskView {
  id: number;
  kind: string;
  title: string;
  owner: number | null;
  status: TaskStatus;
  progress: number;
  message: string;
  result: Record<string, unknown> | null;
  error: string | null;
  cancellable: boolean;
  created_at: string;
  updated_at: string;
}

interface TaskRemoval {
  id: number;
  removed: true;
}

export const tasksKey = ["tasks"] as const;

/** Progress travels on its own channel, so it can arrive after the event that ended the task. */
function isOutdated(event: TaskView, known: TaskView): boolean {
  if (event.status === "running" && known.status !== "running") return true;
  return Date.parse(event.updated_at) < Date.parse(known.updated_at);
}

function applyTaskEvent(list: TaskView[], event: TaskView | TaskRemoval): TaskView[] {
  if ("removed" in event) return list.filter((task) => task.id !== event.id);
  const known = list.find((task) => task.id === event.id);
  if (known && isOutdated(event, known)) return list;
  return [...list.filter((task) => task.id !== event.id), event];
}

export function useTasks() {
  const queryClient = useQueryClient();
  const { status } = useWebSocket();
  const lastStatus = useRef(status);
  useEffect(() => {
    if (status === "open" && lastStatus.current !== "open") {
      void queryClient.invalidateQueries({ queryKey: tasksKey, refetchType: "active" }, { cancelRefetch: false });
    }
    lastStatus.current = status;
  }, [status, queryClient]);
  useTopic("tasks", (payload) => {
    queryClient.setQueryData<TaskView[]>(tasksKey, (list) =>
      list && applyTaskEvent(list, payload as TaskView | TaskRemoval),
    );
  });
  return useQuery({
    queryKey: tasksKey,
    queryFn: () => api.get<TaskView[]>("/tasks"),
  });
}

export function useTaskById(taskId: number | null): TaskView | undefined {
  const { data } = useTasks();
  return taskId === null ? undefined : data?.find((entry) => entry.id === taskId);
}

export function wasCancelled(task: TaskView): boolean {
  return task.status === "failed" && task.error === "cancelled";
}

export function useCancelTask() {
  return useMutation({ mutationFn: (id: number) => api.post(`/tasks/${id}/cancel`) });
}

export function useDismissTask() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => api.delete(`/tasks/${id}`),
    onSuccess: (_, id) =>
      queryClient.setQueryData<TaskView[]>(tasksKey, (list) => list?.filter((task) => task.id !== id)),
  });
}
