import { describe, expect, it } from "vitest";
import { blankSchedule, defaultTrigger, describeStep, newStep, toInputDateTime, toInputTime, toWireDateTime, toWireTime } from "./model";

describe("schedule steps", () => {
  it("describes a step with its delay", () => {
    expect(describeStep(newStep("backup"))).toBe("Back up");
    expect(describeStep({ ...newStep("restart"), delay_secs: 30 })).toBe("Restart with countdown after 30s");
    expect(describeStep({ ...newStep("command"), action: { type: "command", line: "say hi" } })).toBe("Command: say hi");
  });

  it("starts a new schedule as a daily backup", () => {
    expect(blankSchedule()).toMatchObject({ enabled: true, trigger: { kind: "daily" }, steps: [{ action: { type: "backup" } }] });
  });

  it("schedules a one-off run in the future", () => {
    const trigger = defaultTrigger("once");
    if (trigger.kind !== "once") throw new Error("expected a one-off trigger");
    expect(new Date(trigger.at).getTime()).toBeGreaterThan(Date.now());
  });
});

describe("time fields", () => {
  it("converts between the inputs and the wire format", () => {
    expect(toInputTime("04:30:00")).toBe("04:30");
    expect(toWireTime("04:30")).toBe("04:30:00");
    expect(toWireTime("")).toBe("");
    expect(toInputDateTime("2026-12-18T09:15:00")).toBe("2026-12-18T09:15");
    expect(toWireDateTime("2026-12-18T09:15")).toBe("2026-12-18T09:15:00");
    expect(toWireDateTime("")).toBe("");
  });
});
