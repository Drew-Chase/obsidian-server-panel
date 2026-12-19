import { describe, expect, it } from "vitest";
import { fullestQuota, parseResourceLimits, quotaShare, sameLimits, toResourceDraft } from "./limits";

describe("resource limits", () => {
  it("round-trip through the form", () => {
    const limits = { memory_limit_mb: 6144, disk_limit_gb: 40 };
    expect(parseResourceLimits(toResourceDraft(limits))).toEqual(limits);
    expect(toResourceDraft({ memory_limit_mb: null, disk_limit_gb: null })).toEqual({ memoryMb: "", diskGb: "" });
  });

  it("read blank fields as no limit", () => {
    expect(parseResourceLimits({ memoryMb: " ", diskGb: "" })).toEqual({ memory_limit_mb: null, disk_limit_gb: null });
  });

  it("refuse zero, fractions and words", () => {
    expect(parseResourceLimits({ memoryMb: "0", diskGb: "" })).toMatch(/memory/);
    expect(parseResourceLimits({ memoryMb: "", diskGb: "1.5" })).toMatch(/disk/);
    expect(parseResourceLimits({ memoryMb: "lots", diskGb: "" })).toMatch(/memory/);
    expect(parseResourceLimits({ memoryMb: String(16 * 1024 * 1024 + 1), diskGb: "" })).toMatch(/memory/);
  });

  it("compare by value", () => {
    expect(sameLimits({ memory_limit_mb: 1, disk_limit_gb: null }, { memory_limit_mb: 1, disk_limit_gb: null })).toBe(true);
    expect(sameLimits({ memory_limit_mb: 1, disk_limit_gb: null }, { memory_limit_mb: 1, disk_limit_gb: 2 })).toBe(false);
  });
});

describe("disk quotas", () => {
  it("report the one closest to full", () => {
    const panel = { label: "this panel", used_bytes: 30, limit_bytes: 100 };
    const user = { label: "drew's servers", used_bytes: 9, limit_bytes: 10 };
    expect(fullestQuota([panel, user])).toBe(user);
    expect(fullestQuota([])).toBeUndefined();
  });

  it("cap the share at full", () => {
    expect(quotaShare({ used_bytes: 150, limit_bytes: 100 })).toBe(1);
    expect(quotaShare({ used_bytes: 0, limit_bytes: 0 })).toBe(1);
    expect(quotaShare({ used_bytes: 25, limit_bytes: 100 })).toBe(0.25);
  });
});
