import { useMemo, useState } from "react";
import {
  hasPermission,
  useInstance,
  useIpBanAction,
  useIpBans,
  usePlayerAction,
  usePlayers,
  type BanOptions,
  type Player,
} from "../../../api/instances";
import { isBedrock } from "../../../api/loaders";
import { useInstanceId } from "../../../components/instance/useInstanceId";
import { AddPlayerForm } from "../../../components/instance/players/AddPlayerForm";
import { BanDialog } from "../../../components/instance/players/BanDialog";
import { IpBansPanel } from "../../../components/instance/players/IpBansPanel";
import { PlayerRow } from "../../../components/instance/players/PlayerRow";
import { EmptyState } from "../../../components/ui/EmptyState";
import { Panel } from "../../../components/ui/Panel";

function byOnlineThenName(a: Player, b: Player): number {
  return Number(b.online) - Number(a.online) || a.name.localeCompare(b.name);
}

type BanTarget = { kind: "player"; name: string } | { kind: "ip"; ip: string };

export function PlayersPanels() {
  const id = useInstanceId();
  const players = usePlayers(id);
  const action = usePlayerAction(id);
  const instance = useInstance(id);
  const canManage = instance.data ? hasPermission(instance.data, "players.manage") : false;
  const bedrock = isBedrock(instance.data?.loader);
  const ipBans = useIpBans(id, canManage && !bedrock);
  const ipAction = useIpBanAction(id);
  const [search, setSearch] = useState("");
  const [banTarget, setBanTarget] = useState<BanTarget | null>(null);

  const visible = useMemo(() => {
    const query = search.trim().toLowerCase();
    return (players.data ?? []).filter((player) => player.name.toLowerCase().includes(query)).sort(byOnlineThenName);
  }, [players.data, search]);

  const error = players.error ?? action.error;

  const confirmBan = async (options: BanOptions) => {
    if (!banTarget) return;
    if (banTarget.kind === "player") {
      await action.mutateAsync({ name: banTarget.name, action: "ban", ...options });
    } else {
      await ipAction.mutateAsync({ ip: banTarget.ip, ...options });
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col gap-5">
      <Panel
        className="flex min-h-fit flex-1 flex-col"
        title={`Players${players.data ? ` · ${players.data.length}` : ""}`}
        actions={
          <input
            type="search"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder="Filter"
            aria-label="Filter players"
            className="h-9 w-32 rounded-control border border-line bg-input px-3 text-sm text-ink-1 placeholder:text-ink-4 focus:border-accent"
          />
        }
      >
        {error && <p className="mb-4 text-sm text-rose">{error.message}</p>}
        {players.isPending && <p className="text-sm text-ink-3">Loading players…</p>}
        <div className="flex min-h-fit flex-1 flex-col">
          {players.data && visible.length === 0 && (
            <EmptyState
              className="flex-1 py-8"
              icon="lucide:users"
              title="No players yet"
              description="Players appear once they join, or when you add them by name."
            />
          )}
          {visible.map((player) => (
            <PlayerRow
              key={player.name}
              player={player}
              disabled={!canManage || action.isPending}
              onAction={(next) => action.mutate({ name: player.name, action: next })}
              onBan={() => setBanTarget({ kind: "player", name: player.name })}
              bedrock={bedrock}
            />
          ))}
        </div>
      </Panel>
      {canManage && (
        <>
          <Panel title="Add player">
            <AddPlayerForm
              instanceId={id}
              disabled={action.isPending}
              onAction={(name, next) => action.mutate({ name, action: next })}
              onBan={(name) => setBanTarget({ kind: "player", name })}
              bedrock={bedrock}
            />
            {bedrock ? (
              <p className="mt-4 text-xs text-ink-3">
                Bedrock lists players by gamertag, and the allow list applies once allow-list is on in Properties. Operators are
                stored by Xbox user id, so a player has to join once before they can be made an operator, or you can enter their
                Xbox user id. Bedrock Dedicated Server has no bans: take a player off the allow list instead.
              </p>
            ) : (
              <p className="mt-4 text-xs text-ink-3">
                Names are checked against Mojang, so players who never joined can be added while the server is stopped. A server
                with online-mode off uses offline UUIDs, which depend on the exact capitalisation, unless it sits behind an
                online-mode BungeeCord or Velocity proxy, which forwards Mojang UUIDs.
              </p>
            )}
          </Panel>
          {!bedrock && (
            <IpBansPanel
              bans={ipBans.data ?? []}
              busy={ipAction.isPending}
              error={ipBans.error ?? ipAction.error}
              onBan={(ip) => setBanTarget({ kind: "ip", ip })}
              onPardon={(ip) => ipAction.mutate({ ip, pardon: true })}
            />
          )}
        </>
      )}
      {banTarget && (
        <BanDialog
          title={banTarget.kind === "player" ? "Ban player" : "Ban IP address"}
          subject={banTarget.kind === "player" ? banTarget.name : banTarget.ip}
          onConfirm={confirmBan}
          onClose={() => setBanTarget(null)}
        />
      )}
    </div>
  );
}
