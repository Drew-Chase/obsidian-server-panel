import type { RouteState } from "../../api/instances";
import type { HostingInfo, PublishedPort } from "../../api/types";
import type { Tone } from "../ui/tone";

export const MAX_SLUG_LENGTH = 63;

/** Mirrors the panel's `slug::slugify`: lower-case ASCII letters and digits joined by single hyphens. */
export function slugify(name: string): string {
  return name
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, MAX_SLUG_LENGTH)
    .replace(/-+$/, "");
}

/** The same DNS label checks the panel makes before it looks at reserved names, abuse and other servers. */
export function slugError(slug: string): string | null {
  if (slug === "") return "Enter an address.";
  if (slug.length > MAX_SLUG_LENGTH) return `Use at most ${MAX_SLUG_LENGTH} characters.`;
  const invalid = [...slug].find((char) => !/[a-z0-9-]/.test(char));
  if (invalid !== undefined) return `Use only a–z, 0–9 and hyphens, not “${invalid}”.`;
  if (slug.startsWith("-") || slug.endsWith("-")) return "Start and end with a letter or a digit.";
  if (slug.slice(2, 4) === "--") return "The third and fourth characters can't both be hyphens.";
  return null;
}

export function normalizeSlug(input: string): string {
  return input.trim().toLowerCase();
}

/** The slug a server named `name` gets when none is typed, or `null` when the name gives no usable label. */
export function suggestSlug(name: string): string | null {
  const slug = slugify(name);
  return slugError(slug) === null ? slug : null;
}

export function publishedPorts(ports: PublishedPort[], protocol: "tcp" | "udp"): number[] {
  return ports
    .filter((published) => published.purpose === "extra" && (published.protocol === protocol || published.protocol === "both"))
    .map((published) => published.port);
}

interface AddressTarget {
  slug: string;
  bedrock: boolean;
  port: number | null;
}

/**
 * What players will type for a server on a hosted panel: `{slug}.{account}.{domain}` for Java, or the account host
 * and a published UDP port for Bedrock, which carries no server name.
 */
export function hostedAddress(hosting: Pick<HostingInfo, "account_host" | "published_ports">, target: AddressTarget): string | null {
  if (target.bedrock) {
    const published = target.port !== null && publishedPorts(hosting.published_ports, "udp").includes(target.port);
    return published ? `${hosting.account_host}:${target.port}` : null;
  }
  return slugError(target.slug) === null ? `${target.slug}.${hosting.account_host}` : null;
}

const ROUTES: Record<RouteState, { label: string; tone: Tone }> = {
  routed: { label: "Routed: players can join", tone: "green" },
  asleep: { label: "Asleep: the first player to join wakes it", tone: "secondary" },
  not_routed: { label: "Not routed: players cannot join yet", tone: "rose" },
  unknown: { label: "Route state unknown", tone: "neutral" },
};

export function routeLabel(state: RouteState): string {
  return (ROUTES[state] ?? ROUTES.unknown).label;
}

export function routeTone(state: RouteState): Tone {
  return (ROUTES[state] ?? ROUTES.unknown).tone;
}
