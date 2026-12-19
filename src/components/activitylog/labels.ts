import type { ActivitySource } from "../../api/activity";

export const ACTION_LABELS: Record<string, string> = {
  "instance.create": "created the server",
  "instance.update": "changed the server settings",
  "instance.delete": "deleted the server",
  "instance.install": "reinstalled the server software",
  "instance.icon": "changed the server icon",
  "instance.banner": "changed the banner",
  "instance.clone": "cloned the server to",
  "instance.template": "saved the server as the template",
  "instance.suspend": "suspended the server",
  "instance.unsuspend": "lifted the suspension of the server",
  "power.start": "started the server",
  "power.stop": "stopped the server",
  "power.restart": "restarted the server",
  "power.kill": "killed the server",
  "console.command": "ran",
  "files.write": "edited",
  "files.upload": "uploaded",
  "files.mkdir": "created the folder",
  "files.rename": "moved a file to",
  "files.delete": "deleted",
  "files.archive": "compressed files into",
  "files.extract": "extracted",
  "content.install": "installed",
  "content.upload": "uploaded",
  "content.update": "updated",
  "content.remove": "removed",
  "content.enable": "enabled",
  "content.disable": "disabled",
  "backups.create": "started a backup",
  "backups.restore": "restored the backup",
  "backups.delete": "deleted the backup",
  "backups.policy": "changed the backup policy",
  "backups.lock": "locked the backup",
  "backups.unlock": "unlocked the backup",
  "backups.limits": "changed the backup limits",
  "backups.upload": "made an off-site copy of the backup",
  "backups.offsite_delete": "deleted the off-site copy of the backup",
  "members.add": "added the member",
  "members.update": "changed the access of",
  "members.remove": "removed the member",
  "schedules.create": "created the schedule",
  "schedules.update": "changed the schedule",
  "schedules.delete": "deleted the schedule",
  "schedules.run": "ran the schedule",
  "webhooks.create": "added the webhook",
  "webhooks.update": "changed the webhook",
  "webhooks.delete": "removed the webhook",
  "players.manage": "managed the player",
  "settings.properties": "changed server.properties",
  "settings.maps": "changed the web map",
  "settings.worldmap": "changed the world map",
  "settings.proxy": "changed the proxy links",
  "migration.start": "started a migration to",
  "migration.rollback": "rolled back",
};

export interface Category {
  id: string;
  label: string;
  icon: string;
}

export const CATEGORIES: Category[] = [
  { id: "power", label: "Power", icon: "lucide:power" },
  { id: "console", label: "Console", icon: "lucide:terminal" },
  { id: "files", label: "Files", icon: "lucide:folder" },
  { id: "content", label: "Content", icon: "lucide:package" },
  { id: "backups", label: "Backups", icon: "lucide:archive" },
  { id: "members", label: "Members", icon: "lucide:users" },
  { id: "schedules", label: "Schedules", icon: "lucide:calendar-clock" },
  { id: "players", label: "Players", icon: "lucide:user-round" },
  { id: "webhooks", label: "Webhooks", icon: "lucide:webhook" },
  { id: "settings", label: "Settings", icon: "lucide:sliders-horizontal" },
  { id: "instance", label: "Server", icon: "lucide:server" },
  { id: "migration", label: "Migration", icon: "lucide:arrow-up-circle" },
];

export const SOURCE_LABELS: Record<ActivitySource, string> = {
  panel: "Panel",
  api: "API token",
  sftp: "SFTP",
  schedule: "Schedule",
  system: "System",
};

export const PERIODS = [
  { id: "day", label: "Last 24 hours", secs: 86_400 },
  { id: "week", label: "Last 7 days", secs: 7 * 86_400 },
  { id: "month", label: "Last 30 days", secs: 30 * 86_400 },
  { id: "all", label: "All time", secs: undefined },
] as const;

const FALLBACK_ICON = "lucide:activity";

export function actionLabel(action: string): string {
  return ACTION_LABELS[action] ?? action;
}

export function categoryIcon(action: string): string {
  const category = action.slice(0, action.indexOf("."));
  return CATEGORIES.find((entry) => entry.id === category)?.icon ?? FALLBACK_ICON;
}
