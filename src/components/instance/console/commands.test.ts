import { describe, expect, it } from "vitest";
import { suggestCommands } from "./commands";

describe("suggestCommands", () => {
  it("suggests nothing for an empty line", () => {
    expect(suggestCommands("   ")).toEqual([]);
  });

  it("completes from the start of a command", () => {
    expect(suggestCommands("whitelist o")).toEqual(["whitelist off", "whitelist on"]);
    expect(suggestCommands("  xp")).toEqual(["xp add"]);
  });

  it("leaves out a command that is already complete and caps the list", () => {
    expect(suggestCommands("ban")).toEqual(["ban-ip"]);
    expect(suggestCommands("w").length).toBeLessThanOrEqual(6);
  });
});
