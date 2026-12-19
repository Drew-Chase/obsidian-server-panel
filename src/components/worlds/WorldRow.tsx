import { cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { worldDownloadUrl, type WorldInfo } from "../../api/worlds";
import { formatBytes } from "../backups/format";
import { Chip } from "../ui/Chip";
import { GhostButton } from "../ui/GhostButton";

interface WorldRowProps {
  instanceId: number;
  world: WorldInfo;
  /** Changes are refused while the server runs or another change is in progress. */
  locked: boolean;
  canSwitch: boolean;
  canReset: boolean;
  canDelete: boolean;
  onSwitch: () => void;
  onReset: () => void;
  onDelete: () => void;
}

export function WorldRow({ instanceId, world, locked, canSwitch, canReset, canDelete, onSwitch, onReset, onDelete }: WorldRowProps) {
  const level = world.level;
  return (
    <li className={cn("flex flex-wrap items-center gap-3 py-3", world.active && "rounded-control bg-accent-tint px-3")}>
      <Icon icon="lucide:globe" width={18} height={18} className={world.active ? "text-accent" : "text-ink-3"} />
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          <span className="truncate font-mono text-sm text-ink-0">{world.name}</span>
          {world.active && <Chip tone="accent">Active</Chip>}
          {level?.version && <Chip>{level.version}</Chip>}
          {level?.game_mode && <Chip>{level.game_mode}</Chip>}
          {level?.hardcore && <Chip tone="rose">Hardcore</Chip>}
        </div>
        <p className="font-mono text-[11px] text-ink-3">{details(world)}</p>
      </div>
      <div className="flex flex-wrap items-center gap-1.5">
        <a
          href={worldDownloadUrl(instanceId, world.name)}
          download
          className="inline-flex h-8 items-center rounded-control border border-line-strong bg-input px-3 text-sm font-medium text-ink-1 hover:bg-raised"
        >
          Download
        </a>
        {world.active
          ? canReset && (
              <GhostButton size="sm" isDisabled={locked} onPress={onReset}>
                Reset
              </GhostButton>
            )
          : canSwitch && (
              <GhostButton size="sm" isDisabled={locked} onPress={onSwitch}>
                Switch to
              </GhostButton>
            )}
        {!world.active && canDelete && (
          <GhostButton size="sm" isDisabled={locked} onPress={onDelete} className="text-rose">
            Delete
          </GhostButton>
        )}
      </div>
    </li>
  );
}

function details(world: WorldInfo): string {
  const parts = [formatBytes(world.size_bytes)];
  if (world.level?.seed) parts.push(`seed ${world.level.seed}`);
  const played = world.level?.last_played ?? world.modified * 1000;
  if (played > 0) {
    parts.push(`played ${new Date(played).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}`);
  }
  if (world.folders.length > 1) parts.push(world.folders.join(" + "));
  return parts.join(" · ");
}
