import { describe, expect, it } from "vitest";
import { createBody, INITIAL_DRAFT, isMemoryRange, isPortValid, missingField, settingsPatch, withDependentResets, type CreateDraft } from "./draft";

const ready: CreateDraft = { ...INITIAL_DRAFT, mcVersion: "1.21.4", name: "Survival", acceptEula: true };

describe("isPortValid", () => {
  it("treats an empty port as the next free one", () => {
    expect(isPortValid("")).toBe(true);
  });

  it.each(["1", "25565", "65535"])("accepts %s", (port) => {
    expect(isPortValid(port)).toBe(true);
  });

  it.each(["0", "65536", "-1", "25565.5", "abc"])("rejects %s", (port) => {
    expect(isPortValid(port)).toBe(false);
  });
});

describe("isMemoryRange", () => {
  it("needs a positive minimum that is not above the maximum", () => {
    expect(isMemoryRange(1024, 4096)).toBe(true);
    expect(isMemoryRange(4096, 4096)).toBe(true);
    expect(isMemoryRange(0, 4096)).toBe(false);
    expect(isMemoryRange(4097, 4096)).toBe(false);
    expect(isMemoryRange(1024.5, 4096)).toBe(false);
  });
});

describe("missingField", () => {
  it("is null once everything is filled in", () => {
    expect(missingField(ready)).toBeNull();
  });

  it("asks for the EULA last", () => {
    expect(missingField({ ...ready, acceptEula: false })).toBe("Accept the Minecraft EULA to continue.");
    expect(missingField({ ...ready, name: " ", acceptEula: false })).toBe("Give the server a name.");
  });

  it("needs a jar for a custom server", () => {
    const custom: CreateDraft = { ...ready, loader: "custom" };
    expect(missingField(custom)).toBe("Pick the server jar to upload.");
    expect(missingField({ ...custom, customJar: new File(["jar"], "server.jar") })).toBeNull();
  });

  it("rejects a bad port and an inverted memory range", () => {
    expect(missingField({ ...ready, port: "70000" })).toBe("Enter a port between 1 and 65535.");
    expect(missingField({ ...ready, memoryMinMb: 8192 })).toMatch(/^Minimum memory/);
  });
});

describe("withDependentResets", () => {
  it("clears the versions and jar when the server type changes", () => {
    const draft: CreateDraft = { ...ready, loaderVersion: "0.16.9", customJar: new File([""], "a.jar") };
    const next = withDependentResets(draft, { loader: "fabric" });
    expect(next).toMatchObject({ loader: "fabric", mcVersion: null, loaderVersion: null, customJar: null, name: "Survival" });
  });

  it("clears only the loader version when the Minecraft version changes", () => {
    const next = withDependentResets({ ...ready, loaderVersion: "0.16.9" }, { mcVersion: "1.20.1" });
    expect(next).toMatchObject({ mcVersion: "1.20.1", loaderVersion: null });
  });

  it("keeps the versions when the same type is picked again", () => {
    const draft = { ...ready, loaderVersion: "0.16.9" };
    expect(withDependentResets(draft, { loader: draft.loader })).toEqual(draft);
  });
});

describe("createBody", () => {
  it("sends trimmed text and the chosen Java", () => {
    const body = createBody({ ...ready, name: "  Survival  ", port: "25570", java: { kind: "runtime", id: 3 } });
    expect(body).toMatchObject({ name: "Survival", port: 25570, java_runtime_id: 3, java_component: null, accept_eula: true });
  });

  it("sends a Mojang download as a component and an empty port as null", () => {
    const body = createBody({ ...ready, java: { kind: "download", component: "java-runtime-delta" } });
    expect(body).toMatchObject({ port: null, java_runtime_id: null, java_component: "java-runtime-delta" });
  });
});

describe("Bedrock drafts", () => {
  const bedrock: CreateDraft = { ...ready, loader: "bedrock", mcVersion: "1.21.80.3", java: { kind: "runtime", id: 3 } };

  it("ignore Java, memory and JVM arguments", () => {
    expect(missingField({ ...bedrock, memoryMinMb: 0, jvmArgs: '"unclosed' })).toBeNull();
    expect(createBody(bedrock)).toMatchObject({ loader: "bedrock", java_runtime_id: null, java_component: null });
    expect(settingsPatch({ ...bedrock, autoStart: true })).toEqual({ auto_start: true });
  });
});

describe("hosted drafts", () => {
  it("send the typed address and let the panel pick the internal port", () => {
    const body = createBody({ ...ready, slug: " Survival-SMP ", port: "25570", upnpEnabled: true }, true);
    expect(body).toMatchObject({ slug: "survival-smp", port: null, upnp_enabled: null });
  });

  it("leave the address to the name when it is blank", () => {
    expect(createBody({ ...ready, slug: "  " }, true)).not.toHaveProperty("slug");
  });

  it("keep Bedrock's port, which must be a published one", () => {
    const body = createBody({ ...ready, loader: "bedrock", slug: "pocket", port: "30001" }, true);
    expect(body).toMatchObject({ port: 30001 });
    expect(body).not.toHaveProperty("slug");
  });

  it("refuse an address that is not a DNS label", () => {
    expect(missingField({ ...ready, slug: "my_server" })).toMatch(/^Address: /);
    expect(missingField({ ...ready, slug: "my-server" })).toBeNull();
  });

  it("send UPnP and the port as chosen on a self-hosted panel", () => {
    expect(createBody({ ...ready, port: "25570", upnpEnabled: true })).toMatchObject({ port: 25570, upnp_enabled: true });
  });

  it("leave UPnP to the panel default until the switch is flipped", () => {
    expect(createBody({ ...ready, upnpEnabled: null })).toMatchObject({ upnp_enabled: null });
    expect(createBody({ ...ready, upnpEnabled: false })).toMatchObject({ upnp_enabled: false });
  });
});
