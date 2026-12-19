import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useNavigate } from "react-router";
import { instancesKey } from "../../api/instances";
import { useTaskResult } from "./useTaskResult";

export interface CreatedServer {
  instance_id: number;
  /** Web map port clashes the copy could not move on its own. */
  notes?: string[];
}

/**
 * Follows a task that creates a server. The new server opens once it is ready, unless the copy left notes, which stay
 * on screen until `open` is called.
 */
export function useCreatedServer(taskId: number | null, onClose: () => void) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [created, setCreated] = useState<CreatedServer | null>(null);
  const open = (id: number) => {
    onClose();
    navigate(`/instances/${id}`);
  };
  const task = useTaskResult<CreatedServer>(taskId, (result) => {
    void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
    if (result.notes?.length) setCreated(result);
    else open(result.instance_id);
  });
  return { task, created, open };
}
