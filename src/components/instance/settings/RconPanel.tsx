import { useVisibility } from "../../../api/hosting";
import { useUpdateInstance, type InstanceView } from "../../../api/instances";
import { Panel } from "../../ui/Panel";
import { SwitchRow } from "../../ui/SwitchRow";

export function RconPanel({ view }: { view: InstanceView }) {
  const update = useUpdateInstance(view.id);
  const { firewallHints } = useVisibility();

  return (
    <Panel title="RCON">
      <div className="space-y-4">
        <SwitchRow
          label="Let the panel use RCON"
          description={`The panel reads TPS and MSPT over RCON, and the world map can read player positions with it. The panel sets a random password, and the port is never forwarded.${firewallHints ? " Minecraft listens on every network interface, so block the port in your firewall on a public server." : ""} The change applies the next time the server starts.`}
          isSelected={view.rcon_enabled}
          isDisabled={update.isPending}
          onChange={(rcon_enabled) => update.mutate({ rcon_enabled })}
        />
        <p className="font-mono text-xs text-ink-3">Port {view.rcon_port ?? "assigned on the next start"}</p>
        {update.error && <p className="text-sm text-rose">{update.error.message}</p>}
      </div>
    </Panel>
  );
}
