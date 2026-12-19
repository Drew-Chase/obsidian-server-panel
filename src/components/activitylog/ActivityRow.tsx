import { Icon } from "@iconify-icon/react";
import { format, formatDistanceToNow } from "date-fns";
import { Link } from "react-router";
import type { ActivityEntry } from "../../api/activity";
import { actionLabel, categoryIcon, SOURCE_LABELS } from "./labels";

interface ActivityRowProps {
  entry: ActivityEntry;
  showServer: boolean;
}

function actorName(entry: ActivityEntry): string {
  if (entry.username) return entry.username;
  return entry.source === "schedule" ? "Schedule" : "Obsidian";
}

export function ActivityRow({ entry, showServer }: ActivityRowProps) {
  const at = new Date(entry.created_at);
  const server = entry.instance_name ?? "Deleted server";

  return (
    <li className="flex items-start gap-3 py-3">
      <span className="mt-0.5 grid size-8 shrink-0 place-items-center rounded-control bg-raised text-ink-2">
        <Icon icon={categoryIcon(entry.action)} width={16} height={16} />
      </span>
      <div className="min-w-0 flex-1 space-y-0.5">
        <p className="text-sm text-ink-1">
          <span className="font-medium text-ink-0">{actorName(entry)}</span> {actionLabel(entry.action)}
          {entry.target && <span className="ml-1.5 break-all font-mono text-[12px] text-ink-2">{entry.target}</span>}
        </p>
        {entry.details && <p className="break-words text-xs text-ink-3">{entry.details}</p>}
        <p className="flex flex-wrap items-center gap-x-2 font-mono text-[11px] tracking-wide text-ink-4 uppercase">
          {showServer &&
            (entry.instance_id !== null ? (
              <Link to={`/instances/${entry.instance_id}/activity`} className="text-ink-3 normal-case hover:text-accent">
                {server}
              </Link>
            ) : (
              <span className="normal-case">{server}</span>
            ))}
          <span>{SOURCE_LABELS[entry.source] ?? entry.source}</span>
          {entry.ip && <span>{entry.ip}</span>}
        </p>
      </div>
      <time
        dateTime={entry.created_at}
        title={format(at, "PPpp")}
        className="shrink-0 pt-0.5 text-right font-mono text-[11px] text-ink-3 uppercase"
      >
        {formatDistanceToNow(at, { addSuffix: true })}
      </time>
    </li>
  );
}
