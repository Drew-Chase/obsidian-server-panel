import { describe, expect, it } from "vitest";
import { formatBytes, formatRatio, labelTone } from "./format";

describe("backup formatting", () => {
  it("drops the decimal once a size reaches two digits", () => {
    expect(formatBytes(-5)).toBe("0 B");
    expect(formatBytes(1023)).toBe("1023 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(15 * 1024 * 1024)).toBe("15 MB");
  });

  it("shows the dedup ratio with one decimal", () => {
    expect(formatRatio(3.14159)).toBe("3.1×");
  });

  it("highlights manual and scheduled snapshots", () => {
    expect(labelTone("manual")).toBe("secondary");
    expect(labelTone("scheduled")).toBe("secondary");
    expect(labelTone("pre-restore")).toBe("neutral");
  });
});
