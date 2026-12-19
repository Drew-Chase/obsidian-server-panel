import { describe, expect, it } from "vitest";
import type { InstanceStatus } from "../../api/instances";
import { isSleeping, statusLabel, statusTone } from "./status";

const stopped: InstanceStatus = { state: "stopped", pid: null, started_at: null, installing: false };

describe("sleeping servers", () => {
  it("show as sleeping while their listener waits for a player", () => {
    const sleeping = { ...stopped, sleeping: true };
    expect(isSleeping(sleeping)).toBe(true);
    expect(statusLabel(sleeping)).toBe("Sleeping");
    expect(statusTone(sleeping)).toBe("secondary");
  });

  it("show their real state once they start or install", () => {
    expect(statusLabel({ ...stopped, sleeping: true, state: "starting" })).toBe("Starting");
    expect(statusLabel({ ...stopped, sleeping: true, installing: true })).toBe("Installing");
    expect(statusLabel({ ...stopped, state: "crashed", sleeping: true })).toBe("Sleeping");
    expect(statusLabel(stopped)).toBe("Stopped");
  });
});
