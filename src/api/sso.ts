import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { BASE, api } from "./client";
import { healthKey } from "./session";

export type AccountCreation = "existing_only" | "automatic";
export type AccountMatching = "none" | "email" | "username" | "external_id";

export interface OidcView {
  enabled: boolean;
  name: string;
  issuer: string;
  client_id: string;
  client_secret_set: boolean;
  scopes: string;
  account_creation: AccountCreation;
  matching: AccountMatching;
}

export interface OidcInput {
  enabled: boolean;
  name: string;
  issuer: string;
  client_id: string;
  /** Empty keeps the stored secret. */
  client_secret?: string;
  scopes: string;
  account_creation: AccountCreation;
  matching: AccountMatching;
}

export interface SsoSettingsView {
  source: "config" | "panel" | null;
  provider: OidcView | null;
  /** The redirect URI to register with the provider; `null` until the panel has a public URL. */
  callback_url: string | null;
  /** Why the provider from the environment is not used. */
  error: string | null;
}

export interface OidcCheck {
  issuer: string;
  authorization_endpoint: string;
  token_endpoint: string | null;
  userinfo_endpoint: string | null;
  scopes_supported: string[];
}

export interface SsoIdentity {
  id: number;
  issuer: string;
  email: string | null;
  created_at: string;
  last_used_at: string | null;
}

const settingsKey = ["settings", "sso"] as const;
const identitiesKey = ["account", "sso"] as const;

/** Opens the provider's sign-in page; the browser comes back to `next` signed in. */
export function startSsoSignIn(next: string) {
  window.location.assign(`${BASE}/auth/oidc/start?next=${encodeURIComponent(next)}`);
}

export function useSsoSettings() {
  return useQuery({ queryKey: settingsKey, queryFn: () => api.get<SsoSettingsView>("/settings/sso") });
}

export function useSaveSso() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (input: OidcInput) => api.put<SsoSettingsView>("/settings/sso", input),
    onSuccess: (view) => {
      queryClient.setQueryData(settingsKey, view);
      void queryClient.invalidateQueries({ queryKey: healthKey });
    },
  });
}

export function useRemoveSso() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => api.delete("/settings/sso"),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: settingsKey });
      void queryClient.invalidateQueries({ queryKey: healthKey });
    },
  });
}

export function useTestSso() {
  return useMutation({ mutationFn: (input?: OidcInput) => api.post<OidcCheck>("/settings/sso/test", input) });
}

export function useSsoIdentities(enabled = true) {
  return useQuery({ queryKey: identitiesKey, queryFn: () => api.get<SsoIdentity[]>("/account/sso"), enabled });
}

export function useConnectSso() {
  return useMutation({
    mutationFn: () => api.post<{ url: string }>("/account/sso"),
    onSuccess: ({ url }) => window.location.assign(url),
  });
}

export function useDisconnectSso() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => api.delete(`/account/sso/${id}`),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: identitiesKey }),
  });
}
