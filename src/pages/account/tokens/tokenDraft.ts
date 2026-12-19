import type { ApiTokenInfo, ApiTokenRequest } from "../../../api/auth";

export const CUSTOM_EXPIRY = "custom";
export const NEVER_EXPIRES = "never";

export interface TokenDraft {
  name: string;
  expiry: string;
  customDate: string;
  limitServers: boolean;
  instanceIds: number[];
  limitPermissions: boolean;
  permissions: string[];
  allowedIps: string;
}

export const EMPTY_DRAFT: TokenDraft = {
  name: "",
  expiry: "90",
  customDate: "",
  limitServers: false,
  instanceIds: [],
  limitPermissions: false,
  permissions: [],
  allowedIps: "",
};

export function splitAddresses(text: string): string[] {
  return text.split(/[\s,;]+/).filter(Boolean);
}

/** The end of the chosen day in the browser's time zone, so a token picked "until Friday" works all of Friday. */
export function endOfDay(date: string): Date | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) return null;
  const end = new Date(`${date}T23:59:59`);
  return Number.isNaN(end.getTime()) ? null : end;
}

export function draftProblem(draft: TokenDraft, now = new Date()): string | null {
  if (!draft.name.trim()) return "Give the token a name.";
  if (draft.expiry === CUSTOM_EXPIRY) {
    const end = endOfDay(draft.customDate);
    if (!end) return "Pick an expiry date.";
    if (end <= now) return "The expiry date must be in the future.";
  }
  if (draft.limitServers && draft.instanceIds.length === 0) return "Pick at least one server.";
  if (draft.limitPermissions && draft.permissions.length === 0) return "Pick at least one permission.";
  return null;
}

export function toRequest(draft: TokenDraft): ApiTokenRequest {
  const request: ApiTokenRequest = { name: draft.name.trim(), allowed_ips: splitAddresses(draft.allowedIps) };
  if (draft.expiry === CUSTOM_EXPIRY) request.expires_at = endOfDay(draft.customDate)?.toISOString() ?? null;
  else if (draft.expiry !== NEVER_EXPIRES) request.expires_in_days = Number(draft.expiry);
  if (draft.limitServers) request.instance_ids = draft.instanceIds;
  if (draft.limitPermissions) request.permissions = draft.permissions;
  return request;
}

function count(n: number, noun: string): string {
  return `${n} ${noun}${n === 1 ? "" : "s"}`;
}

export function isLimited(token: Pick<ApiTokenInfo, "permissions" | "instance_ids">): boolean {
  return token.permissions !== null || token.instance_ids !== null;
}

export function limitSummary(token: ApiTokenInfo, serverNames: ReadonlyMap<number, string>): string[] {
  const servers =
    token.instance_ids === null
      ? "All servers"
      : `${count(token.instance_ids.length, "server")}: ${token.instance_ids.map((id) => serverNames.get(id) ?? `#${id}`).join(", ")}`;
  const permissions = token.permissions === null ? "All your permissions" : count(token.permissions.length, "permission");
  const addresses = token.allowed_ips.length === 0 ? "Any address" : `From ${token.allowed_ips.join(", ")}`;
  return [servers, permissions, addresses];
}
