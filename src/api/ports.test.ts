import { describe, expect, it } from "vitest";
import { formatRange, parseRange, rangeError, sameRange, type PortOverview } from "./ports";

const overview = (range: PortOverview["range"]): PortOverview => ({
  range,
  pinned: false,
  used: [],
  free: [],
  free_count: null,
  next_free: null,
});

describe("parseRange", () => {
  it("reads ranges, single ports and blank text", () => {
    expect(parseRange("30000-30019")).toEqual({ start: 30000, end: 30019 });
    expect(parseRange(" 30000 – 30019 ")).toEqual({ start: 30000, end: 30019 });
    expect(parseRange("25565")).toEqual({ start: 25565, end: 25565 });
    expect(parseRange("  ")).toBe("none");
  });

  it("refuses text that is not a range", () => {
    expect(parseRange("30019-30000")).toBeNull();
    expect(parseRange("0-10")).toBeNull();
    expect(parseRange("60000-70000")).toBeNull();
    expect(parseRange("a-b")).toBeNull();
  });

  it("round-trips the formatted range", () => {
    const range = { start: 30000, end: 30019 };
    expect(parseRange(formatRange(range))).toEqual(range);
    expect(formatRange({ start: 25565, end: 25565 })).toBe("25565");
  });
});

describe("rangeError", () => {
  it("allows any port without a range", () => {
    expect(rangeError(25565, overview(null))).toBeNull();
    expect(rangeError(25565, undefined)).toBeNull();
  });

  it("refuses ports outside the range", () => {
    const ranged = overview({ start: 30000, end: 30019 });
    expect(rangeError(30019, ranged)).toBeNull();
    expect(rangeError(30020, ranged)).toContain("30000–30019");
  });
});

describe("sameRange", () => {
  it("compares ranges and missing ranges", () => {
    expect(sameRange(null, null)).toBe(true);
    expect(sameRange({ start: 1, end: 2 }, { start: 1, end: 2 })).toBe(true);
    expect(sameRange({ start: 1, end: 2 }, null)).toBe(false);
  });
});
