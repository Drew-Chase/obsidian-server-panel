import { describe, expect, it } from "vitest";
import type { Health, HostingInfo } from "../../api/types";
import { isManaged, showsGamePort, showsSlug, visibility } from "./visibility";

const info: HostingInfo = {
  domain: "play.example.com",
  account: "drew",
  account_host: "drew.play.example.com",
  managed: ["upnp", "public_url", "backups_dir", "port_ranges", "service_tokens", "suspension", "data_paths", "smtp"],
  published_ports: [],
};

const selfHosted: Pick<Health, "hosted" | "hosting"> = { hosted: false, hosting: null };
const hosted: Pick<Health, "hosted" | "hosting"> = { hosted: true, hosting: info };

describe("a self-hosted panel", () => {
  it("shows every setting", () => {
    const { hosted: isHosted, ...shown } = visibility(selfHosted);
    expect(isHosted).toBe(false);
    expect(Object.values(shown).every(Boolean)).toBe(true);
    expect(visibility(undefined)).toEqual(visibility(selfHosted));
  });

  it("keeps the game port and has no address labels", () => {
    expect(showsGamePort(visibility(selfHosted), "paper")).toBe(true);
    expect(showsSlug(visibility(selfHosted), "paper")).toBe(false);
  });
});

describe("a hosted panel", () => {
  const view = visibility(hosted);

  it("hides what the hosting provider runs", () => {
    expect(view).toEqual({
      hosted: true,
      upnp: false,
      firewallHints: false,
      publicUrl: false,
      backupsDir: false,
      provisioning: false,
      portRanges: false,
      suspendServer: false,
      dataPaths: false,
    });
  });

  it("hides the Java game port but keeps Bedrock's, which must be a published port", () => {
    expect(showsGamePort(view, "paper")).toBe(false);
    expect(showsGamePort(view, "bedrock")).toBe(true);
    expect(showsSlug(view, "fabric")).toBe(true);
    expect(showsSlug(view, "bedrock")).toBe(false);
  });

  it("marks only the settings the provider supplies as read-only", () => {
    expect(isManaged(hosted, "smtp")).toBe(true);
    expect(isManaged(hosted, "database_host")).toBe(false);
    expect(isManaged(selfHosted, "smtp")).toBe(false);
  });
});
