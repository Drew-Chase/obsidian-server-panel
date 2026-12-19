import { formatRange, purposeLabel, type PortMove, type PortOverview, type PortRange } from "../../api/ports";
import { PortUsage } from "../../components/ports/PortUsage";
import { FormField } from "../account/FormField";

interface PortRangeFieldProps {
  value: string;
  onChange: (value: string) => void;
  /** The parsed value: a range, "none", or null when it does not parse. */
  parsed: PortRange | "none" | null;
  overview: PortOverview | undefined;
}

export function PortRangeField({ value, onChange, parsed, overview }: PortRangeFieldProps) {
  const pinned = overview?.pinned ?? false;
  const range = parsed !== null && parsed !== "none" ? parsed : null;
  const outside = range
    ? (overview?.used ?? []).filter((used) => used.owned && used.instance_id !== null && (used.port < range.start || used.port > range.end))
    : [];
  const moving = outside.filter((used) => !used.purpose.startsWith("extra:"));
  const staying = outside.filter((used) => used.purpose.startsWith("extra:"));
  return (
    <div className="space-y-2.5">
      <FormField
        label="Port range"
        value={value}
        onChange={onChange}
        placeholder="None"
        inputMode="numeric"
        autoComplete="off"
        isDisabled={pinned}
        error={parsed === null ? "Enter a range like 30000-30019, or leave it blank." : undefined}
        description={
          pinned
            ? "Set by OBSIDIAN_PORT_RANGES, so it can only be changed in the server configuration."
            : "Servers, web maps and extra ports of this user get ports from this range, for example 30000-30019. Leave blank for no range."
        }
      />
      {overview && (overview.range || overview.used.length > 0) && <PortUsage overview={overview} showUsed freeShown={8} />}
      {range && moving.length > 0 && (
        <p className="text-xs text-amber">
          Saving moves {moving.map((used) => `${used.instance_name ?? "a server"} (${used.port})`).join(", ")} to free ports in{" "}
          {formatRange(range)}. Running servers switch at their next start.
        </p>
      )}
      {range && staying.length > 0 && (
        <p className="text-xs text-amber">
          Extra ports {staying.map((used) => `${used.name ?? "port"} (${used.port})`).join(", ")} stay where they are, because the panel
          cannot edit their mods' configs. Move them in the server settings and in those configs.
        </p>
      )}
      {range && (
        <p className="text-xs text-ink-3">
          Allow {formatRange(range)} over TCP, and over UDP for extra ports that use it, in the host firewall so players can reach these
          servers.
        </p>
      )}
    </div>
  );
}

export function PortMoves({ moved }: { moved: PortMove[] }) {
  return (
    <div className="space-y-2">
      <p className="text-sm text-ink-2">The new range moved these ports:</p>
      <ul className="space-y-1.5">
        {moved.map((move) => (
          <li key={`${move.instance_id}/${move.purpose}`} className="text-xs">
            <span className="text-ink-1">
              {move.instance_name} · {purposeLabel(move.purpose)}
            </span>{" "}
            {move.to !== null ? (
              <span className="font-mono text-ink-2">
                {move.from} → {move.to}
              </span>
            ) : (
              <span className="text-rose">
                stayed on {move.from}: {move.error}
              </span>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}
