import { describe, expect, it } from "vitest";
import type { UpdateStatus } from "../../api/updates";
import { anchorOf, pinnedImage, showsUpdate, versionFromHash } from "./changelog";

const status = (overrides: Partial<UpdateStatus>): UpdateStatus => ({
  current_version: "0.4.2",
  latest_version: "0.5.0",
  update_available: true,
  checked_at: "2026-12-22T10:00:00Z",
  method: "install",
  check_enabled: true,
  ...overrides,
});

describe("versionFromHash", () => {
  it("reads a version with or without the v", () => {
    expect(versionFromHash("#v0.4.2")).toBe("0.4.2");
    expect(versionFromHash("#0.4.2")).toBe("0.4.2");
    expect(versionFromHash(`#${anchorOf("1.0.0")}`)).toBe("1.0.0");
  });

  it("ignores anything that is not a version", () => {
    expect(versionFromHash("")).toBeNull();
    expect(versionFromHash("#updates")).toBeNull();
    expect(versionFromHash("#v0.4")).toBeNull();
    expect(versionFromHash('#v0.4.2"><img>')).toBeNull();
  });
});

describe("showsUpdate", () => {
  it("shows an update to administrators", () => {
    expect(showsUpdate(status({}), true)).toBe(true);
    expect(showsUpdate(status({ method: "docker" }), true)).toBe(true);
  });

  it("stays quiet for other users, hosted panels and current versions", () => {
    expect(showsUpdate(status({}), false)).toBe(false);
    expect(showsUpdate(status({ method: "managed" }), true)).toBe(false);
    expect(showsUpdate(status({ update_available: false }), true)).toBe(false);
    expect(showsUpdate(undefined, true)).toBe(false);
  });
});

describe("pinnedImage", () => {
  it("tags the image with the bare version, as the releases do", () => {
    expect(pinnedImage("0.5.0")).toBe("ghcr.io/drew-chase/obsidian-server-panel:0.5.0");
  });
});
