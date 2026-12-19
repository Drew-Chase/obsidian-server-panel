import { keepPreviousData, useMutation, useQuery } from "@tanstack/react-query";
import { api } from "./client";

export type LogKind = "log" | "crash";
export type LogLevel = "trace" | "debug" | "info" | "warn" | "error";

export interface LogFile {
  path: string;
  name: string;
  kind: LogKind;
  size: number;
  modified: number;
  compressed: boolean;
}

export interface LogLine {
  number: number;
  text: string;
}

export interface LogPage {
  total: number;
  offset: number;
  lines: LogLine[];
  truncated: boolean;
}

export interface LogHit {
  path: string;
  name: string;
  line: number;
  snippet: string;
}

export interface LogSearchResult {
  hits: LogHit[];
  truncated: boolean;
}

export interface LogAnalysis {
  hints: string[];
  summary: string | null;
}

export interface RedactionCounts {
  ip_addresses: number;
  emails: number;
  secrets: number;
  user_folders: number;
}

export interface SharePreview {
  lines: number;
  bytes: number;
  dropped_lines: number;
  redactions: RedactionCounts;
  samples: string[];
  service: string;
}

export interface SharedLog {
  id: string;
  url: string;
}

export interface LogFilter {
  text: string;
  regex: boolean;
  level: LogLevel | null;
}

export const PAGE_LINES = 500;

export const logsKey = (id: number) => ["instances", id, "logs"] as const;

const base = (id: number) => `/instances/${id}/logs`;

function query(params: Record<string, string | number | boolean | null | undefined>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== null && value !== undefined && value !== "" && value !== false) search.set(key, String(value));
  }
  return search.toString();
}

export function useLogFiles(id: number) {
  return useQuery({ queryKey: [...logsKey(id), "files"], queryFn: () => api.get<LogFile[]>(base(id)) });
}

export function useLogPage(id: number, path: string | null, filter: LogFilter, offset: number | null) {
  return useQuery({
    queryKey: [...logsKey(id), "page", path, filter, offset],
    queryFn: () =>
      api.get<LogPage>(
        `${base(id)}/view?${query({ path, q: filter.text, regex: filter.regex, level: filter.level, offset, limit: PAGE_LINES })}`,
      ),
    enabled: path !== null,
    placeholderData: keepPreviousData,
    staleTime: 10_000,
  });
}

export function useLogSearch(id: number, text: string, regex: boolean) {
  return useQuery({
    queryKey: [...logsKey(id), "search", text, regex],
    queryFn: () => api.get<LogSearchResult>(`${base(id)}/search?${query({ q: text, regex })}`),
    enabled: text.trim().length > 0,
    placeholderData: keepPreviousData,
    retry: false,
  });
}

export function useLogAnalysis(id: number, path: string | null) {
  return useQuery({
    queryKey: [...logsKey(id), "analysis", path],
    queryFn: () => api.get<LogAnalysis>(`${base(id)}/analysis?${query({ path })}`),
    enabled: path !== null,
    staleTime: 60_000,
  });
}

export function useSharePreview(id: number, path: string | null) {
  return useQuery({
    queryKey: [...logsKey(id), "share-preview", path],
    queryFn: () => api.get<SharePreview>(`${base(id)}/share/preview?${query({ path })}`),
    enabled: path !== null,
    gcTime: 0,
    retry: false,
  });
}

export function useShareLog(id: number) {
  return useMutation({
    mutationFn: (path: string) => api.post<SharedLog>(`${base(id)}/share`, { path, confirmed: true }),
  });
}
