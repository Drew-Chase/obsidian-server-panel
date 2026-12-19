import { useQuery } from "@tanstack/react-query";
import { api } from "./client";
import { REFRESH_MS } from "./polling";

export type HttpsMode = "off" | "hosted" | "acme";
export type CertState = "pending" | "active" | "expired" | "failed";

export interface HttpsView {
  mode: HttpsMode;
  domains: string[];
  email: string | null;
  staging: boolean;
  https_port: number | null;
  state: CertState | null;
  issuer: string | null;
  not_before: string | null;
  not_after: string | null;
  renews_at: string | null;
  last_error: string | null;
  last_error_at: string | null;
}

export const httpsKey = ["settings", "https"] as const;

/** Polls while the first certificate is on its way, so the page shows it without a reload. */
export function useHttps() {
  return useQuery({
    queryKey: httpsKey,
    queryFn: () => api.get<HttpsView>("/settings/https"),
    refetchInterval: (query) => (query.state.data?.state === "pending" ? REFRESH_MS.list : false),
  });
}
