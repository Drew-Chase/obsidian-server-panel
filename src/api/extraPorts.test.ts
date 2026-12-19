import { describe, expect, it } from "vitest";
import { firewallCommands } from "./extraPorts";

describe("firewallCommands", () => {
  it("allows the game port alone when there are no extra ports", () => {
    expect(firewallCommands(25565, [])).toEqual(["sudo ufw allow 25565/tcp"]);
  });

  it("groups ports by protocol, sorted and without duplicates", () => {
    const extras = [
      { port: 24454, protocol: "udp" as const },
      { port: 8192, protocol: "tcp" as const },
      { port: 25565, protocol: "udp" as const },
      { port: 25565, protocol: "tcp" as const },
    ];
    expect(firewallCommands(25565, extras)).toEqual(["sudo ufw allow 8192,25565/tcp", "sudo ufw allow 24454,25565/udp"]);
  });

  it("splits rules at the 15 ports ufw accepts", () => {
    const extras = Array.from({ length: 16 }, (_, index) => ({ port: 30000 + index, protocol: "udp" as const }));
    const rules = firewallCommands(25565, extras);
    expect(rules).toHaveLength(3);
    expect(rules[1]).toBe(`sudo ufw allow ${extras.slice(0, 15).map((extra) => extra.port).join(",")}/udp`);
    expect(rules[2]).toBe("sudo ufw allow 30015/udp");
  });

  it("opens a Bedrock server's game port over UDP", () => {
    expect(firewallCommands(19132, [], "udp")).toEqual(["sudo ufw allow 19132/udp"]);
  });
});
