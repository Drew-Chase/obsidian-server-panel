import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";
import { api, upload } from "./client";
import type { PlatformId } from "./content";
import { contentKeys } from "./content";
import { useTasks } from "./tasks";

export type InstallSource = "client" | "server_pack" | "builder";
export type InstallStep = "files" | "overrides" | "extract" | "install" | "build" | "done";

export type FileOrigin =
  | { type: "direct"; url: string; sha1: string | null }
  | { type: "platform"; platform: PlatformId; project_id: string; version_id: string }
  | { type: "manual" };

export interface PendingFile {
  key: string;
  label: string;
  origin: FileOrigin;
  target: string | null;
  sha1: string | null;
  sha256: string | null;
  page_url: string | null;
  blocked: boolean;
  error: string | null;
}

export interface UnfinishedInstall {
  instance_id: number;
  instance_name: string;
  owner_id: number;
  platform: PlatformId;
  project_id: string;
  version_id: string;
  source: InstallSource;
  step: InstallStep;
  running: boolean;
  resumable: boolean;
  error: string | null;
  files: PendingFile[];
  updated_at: number;
}

export const unfinishedInstallsKey = ["modpacks", "installs"] as const;

const TRACKED_TASKS = new Set(["modpack.install", "modpack.resume", "serverpack.export"]);

/** Whether the install stopped before its last step, as opposed to finishing with files missing. */
export function isStopped(install: UnfinishedInstall): boolean {
  return install.step !== "done";
}

export function canDownload(file: PendingFile): boolean {
  return file.origin.type !== "manual";
}

export function useUnfinishedInstalls() {
  const queryClient = useQueryClient();
  const tasks = useTasks();
  const signature = useMemo(
    () =>
      (tasks.data ?? [])
        .filter((task) => TRACKED_TASKS.has(task.kind))
        .map((task) => `${task.id}:${task.status}`)
        .sort()
        .join(","),
    [tasks.data],
  );
  useEffect(() => {
    void queryClient.invalidateQueries({ queryKey: unfinishedInstallsKey });
  }, [signature, queryClient]);
  return useQuery({
    queryKey: unfinishedInstallsKey,
    queryFn: () => api.get<UnfinishedInstall[]>("/modpacks/installs"),
  });
}

export function useUnfinishedInstall(instanceId: number): UnfinishedInstall | undefined {
  const { data } = useUnfinishedInstalls();
  return data?.find((install) => install.instance_id === instanceId);
}

export function useResumeInstall() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: { instanceId: number; files?: string[] }) =>
      api.post<{ task_id: number }>(`/modpacks/installs/${input.instanceId}/resume`, { files: input.files ?? null }),
    onSettled: () => queryClient.invalidateQueries({ queryKey: unfinishedInstallsKey }),
  });
}

export function useSupplyInstallFile(instanceId: number) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: { key: string; file: File }) => {
      const form = new FormData();
      form.append("file", input.file, input.file.name);
      return upload<UnfinishedInstall | null>(`/modpacks/installs/${instanceId}/files/${encodeURIComponent(input.key)}`, form);
    },
    onSuccess: (remaining) => {
      queryClient.setQueryData<UnfinishedInstall[]>(unfinishedInstallsKey, (list) =>
        list
          ?.map((install) => (install.instance_id === instanceId ? remaining : install))
          .filter((install): install is UnfinishedInstall => install !== null),
      );
      void queryClient.invalidateQueries({ queryKey: contentKeys.installed(instanceId) });
    },
    onError: () => queryClient.invalidateQueries({ queryKey: unfinishedInstallsKey }),
  });
}

export function useForgetInstall() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (instanceId: number) => api.delete(`/modpacks/installs/${instanceId}`),
    onSuccess: (_, instanceId) =>
      queryClient.setQueryData<UnfinishedInstall[]>(unfinishedInstallsKey, (list) =>
        list?.filter((install) => install.instance_id !== instanceId),
      ),
  });
}
