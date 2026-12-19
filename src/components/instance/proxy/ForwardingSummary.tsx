import { Icon } from "@iconify-icon/react";
import type { InstanceView } from "../../../api/instances";
import type { Forwarding, LinkedServer, ProxyNetwork } from "../../../api/proxy";
import { Chip } from "../../ui/Chip";

const FORWARDING_LABEL: Record<Forwarding, string> = {
  modern: "MODERN FORWARDING",
  legacy: "BUNGEECORD FORWARDING",
  none: "NO FORWARDING",
};

const FORWARDING_TEXT: Record<Forwarding, string> = {
  modern: "Servers receive each player's real UUID, skin and IP, signed with a secret only the proxy and its servers know.",
  legacy: "Servers receive each player's real UUID, skin and IP through BungeeCord IP forwarding.",
  none: "Servers see every player as an offline player joining from 127.0.0.1, so skins and UUIDs do not match online play.",
};

function holdingBack(proxy: InstanceView, network: ProxyNetwork): LinkedServer[] {
  if (proxy.loader === "velocity") return network.servers.filter((server) => !server.support.modern);
  return network.servers.filter((server) => !server.support.legacy);
}

function advice(server: LinkedServer): string {
  if (server.loader === "fabric" || server.loader === "quilt") return `${server.server_name} needs the FabricProxy-Lite mod.`;
  if (server.support.legacy) return `${server.server_name} only understands BungeeCord forwarding. Paper 1.13 or newer reads modern forwarding.`;
  return `${server.server_name} cannot read forwarded player data.`;
}

export function ForwardingSummary({ proxy, network }: { proxy: InstanceView; network: ProxyNetwork }) {
  if (network.servers.length === 0) return null;
  const blockers = holdingBack(proxy, network);
  return (
    <div className="space-y-2 rounded-control border border-line bg-input/50 p-3">
      <Chip tone={network.forwarding === "none" ? "amber" : "green"}>{FORWARDING_LABEL[network.forwarding]}</Chip>
      <p className="text-xs text-ink-2">{FORWARDING_TEXT[network.forwarding]}</p>
      {blockers.length > 0 && (
        <ul className="space-y-1 text-xs text-amber">
          {blockers.map((server) => (
            <li key={server.server_id} className="flex items-center gap-2">
              <Icon icon="lucide:info" width={13} height={13} />
              {advice(server)}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
