import {
  WebAuthnError,
  browserSupportsWebAuthn,
  startAuthentication,
  startRegistration,
  type PublicKeyCredentialCreationOptionsJSON,
  type PublicKeyCredentialRequestOptionsJSON,
} from "@simplewebauthn/browser";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { LoginResponse } from "./auth";
import { api } from "./client";
import { currentUserKey, useHealth } from "./session";

export interface PasskeyInfo {
  id: number;
  name: string;
  rp_id: string;
  created_at: string;
  last_used_at: string | null;
}

interface PasskeyPrompt<Options> {
  ceremony: string;
  options: Options;
}

/** Why passkeys can't be used on this page, or `null` when they can. */
export type PasskeyBlocker = "insecure" | "no-public-url" | "other-origin" | "unsupported";

const passkeysKey = ["account", "passkeys"] as const;

export function usePasskeySupport(): { blocker: PasskeyBlocker | null; origin: string | null; isPending: boolean } {
  const health = useHealth();
  const origin = health.data?.passkey_origin ?? null;
  let blocker: PasskeyBlocker | null = null;
  if (!window.isSecureContext) blocker = "insecure";
  else if (!origin) blocker = "no-public-url";
  else if (origin !== window.location.origin) blocker = "other-origin";
  else if (!browserSupportsWebAuthn()) blocker = "unsupported";
  return { blocker, origin, isPending: health.isPending };
}

export function passkeyErrorMessage(error: unknown): string {
  if (error instanceof WebAuthnError) {
    if (error.code === "ERROR_AUTHENTICATOR_PREVIOUSLY_REGISTERED") return "This device already has a passkey for your account.";
    if (error.name === "NotAllowedError") return "The passkey prompt was cancelled or timed out.";
  }
  return error instanceof Error ? error.message : "Something went wrong. Try again.";
}

export function usePasskeys(enabled = true) {
  return useQuery({ queryKey: passkeysKey, queryFn: () => api.get<PasskeyInfo[]>("/account/passkeys"), enabled });
}

export function useAddPasskey() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (name: string) => {
      const prompt = await api.post<PasskeyPrompt<PublicKeyCredentialCreationOptionsJSON>>("/account/passkeys/options");
      const credential = await startRegistration({ optionsJSON: prompt.options });
      return api.post<PasskeyInfo>("/account/passkeys", { ceremony: prompt.ceremony, name, credential });
    },
    onSuccess: () => queryClient.invalidateQueries({ queryKey: passkeysKey }),
  });
}

export function useDeletePasskey() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: number) => api.delete(`/account/passkeys/${id}`),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: passkeysKey }),
  });
}

export function usePasskeySignIn() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async () => {
      const prompt = await api.post<PasskeyPrompt<PublicKeyCredentialRequestOptionsJSON>>("/auth/passkey/options");
      const credential = await startAuthentication({ optionsJSON: prompt.options });
      return api.post<LoginResponse>("/auth/passkey", { ceremony: prompt.ceremony, credential });
    },
    onSuccess: ({ user }) => {
      if (user) queryClient.setQueryData(currentUserKey, user);
    },
  });
}
