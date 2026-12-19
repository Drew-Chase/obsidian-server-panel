import { cn } from "@heroui/react";
import type { Player, PlayerAction } from "../../../api/instances";
import { Chip } from "../../ui/Chip";
import { GhostButton } from "../../ui/GhostButton";
import { formatExpiry } from "./banDuration";

interface PlayerRowProps {
  player: Player;
  disabled: boolean;
  onAction: (action: PlayerAction) => void;
  onBan: () => void;
  /** Bedrock servers have an allow list and no bans. */
  bedrock?: boolean;
}

export function PlayerRow({ player, disabled, onAction, onBan, bedrock = false }: PlayerRowProps) {
  const until = formatExpiry(player.ban);
  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-3 border-t border-line py-4 first:border-t-0 first:pt-0">
      <div className="flex min-w-48 flex-1 items-center gap-3">
        <span
          className={cn(
            "grid size-9 shrink-0 place-items-center rounded-control font-mono text-sm font-semibold uppercase",
            player.online ? "bg-green/12 text-green" : "bg-raised text-ink-3",
          )}
        >
          {player.name.charAt(0)}
        </span>
        <div className="min-w-0">
          <p className="truncate font-semibold text-ink-0">{player.name}</p>
          <p className="truncate font-mono text-[11px] text-ink-4" title={player.uuid ?? undefined}>
            {player.uuid ?? (bedrock ? "Bedrock player" : "UUID unknown")}
          </p>
          {player.ban?.reason && (
            <p className="truncate text-[11px] text-ink-3" title={player.ban.reason}>
              {player.ban.reason}
            </p>
          )}
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        {player.online && <Chip tone="green" pulse>Online</Chip>}
        {player.op && <Chip tone="secondary">Op</Chip>}
        {player.whitelisted && <Chip>{bedrock ? "Allowed" : "Whitelisted"}</Chip>}
        {player.banned && <Chip tone={until ? "amber" : "rose"}>{until ? `Banned until ${until}` : "Banned"}</Chip>}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <GhostButton size="sm" isDisabled={disabled} onPress={() => onAction(player.op ? "deop" : "op")}>
          {player.op ? "Deop" : "Op"}
        </GhostButton>
        <GhostButton size="sm" isDisabled={disabled} onPress={() => onAction(player.whitelisted ? "unwhitelist" : "whitelist")}>
          {bedrock ? (player.whitelisted ? "Disallow" : "Allow") : player.whitelisted ? "Unwhitelist" : "Whitelist"}
        </GhostButton>
        {player.online && (
          <GhostButton size="sm" isDisabled={disabled} onPress={() => onAction("kick")}>
            Kick
          </GhostButton>
        )}
        {!bedrock && (
          <GhostButton
            size="sm"
            isDisabled={disabled}
            onPress={() => (player.banned ? onAction("pardon") : onBan())}
            className={player.banned ? undefined : "text-rose"}
          >
            {player.banned ? "Pardon" : "Ban"}
          </GhostButton>
        )}
      </div>
    </div>
  );
}
