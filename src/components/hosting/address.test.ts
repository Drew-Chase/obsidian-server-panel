import { describe, expect, it } from "vitest";
import type { HostingInfo } from "../../api/types";
import { hostedAddress, normalizeSlug, publishedPorts, routeLabel, routeTone, slugError, slugify, suggestSlug } from "./address";

const hosting: Pick<HostingInfo, "account_host" | "published_ports"> = {
  account_host: "drew.play.example.com",
  published_ports: [
    { port: 30001, protocol: "udp", purpose: "extra" },
    { port: 30002, protocol: "both", purpose: "extra" },
    { port: 30003, protocol: "tcp", purpose: "extra" },
    { port: 30022, protocol: "tcp", purpose: "sftp" },
  ],
};

describe("slugs", () => {
  it("are made from names the way the panel makes them", () => {
    expect(slugify("Survival SMP")).toBe("survival-smp");
    expect(slugify("  Café -- Créatif!! ")).toBe("cafe-creatif");
    expect(slugify("Über_Server 2")).toBe("uber-server-2");
    expect(slugify("!!!")).toBe("");
    expect(slugify(`${"a".repeat(62)} b`)).toBe("a".repeat(62));
  });

  it("are refused when they are not a DNS label", () => {
    expect(slugError("survival")).toBeNull();
    expect(slugError("")).toMatch(/Enter/);
    expect(slugError("a".repeat(64))).toMatch(/63/);
    expect(slugError("Survival")).toMatch(/“S”/);
    expect(slugError("my_server")).toMatch(/“_”/);
    expect(slugError("-smp")).toMatch(/Start and end/);
    expect(slugError("smp-")).toMatch(/Start and end/);
    expect(slugError("xn--abc")).toMatch(/third and fourth/);
  });

  it("are suggested only when the name gives a usable label", () => {
    expect(suggestSlug("Creative World")).toBe("creative-world");
    expect(suggestSlug("ab--cd")).toBe("ab-cd");
    expect(suggestSlug("☃")).toBeNull();
  });

  it("are compared lower-case and without surrounding spaces", () => {
    expect(normalizeSlug("  Survival ")).toBe("survival");
  });
});

describe("hosted addresses", () => {
  it("put the server label in front of the account host for Java", () => {
    expect(hostedAddress(hosting, { slug: "survival", bedrock: false, port: 25570 })).toBe("survival.drew.play.example.com");
    expect(hostedAddress(hosting, { slug: "Bad Slug", bedrock: false, port: 25570 })).toBeNull();
  });

  it("use the account host and a published UDP port for Bedrock", () => {
    expect(hostedAddress(hosting, { slug: "bedrock", bedrock: true, port: 30001 })).toBe("drew.play.example.com:30001");
    expect(hostedAddress(hosting, { slug: "bedrock", bedrock: true, port: 30002 })).toBe("drew.play.example.com:30002");
    expect(hostedAddress(hosting, { slug: "bedrock", bedrock: true, port: 30003 })).toBeNull();
    expect(hostedAddress(hosting, { slug: "bedrock", bedrock: true, port: null })).toBeNull();
  });

  it("offer only the published ports meant for servers", () => {
    expect(publishedPorts(hosting.published_ports, "udp")).toEqual([30001, 30002]);
    expect(publishedPorts(hosting.published_ports, "tcp")).toEqual([30002, 30003]);
  });
});

describe("route states", () => {
  it("read as a tone and a sentence", () => {
    expect(routeTone("routed")).toBe("green");
    expect(routeTone("asleep")).toBe("secondary");
    expect(routeTone("not_routed")).toBe("rose");
    expect(routeLabel("not_routed")).toMatch(/cannot join/);
  });

  it("fall back for states a newer agent adds", () => {
    expect(routeTone("unknown")).toBe("neutral");
    expect(routeTone("rerouting" as never)).toBe("neutral");
  });
});
