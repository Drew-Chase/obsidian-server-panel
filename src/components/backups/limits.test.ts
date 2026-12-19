import { describe, expect, it } from "vitest";
import { describeUsage, parseLimits, toLimitsDraft, usageShare } from "./limits";

const GIB = 1024 ** 3;

describe("backup limits", () => {
  it("treats blank fields as unlimited", () => {
    expect(parseLimits({ count: " ", gigabytes: "" })).toEqual({ max_count: null, max_bytes: null });
  });

  it("reads gigabytes and round-trips them through the draft", () => {
    const limits = parseLimits({ count: "5", gigabytes: "1.5" });
    expect(limits).toEqual({ max_count: 5, max_bytes: 1.5 * GIB });
    expect(toLimitsDraft({ max_count: 5, max_bytes: 1.5 * GIB })).toEqual({ count: "5", gigabytes: "1.5" });
  });

  it("refuses counts that are not whole numbers and negative sizes", () => {
    expect(typeof parseLimits({ count: "2.5", gigabytes: "" })).toBe("string");
    expect(typeof parseLimits({ count: "", gigabytes: "-1" })).toBe("string");
    expect(typeof parseLimits({ count: "", gigabytes: "lots" })).toBe("string");
  });

  it("measures usage against the tightest limit", () => {
    const limits = { max_count: 10, max_bytes: 4 * GIB };
    expect(usageShare({ count: 5, stored_bytes: 3 * GIB }, limits)).toBe(0.75);
    expect(usageShare({ count: 0, stored_bytes: 0 }, { max_count: 0, max_bytes: null })).toBe(1);
    expect(describeUsage({ count: 5, stored_bytes: GIB }, limits)).toBe("5 of 10 backups · 1.0 GB of 4.0 GB stored");
  });
});
