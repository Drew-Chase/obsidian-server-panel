import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";

export interface DatabaseHost {
  id: number;
  name: string;
  host: string;
  port: number;
  username: string;
  public_host: string | null;
  max_databases: number | null;
  managed: boolean;
  databases: number;
  created_at: string;
}

export interface DefaultLimit {
  limit: number;
  source: "env" | "panel" | null;
}

export interface DatabaseHostsView {
  hosts: DatabaseHost[];
  default_limit: DefaultLimit;
}

export interface HostInput {
  name: string;
  host: string;
  port?: number;
  username: string;
  password?: string;
  public_host?: string;
  max_databases?: number;
}

export interface HostOption {
  id: number;
  name: string;
  address: string;
  port: number;
  available: boolean;
}

export interface InstanceDatabase {
  id: number;
  instance_id: number;
  host_id: number;
  host_name: string;
  address: string;
  port: number;
  name: string;
  username: string;
  password: string;
  remote: string;
  jdbc_url: string;
  dumped_at: string | null;
  created_at: string;
}

export interface DatabaseLimit {
  limit: number;
  custom: boolean;
}

export interface DatabaseOverview {
  databases: InstanceDatabase[];
  limit: DatabaseLimit;
  hosts: HostOption[];
  dumps_available: boolean;
}

export interface NewDatabase {
  host_id: number;
  name: string;
  remote?: string;
}

export const databaseHostsKey = ["database-hosts"] as const;
export const instanceDatabasesKey = (instanceId: number) => ["instances", instanceId, "databases"] as const;

export function useDatabaseHosts() {
  return useQuery({ queryKey: databaseHostsKey, queryFn: () => api.get<DatabaseHostsView>("/database-hosts") });
}

function useHostsMutation<Input, Output>(mutationFn: (input: Input) => Promise<Output>) {
  const queryClient = useQueryClient();
  return useMutation({ mutationFn, onSuccess: () => queryClient.invalidateQueries({ queryKey: databaseHostsKey }) });
}

export const useAddDatabaseHost = () => useHostsMutation<HostInput, DatabaseHost>((input) => api.post("/database-hosts", input));

export const useUpdateDatabaseHost = () =>
  useHostsMutation<{ id: number; input: HostInput }, DatabaseHost>(({ id, input }) => api.put(`/database-hosts/${id}`, input));

export const useRemoveDatabaseHost = () => useHostsMutation<number, void>((id) => api.delete(`/database-hosts/${id}`));

export const useCheckDatabaseHost = () =>
  useMutation({ mutationFn: (id: number) => api.post<{ version: string }>(`/database-hosts/${id}/check`) });

export const useSetDefaultDatabaseLimit = () =>
  useHostsMutation<number, DefaultLimit>((limit) => api.put("/database-limit", { limit }));

export function useInstanceDatabases(instanceId: number, enabled = true) {
  return useQuery({
    queryKey: instanceDatabasesKey(instanceId),
    queryFn: () => api.get<DatabaseOverview>(`/instances/${instanceId}/databases`),
    enabled,
  });
}

function useDatabaseMutation<Input, Output>(instanceId: number, mutationFn: (input: Input) => Promise<Output>) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: instanceDatabasesKey(instanceId) }),
  });
}

export const useCreateDatabase = (instanceId: number) =>
  useDatabaseMutation<NewDatabase, InstanceDatabase>(instanceId, (input) =>
    api.post(`/instances/${instanceId}/databases`, input),
  );

export const useRotateDatabasePassword = (instanceId: number) =>
  useDatabaseMutation<number, InstanceDatabase>(instanceId, (id) =>
    api.post(`/instances/${instanceId}/databases/${id}/rotate`),
  );

export const useRemoveDatabase = (instanceId: number) =>
  useDatabaseMutation<{ id: number; force?: boolean }, void>(instanceId, ({ id, force }) =>
    api.delete(`/instances/${instanceId}/databases/${id}${force ? "?force=true" : ""}`),
  );

export const useImportDatabaseDump = (instanceId: number) =>
  useDatabaseMutation<number, { task_id: number }>(instanceId, (id) =>
    api.post(`/instances/${instanceId}/databases/${id}/import`),
  );

export const useSetDatabaseLimit = (instanceId: number) =>
  useDatabaseMutation<number | null, DatabaseLimit>(instanceId, (limit) =>
    api.put(`/instances/${instanceId}/database-limit`, { limit }),
  );
