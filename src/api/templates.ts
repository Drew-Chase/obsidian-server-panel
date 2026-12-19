import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { REFRESH_MS } from "./polling";

export interface ServerTemplate {
  id: number;
  name: string;
  description: string;
  shared: boolean;
  created_by: number | null;
  creator_name: string | null;
  source_name: string;
  loader: string;
  mc_version: string;
  loader_version: string | null;
  memory_min_mb: number;
  memory_max_mb: number;
  includes_world: boolean;
  file_count: number;
  size_bytes: number;
  content_count: number;
  created_at: string;
  can_manage: boolean;
  available: boolean;
}

export interface TemplateList {
  templates: ServerTemplate[];
  stored_bytes: number | null;
}

export interface CopyStarted {
  task_id: number;
}

export interface CloneRequest {
  name: string;
  include_world: boolean;
  accept_eula: boolean;
}

export interface SaveTemplateRequest {
  name: string;
  description: string;
  include_world: boolean;
  shared: boolean;
}

export interface TemplatePatch {
  name?: string;
  description?: string;
  shared?: boolean;
}

export interface CreateFromTemplateRequest {
  name: string;
  port: number | null;
  accept_eula: boolean;
}

export const templatesKey = ["templates"] as const;

export function useTemplates(enabled = true) {
  return useQuery({
    queryKey: templatesKey,
    queryFn: () => api.get<TemplateList>("/templates"),
    enabled,
    refetchInterval: REFRESH_MS.slow,
  });
}

export function useCloneInstance(instanceId: number) {
  return useMutation({
    mutationFn: (request: CloneRequest) => api.post<CopyStarted>(`/instances/${instanceId}/clone`, request),
  });
}

export function useSaveTemplate(instanceId: number) {
  return useMutation({
    mutationFn: (request: SaveTemplateRequest) => api.post<CopyStarted>(`/instances/${instanceId}/templates`, request),
  });
}

export function useUpdateTemplate() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ id, patch }: { id: number; patch: TemplatePatch }) =>
      api.patch<ServerTemplate>(`/templates/${id}`, patch),
    onSettled: () => queryClient.invalidateQueries({ queryKey: templatesKey }),
  });
}

export function useDeleteTemplate() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => api.delete(`/templates/${id}`),
    onSettled: () => queryClient.invalidateQueries({ queryKey: templatesKey }),
  });
}

export function useCreateFromTemplate() {
  return useMutation({
    mutationFn: ({ id, request }: { id: number; request: CreateFromTemplateRequest }) =>
      api.post<CopyStarted>(`/templates/${id}/servers`, request),
  });
}
