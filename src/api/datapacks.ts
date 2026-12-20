import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, upload } from "./client";
import { contentKeys, type ContentSource, type VersionRef } from "./content";

export interface WorldInfo {
  name: string;
  current: boolean;
  generated: boolean;
  packs: number;
}

export interface DataPack {
  filename: string;
  name: string;
  description: string | null;
  pack_format: number | null;
  folder: boolean;
  size: number;
  enabled: boolean;
  content_id: number | null;
  source: ContentSource | null;
}

export interface DataPackList {
  world: string;
  current: boolean;
  ordered: boolean;
  locked: boolean;
  packs: DataPack[];
}

/** Under the Worlds tab's key, so its changes refresh this list; an object can never equal a world name. */
const worldsKey = (instanceId: number) => ["instances", instanceId, "worlds", { folders: true }] as const;
const packsKey = (instanceId: number, world: string) => ["instances", instanceId, "worlds", world, "datapacks"] as const;
const packsPath = (instanceId: number, world: string) => `/instances/${instanceId}/worlds/${encodeURIComponent(world)}/datapacks`;

export function useWorlds(instanceId: number, enabled = true) {
  return useQuery({
    queryKey: worldsKey(instanceId),
    queryFn: () => api.get<WorldInfo[]>(`/instances/${instanceId}/datapacks/worlds`),
    enabled,
  });
}

export function useDataPacks(instanceId: number, world: string | null) {
  return useQuery({
    queryKey: packsKey(instanceId, world ?? ""),
    queryFn: () => api.get<DataPackList>(packsPath(instanceId, world ?? "")),
    enabled: world !== null,
  });
}

function useStoreList(instanceId: number, world: string) {
  const queryClient = useQueryClient();
  return (list: DataPackList) => {
    queryClient.setQueryData(packsKey(instanceId, world), list);
    void queryClient.invalidateQueries({ queryKey: worldsKey(instanceId), exact: true });
    void queryClient.invalidateQueries({ queryKey: contentKeys.installed(instanceId) });
  };
}

export function useInstallDataPack(instanceId: number, world: string) {
  const store = useStoreList(instanceId, world);
  return useMutation({
    mutationFn: (input: VersionRef) =>
      api.post<DataPackList>(packsPath(instanceId, world), {
        platform: input.platform,
        project_id: input.projectId,
        version_id: input.versionId,
      }),
    onSuccess: store,
  });
}

export function useUploadDataPack(instanceId: number, world: string) {
  const store = useStoreList(instanceId, world);
  return useMutation({
    mutationFn: (file: File) => {
      const form = new FormData();
      form.append("pack", file, file.name);
      return upload<DataPackList>(`${packsPath(instanceId, world)}/upload`, form);
    },
    onSuccess: store,
  });
}

export function useReorderDataPacks(instanceId: number, world: string) {
  const queryClient = useQueryClient();
  const store = useStoreList(instanceId, world);
  return useMutation({
    mutationFn: (filenames: string[]) => api.put<DataPackList>(`${packsPath(instanceId, world)}/order`, { filenames }),
    onMutate: async (filenames) => {
      const key = packsKey(instanceId, world);
      await queryClient.cancelQueries({ queryKey: key });
      const previous = queryClient.getQueryData<DataPackList>(key);
      if (previous) {
        const byName = new Map(previous.packs.map((pack) => [pack.filename, pack]));
        const reordered = filenames.flatMap((name) => byName.get(name) ?? []);
        const rest = previous.packs.filter((pack) => !filenames.includes(pack.filename));
        queryClient.setQueryData<DataPackList>(key, { ...previous, packs: [...reordered, ...rest] });
      }
      return { previous };
    },
    onError: (_error, _names, context) => {
      if (context?.previous) queryClient.setQueryData(packsKey(instanceId, world), context.previous);
    },
    onSuccess: store,
  });
}

export function useToggleDataPack(instanceId: number, world: string) {
  const store = useStoreList(instanceId, world);
  return useMutation({
    mutationFn: (input: { filename: string; enabled: boolean }) =>
      api.post<DataPackList>(`${packsPath(instanceId, world)}/toggle`, input),
    onSuccess: store,
  });
}

export function useRemoveDataPack(instanceId: number, world: string) {
  const store = useStoreList(instanceId, world);
  return useMutation({
    mutationFn: (filename: string) =>
      api.delete<DataPackList>(`${packsPath(instanceId, world)}?filename=${encodeURIComponent(filename)}`),
    onSuccess: store,
  });
}
