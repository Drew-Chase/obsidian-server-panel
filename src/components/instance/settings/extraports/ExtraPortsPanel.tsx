import { firewallCommands, useExtraPorts } from "../../../../api/extraPorts";
import { hasPermission, type InstanceView } from "../../../../api/instances";
import { isBedrock } from "../../../../api/loaders";
import { useInstancePorts } from "../../../../api/ports";
import { useIsolation } from "../../../../api/system";
import { CopyButton } from "../../../ui/CopyButton";
import { Panel } from "../../../ui/Panel";
import { useHostingInfo, useVisibility } from "../../../../api/hosting";
import { publishedPorts } from "../../../hosting/address";
import { AddExtraPort } from "./AddExtraPort";
import { ExtraPortRow } from "./ExtraPortRow";

export function ExtraPortsPanel({ view }: { view: InstanceView }) {
  const canEdit = hasPermission(view, "settings.edit");
  const ports = useExtraPorts(view.id);
  const overview = useInstancePorts(view.id, canEdit);
  const { data: isolation } = useIsolation();
  const extras = ports.data ?? [];
  const rules = firewallCommands(view.port, extras, isBedrock(view.loader) ? "udp" : "tcp");
  const { firewallHints, upnp } = useVisibility();
  const hosting = useHostingInfo();

  return (
    <Panel title="Extra ports">
      <div className="space-y-5">
        <p className="text-xs leading-relaxed text-ink-3">
          Voice chat, Geyser, Votifier and similar mods and plugins listen on ports of their own. Reserve them here so no other server
          takes them, then set the same port in the mod&apos;s config.
          {isolation?.tcp_bind && " Servers may only listen on their own TCP ports, so reserve a TCP port here before the start that needs it."}
        </p>
        {hosting && (
          <PublishedPorts
            tcp={publishedPorts(hosting.published_ports, "tcp")}
            udp={publishedPorts(hosting.published_ports, "udp")}
            host={hosting.account_host}
          />
        )}
        {ports.isError && <p className="text-sm text-rose">{ports.error.message}</p>}
        {extras.length > 0 && (
          <ul className="divide-y divide-line rounded-control border border-line bg-input/40 px-4">
            {extras.map((port) => (
              <ExtraPortRow key={port.id} instanceId={view.id} port={port} canEdit={canEdit} overview={overview.data} />
            ))}
          </ul>
        )}
        {canEdit && (
          <AddExtraPort
            instanceId={view.id}
            upnpDefault={upnp && view.upnp_enabled}
            showUpnp={upnp}
            overview={overview.data}
            takenNames={extras.map((port) => port.name)}
          />
        )}
        {firewallHints && (
          <div className="space-y-2">
            <div className="flex items-center justify-between gap-3">
              <p className="text-sm font-medium text-ink-2">Host firewall</p>
              <CopyButton value={rules.join("\n")} label="Copy rules" />
            </div>
            <p className="text-xs text-ink-3">Players need the server port and every extra port open. With ufw:</p>
            <pre className="overflow-x-auto rounded-control border border-line bg-input/60 px-3 py-2 font-mono text-xs text-ink-1">
              {rules.join("\n")}
            </pre>
          </div>
        )}
      </div>
    </Panel>
  );
}

function PublishedPorts({ tcp, udp, host }: { tcp: number[]; udp: number[]; host: string }) {
  if (tcp.length === 0 && udp.length === 0) {
    return <p className="text-xs text-amber">No ports are published to this account, so extra ports cannot be reached from outside.</p>;
  }
  return (
    <p className="text-xs leading-relaxed text-ink-3">
      Only ports published to this account reach the internet, at <code className="font-mono text-ink-2">{host}</code>. TCP:{" "}
      <span className="font-mono text-ink-2">{tcp.join(", ") || "none"}</span> · UDP:{" "}
      <span className="font-mono text-ink-2">{udp.join(", ") || "none"}</span>
    </p>
  );
}
