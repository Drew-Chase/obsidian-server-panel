import { describe, expect, it } from "vitest";
import { acceptsLoader } from "./meta";

describe("acceptsLoader", () => {
  it("keeps Bedrock servers out of every install target list", () => {
    for (const kind of ["mod", "plugin", "datapack", "resourcepack", "world"] as const) {
      expect(acceptsLoader(kind, "bedrock")).toBe(false);
    }
    expect(acceptsLoader("plugin", "paper")).toBe(true);
    expect(acceptsLoader("datapack", "vanilla")).toBe(true);
  });
});
