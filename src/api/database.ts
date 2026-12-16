import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";

export type DatabaseCopyKind = "daily" | "manual" | "before-update" | "before-restore";

export interface DatabaseCopy {
  name: string;
  kind: DatabaseCopyKind;
  created_at: string;
  size: number;
}

export interface DatabaseStatus {
  copies: DatabaseCopy[];
  restore_pending: boolean;
}

export const databaseKey = ["database"] as const;

export const databaseCopyUrl = (name: string) => `/api/v1/database/copies/${encodeURIComponent(name)}`;

export function useDatabase() {
  return useQuery({ queryKey: databaseKey, queryFn: () => api.get<DatabaseStatus>("/database") });
}

function useDatabaseMutation<Input, Output>(mutationFn: (input: Input) => Promise<Output>) {
  const queryClient = useQueryClient();
  return useMutation({ mutationFn, onSuccess: () => queryClient.invalidateQueries({ queryKey: databaseKey }) });
}

export const useCreateDatabaseCopy = () =>
  useDatabaseMutation<void, DatabaseCopy>(() => api.post("/database/copies"));

export const useRestoreDatabaseCopy = () =>
  useDatabaseMutation<string, { restarting: boolean }>((name) =>
    api.post(`/database/copies/${encodeURIComponent(name)}/restore`),
  );

export const useCancelDatabaseRestore = () =>
  useDatabaseMutation<void, void>(() => api.delete("/database/restore"));
