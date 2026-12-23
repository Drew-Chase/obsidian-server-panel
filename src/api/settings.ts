import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./client";
import { healthKey } from "./session";
import type { TwoFactorPolicy } from "./types";

export type SmtpTlsMode = "none" | "starttls" | "tls";

export interface SmtpView {
  host: string;
  port: number;
  username: string | null;
  from: string;
  tls: SmtpTlsMode;
  password_set: boolean;
}

export interface SettingsView {
  timezone: string;
  upnp_default: boolean;
  upnp_default_source: "env" | "panel" | "hosting" | null;
  stop_timeout_secs: number;
  stop_timeout_source: "env" | "panel" | null;
  stop_grace_secs: number | null;
  max_stop_timeout_secs: number | null;
  stop_timeout_exceeds_grace: boolean;
  disk_warn_gb: number;
  disk_warn_source: "env" | "panel" | null;
  public_url: string | null;
  public_url_source: "config" | "panel" | "hosting" | null;
  smtp: SmtpView | null;
  smtp_source: "config" | "panel" | null;
  backups_dir: string;
  default_backups_dir: string;
  backups_dir_source: "env" | "panel" | "hosting" | null;
  activity_retention_days: number;
  activity_retention_source: "env" | "panel" | null;
  retention: RetentionView;
  two_factor_policy: TwoFactorPolicy;
  two_factor_policy_source: "env" | "panel" | null;
  metrics_enabled: boolean;
  metrics_enabled_source: "env" | "panel" | null;
  /** Whether the panel asks GitHub for new releases. */
  update_check: boolean;
  update_check_source: "env" | "panel" | null;
}

export interface RetentionView {
  security_events_days: number;
  security_events_source: "env" | "panel" | null;
  notifications_days: number;
  notifications_source: "env" | "panel" | null;
  schedule_runs_days: number;
  schedule_runs_source: "env" | "panel" | null;
}

export interface RetentionUpdateInput {
  security_events_days?: number;
  notifications_days?: number;
  schedule_runs_days?: number;
}

export interface SmtpInput {
  host: string;
  port: number;
  username?: string;
  password?: string;
  from: string;
  tls: SmtpTlsMode;
}

export interface SettingsUpdateInput {
  timezone?: string;
  upnp_default?: boolean;
  stop_timeout_secs?: number;
  disk_warn_gb?: number;
  public_url?: string;
  smtp?: SmtpInput;
  activity_retention_days?: number;
  retention?: RetentionUpdateInput;
  two_factor_policy?: TwoFactorPolicy;
  metrics_enabled?: boolean;
  update_check?: boolean;
}

export const settingsKey = ["settings"] as const;

export function useSettings(enabled = true) {
  return useQuery({ queryKey: settingsKey, queryFn: () => api.get<SettingsView>("/settings"), enabled });
}

export function useUpdateSettings() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (body: SettingsUpdateInput) => api.put<SettingsView>("/settings", body),
    onSuccess: (view) => {
      queryClient.setQueryData(settingsKey, view);
      void queryClient.invalidateQueries({ queryKey: ["system", "disk"] });
      void queryClient.invalidateQueries({ queryKey: healthKey });
    },
  });
}

export function useRemoveSmtp() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.delete("/settings/smtp"),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: settingsKey });
      void queryClient.invalidateQueries({ queryKey: healthKey });
    },
  });
}

export interface BackupLocationInput {
  /** Empty goes back to the default folder. */
  path: string;
  move_existing: boolean;
}

export function useChangeBackupsDir() {
  return useMutation({
    mutationFn: (body: BackupLocationInput) => api.post<{ task_id: number }>("/settings/backups-dir", body),
  });
}

export function useTestSmtp() {
  return useMutation({ mutationFn: () => api.post<void>("/settings/smtp/test") });
}
