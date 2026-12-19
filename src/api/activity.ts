import { keepPreviousData, useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { api } from "./client";
import { REFRESH_MS } from "./polling";
import { useTopic } from "./ws";

export type ActivitySource = "panel" | "api" | "sftp" | "schedule" | "system";

export interface ActivityEntry {
  id: number;
  instance_id: number | null;
  instance_name: string | null;
  user_id: number | null;
  username: string | null;
  source: ActivitySource;
  ip: string | null;
  action: string;
  target: string | null;
  details: string | null;
  created_at: string;
}

export interface ActivityPage {
  entries: ActivityEntry[];
  next_cursor: number | null;
}

export interface ActivityActor {
  user_id: number;
  username: string;
}

export interface ActivityFilters {
  instanceId?: number;
  userId?: number;
  category?: string;
  source?: ActivitySource;
  search?: string;
  sinceSecs?: number;
}

export type ActivityScope = { kind: "instance"; instanceId: number } | { kind: "panel" };

const PAGE_SIZE = 50;
const EVENT_SETTLE_MS = 1000;

const activityKeys = {
  scope: (scope: ActivityScope) =>
    scope.kind === "instance" ? (["activity", "instance", scope.instanceId] as const) : (["activity", "panel"] as const),
};

function basePath(scope: ActivityScope): string {
  return scope.kind === "instance" ? `/instances/${scope.instanceId}/activity` : "/activity";
}

function filterQuery(filters: ActivityFilters, before: number | null): URLSearchParams {
  const query = new URLSearchParams({ limit: String(PAGE_SIZE) });
  if (filters.instanceId !== undefined) query.set("instance_id", String(filters.instanceId));
  if (filters.userId !== undefined) query.set("user_id", String(filters.userId));
  if (filters.category) query.set("category", filters.category);
  if (filters.source) query.set("source", filters.source);
  if (filters.search?.trim()) query.set("search", filters.search.trim());
  if (filters.sinceSecs !== undefined) query.set("since", String(Math.floor(Date.now() / 1000) - filters.sinceSecs));
  if (before !== null) query.set("before", String(before));
  return query;
}

export function useActivity(scope: ActivityScope, filters: ActivityFilters) {
  return useInfiniteQuery({
    queryKey: [...activityKeys.scope(scope), "entries", filters],
    queryFn: ({ pageParam }) => api.get<ActivityPage>(`${basePath(scope)}?${filterQuery(filters, pageParam)}`),
    initialPageParam: null as number | null,
    getNextPageParam: (last) => last.next_cursor,
    placeholderData: keepPreviousData,
    refetchInterval: scope.kind === "panel" ? REFRESH_MS.slow : false,
  });
}

export function useActivityUsers(scope: ActivityScope) {
  return useQuery({
    queryKey: [...activityKeys.scope(scope), "users"],
    queryFn: () => api.get<ActivityActor[]>(`${basePath(scope)}/users`),
    staleTime: 60_000,
  });
}

export function useActivityEvents(instanceId: number) {
  const queryClient = useQueryClient();
  const pending = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(
    () => () => {
      if (pending.current) clearTimeout(pending.current);
    },
    [],
  );

  useTopic(`instance.${instanceId}.activity`, () => {
    if (pending.current) return;
    pending.current = setTimeout(() => {
      pending.current = null;
      void queryClient.invalidateQueries({ queryKey: activityKeys.scope({ kind: "instance", instanceId }) });
    }, EVENT_SETTLE_MS);
  });
}
