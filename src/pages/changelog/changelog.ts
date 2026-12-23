import type { Release, UpdateStatus } from "../../api/updates";

export const PANEL_IMAGE = "ghcr.io/drew-chase/obsidian-server-panel";
export const COMPOSE_UPDATE = "docker compose pull && docker compose up -d";
export const RELEASES_URL = "https://github.com/Drew-Chase/obsidian-server-panel/releases";

const VERSION_HASH = /^#?v?(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.+-]+)?)$/;

export function anchorOf(version: string): string {
  return `v${version}`;
}

/** `#v0.4.2` and `#0.4.2` both name version 0.4.2. */
export function versionFromHash(hash: string): string | null {
  return VERSION_HASH.exec(hash)?.[1] ?? null;
}

export function pinnedImage(version: string): string {
  return `${PANEL_IMAGE}:${version}`;
}

/** Only administrators can update, and a hosted panel is updated by its provider. */
export function showsUpdate(status: UpdateStatus | undefined, isAdmin: boolean): boolean {
  return status?.update_available === true && isAdmin && status.method !== "managed";
}

export function isLoaded(releases: Release[], version: string): boolean {
  return releases.some((release) => release.version === version);
}
