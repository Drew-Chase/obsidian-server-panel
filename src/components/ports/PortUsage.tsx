import { Button, cn } from "@heroui/react";
import { formatRange, purposeLabel, type PortOverview, type UsedPort } from "../../api/ports";
import { Chip } from "../ui/Chip";

interface PortUsageProps {
  overview: PortOverview | undefined;
  /** Makes the free ports buttons that fill in the port. */
  onPick?: (port: number) => void;
  showUsed?: boolean;
  freeShown?: number;
  className?: string;
}

function holder(used: UsedPort): string {
  const label = used.name ?? purposeLabel(used.purpose);
  const what = used.purpose === "game" ? "" : ` · ${label}`;
  if (used.instance_name) return `${used.instance_name}${what}`;
  if (used.instance_id === null && (["panel", "panel-https", "sftp"].includes(used.purpose))) return purposeLabel(used.purpose);
  return `Another server${what}`;
}

export function PortUsage({ overview, onPick, showUsed, freeShown = 12, className }: PortUsageProps) {
  if (!overview) return <div className={cn("h-16 animate-pulse rounded-control bg-input/60", className)} />;
  const { range, free, free_count: freeCount } = overview;
  const used = showUsed ? overview.used : [];
  return (
    <div className={cn("space-y-2.5 rounded-control border border-line bg-raised/40 p-3", className)}>
      <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">
        {range ? `Ports ${formatRange(range)} · ${freeCount ?? 0} free` : "No port range · any free port outside other users' ranges"}
        {overview.pinned && " · set by OBSIDIAN_PORT_RANGES"}
      </p>
      {free.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {free.slice(0, freeShown).map((port) =>
            onPick ? (
              <Button
                key={port}
                size="sm"
                variant="ghost"
                onPress={() => onPick(port)}
                className="h-7 rounded-control border border-line-strong px-2 font-mono text-xs"
              >
                {port}
              </Button>
            ) : (
              <Chip key={port}>{port}</Chip>
            ),
          )}
          {(freeCount ?? 0) > freeShown && <span className="self-center font-mono text-[11px] text-ink-4">+{(freeCount ?? 0) - freeShown} more</span>}
        </div>
      )}
      {range && freeCount === 0 && <p className="text-xs text-amber">Every port in this range is taken.</p>}
      {used.length > 0 && (
        <ul className="space-y-1">
          {used.map((entry) => (
            <li key={`${entry.port}/${entry.protocol}`} className="flex items-center gap-2 text-xs">
              <span className="w-12 font-mono text-ink-1">{entry.port}</span>
              <span className="min-w-0 flex-1 truncate text-ink-2">{holder(entry)}</span>
              {entry.protocol === "udp" && <Chip>UDP</Chip>}
              {!entry.in_range && <Chip tone="amber">Outside range</Chip>}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
