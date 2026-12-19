import { useQuery } from "@tanstack/react-query";
import { api } from "./client";
import type { CurrentUser, Health } from "./types";

export const TWO_FACTOR_SETUP_REQUIRED = "two_factor_setup_required";

export const healthKey = ["health"] as const;
export const currentUserKey = ["auth", "me"] as const;

export function useHealth() {
  return useQuery({
    queryKey: healthKey,
    queryFn: () => api.get<Health>("/health"),
  });
}

export function useCurrentUser(enabled = true) {
  return useQuery({
    queryKey: currentUserKey,
    queryFn: () => api.get<CurrentUser>("/auth/me"),
    enabled,
  });
}

/** An administrator requires two-factor and this account has not set it up, so the panel only allows enrolment. */
export function needsTwoFactorSetup(user: CurrentUser): boolean {
  return user.two_factor_policy !== "optional" && !user.totp_enabled;
}
