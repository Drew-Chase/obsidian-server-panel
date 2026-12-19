import { isBedrock, isProxy, type LoaderKind } from "../../api/loaders";

export interface LoaderMeta {
  label: string;
  icon: string;
  blurb: string;
}

export const LOADER_META: Record<LoaderKind, LoaderMeta> = {
  vanilla: { label: "Vanilla", icon: "lucide:box", blurb: "Official Mojang server" },
  fabric: { label: "Fabric", icon: "lucide:feather", blurb: "Lightweight mod loader" },
  quilt: { label: "Quilt", icon: "lucide:layers", blurb: "Fabric-compatible fork" },
  forge: { label: "Forge", icon: "lucide:hammer", blurb: "Classic large mod ecosystem" },
  neo_forge: { label: "NeoForge", icon: "lucide:anvil", blurb: "Modern Forge successor" },
  paper: { label: "Paper", icon: "lucide:scroll", blurb: "High-performance plugins" },
  purpur: { label: "Purpur", icon: "lucide:sparkles", blurb: "Paper fork with extras" },
  folia: { label: "Folia", icon: "lucide:leaf", blurb: "Paper on many threads" },
  spigot: { label: "Spigot", icon: "lucide:puzzle", blurb: "Built with BuildTools" },
  craft_bukkit: { label: "CraftBukkit", icon: "lucide:package", blurb: "Built with BuildTools" },
  velocity: { label: "Velocity", icon: "lucide:network", blurb: "Modern proxy for many servers" },
  waterfall: { label: "Waterfall", icon: "lucide:waves", blurb: "Paper's BungeeCord fork" },
  bungee_cord: { label: "BungeeCord", icon: "lucide:git-fork", blurb: "The original proxy" },
  bedrock: { label: "Bedrock", icon: "lucide:smartphone", blurb: "For phones, consoles and Windows" },
  custom: { label: "Custom jar", icon: "lucide:upload", blurb: "Bring your own server.jar" },
};

/** BungeeCord is released as numbered builds, the other proxies as versions of their own. */
export function versionLabel(kind: LoaderKind | null): string {
  if (kind === "bungee_cord") return "BungeeCord build";
  if (isBedrock(kind)) return "Bedrock version";
  if (kind && isProxy(kind)) return `${LOADER_META[kind].label} version`;
  return "Minecraft version";
}

/** The chip text for an instance's version: `MC 1.21.4` for a game server, `VELOCITY 3.4.0` for a proxy. */
export function versionChip(kind: LoaderKind, version: string): string {
  return isProxy(kind) || isBedrock(kind) ? `${LOADER_META[kind].label.toUpperCase()} ${version}` : `MC ${version}`;
}
