import type { BanDetails } from "../../../api/instances";

export interface DurationChoice {
  id: string;
  label: string;
  seconds: number | null;
}

const HOUR = 3600;
const DAY = 24 * HOUR;

export const CUSTOM_DURATION = "custom";

export const DURATION_CHOICES: DurationChoice[] = [
  { id: "forever", label: "Permanent", seconds: null },
  { id: "1h", label: "1 hour", seconds: HOUR },
  { id: "6h", label: "6 hours", seconds: 6 * HOUR },
  { id: "1d", label: "1 day", seconds: DAY },
  { id: "7d", label: "7 days", seconds: 7 * DAY },
  { id: "30d", label: "30 days", seconds: 30 * DAY },
  { id: "90d", label: "90 days", seconds: 90 * DAY },
];

export const DURATION_OPTIONS = [...DURATION_CHOICES, { id: CUSTOM_DURATION, label: "Custom (hours)", seconds: null }];

export function durationSeconds(choice: string, customHours: string): number | null | "invalid" {
  if (choice === CUSTOM_DURATION) {
    const hours = Number(customHours);
    return Number.isFinite(hours) && hours >= 1 / 60 ? Math.round(hours * HOUR) : "invalid";
  }
  return DURATION_CHOICES.find((entry) => entry.id === choice)?.seconds ?? null;
}

export function formatExpiry(ban: BanDetails | null): string | null {
  if (!ban?.expires) return null;
  return new Date(ban.expires * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}
