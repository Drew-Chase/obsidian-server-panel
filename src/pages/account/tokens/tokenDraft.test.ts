import { describe, expect, it } from "vitest";
import type { ApiTokenInfo } from "../../../api/auth";
import { CUSTOM_EXPIRY, EMPTY_DRAFT, NEVER_EXPIRES, draftProblem, isLimited, limitSummary, splitAddresses, toRequest } from "./tokenDraft";

const named = { ...EMPTY_DRAFT, name: " ci " };

function token(overrides: Partial<ApiTokenInfo>): ApiTokenInfo {
  return {
    id: 1,
    name: "ci",
    created_at: "2026-01-01T00:00:00Z",
    expires_at: null,
    last_used_at: null,
    last_used_ip: null,
    permissions: null,
    instance_ids: null,
    allowed_ips: [],
    ...overrides,
  };
}

describe("token drafts", () => {
  it("sends only the limits that were switched on", () => {
    expect(toRequest(named)).toEqual({ name: "ci", allowed_ips: [], expires_in_days: 90 });
    expect(toRequest({ ...named, expiry: NEVER_EXPIRES, limitServers: true, instanceIds: [3], permissions: ["console.read"] })).toEqual({
      name: "ci",
      allowed_ips: [],
      instance_ids: [3],
    });
    expect(toRequest({ ...named, limitPermissions: true, permissions: ["power.start"] }).permissions).toEqual(["power.start"]);
  });

  it("expires a custom date at the end of that day", () => {
    const request = toRequest({ ...named, expiry: CUSTOM_EXPIRY, customDate: "2030-05-17" });
    const at = new Date(request.expires_at ?? "");
    expect([at.getFullYear(), at.getMonth(), at.getDate(), at.getHours()]).toEqual([2030, 4, 17, 23]);
    expect(request.expires_in_days).toBeUndefined();
  });

  it("explains what is missing before the form can be sent", () => {
    const now = new Date(2030, 0, 10, 12);
    expect(draftProblem(EMPTY_DRAFT, now)).toMatch(/name/);
    expect(draftProblem({ ...named, expiry: CUSTOM_EXPIRY }, now)).toMatch(/expiry date/);
    expect(draftProblem({ ...named, expiry: CUSTOM_EXPIRY, customDate: "2030-01-09" }, now)).toMatch(/future/);
    expect(draftProblem({ ...named, expiry: CUSTOM_EXPIRY, customDate: "2030-01-10" }, now)).toBeNull();
    expect(draftProblem({ ...named, limitServers: true }, now)).toMatch(/server/);
    expect(draftProblem({ ...named, limitPermissions: true }, now)).toMatch(/permission/);
  });

  it("accepts addresses separated by commas, spaces or lines", () => {
    expect(splitAddresses(" 10.0.0.0/8,\n203.0.113.4 ; 2001:db8::/32 ")).toEqual(["10.0.0.0/8", "203.0.113.4", "2001:db8::/32"]);
  });

  it("summarises a token's limits", () => {
    const names = new Map([[3, "Survival"]]);
    expect(isLimited(token({}))).toBe(false);
    expect(limitSummary(token({}), names)).toEqual(["All servers", "All your permissions", "Any address"]);
    const limited = token({ instance_ids: [3, 9], permissions: ["console.read"], allowed_ips: ["10.0.0.0/8"] });
    expect(isLimited(limited)).toBe(true);
    expect(limitSummary(limited, names)).toEqual(["2 servers: Survival, #9", "1 permission", "From 10.0.0.0/8"]);
  });
});
