import { useState, type FormEvent } from "react";
import type { IpBan } from "../../../api/instances";
import { Chip } from "../../ui/Chip";
import { GhostButton } from "../../ui/GhostButton";
import { Panel } from "../../ui/Panel";
import { FormField } from "../FormField";
import { formatExpiry } from "./banDuration";

interface IpBansPanelProps {
  bans: IpBan[];
  busy: boolean;
  error: Error | null;
  onBan: (ip: string) => void;
  onPardon: (ip: string) => void;
}

export function IpBansPanel({ bans, busy, error, onBan, onPardon }: IpBansPanelProps) {
  const [ip, setIp] = useState("");
  const trimmed = ip.trim();

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!trimmed) return;
    onBan(trimmed);
    setIp("");
  };

  return (
    <Panel title={`IP bans${bans.length ? ` · ${bans.length}` : ""}`}>
      {error && <p className="mb-4 text-sm text-rose">{error.message}</p>}
      {bans.length === 0 && <p className="mb-4 text-sm text-ink-3">No IP addresses are banned.</p>}
      <div className="mb-4 flex flex-col">
        {bans.map((ban) => {
          const until = formatExpiry(ban);
          return (
            <div key={ban.ip} className="flex flex-wrap items-center justify-between gap-2 border-t border-line py-3 first:border-t-0 first:pt-0">
              <div className="min-w-0">
                <p className="truncate font-mono text-sm text-ink-0">{ban.ip}</p>
                <p className="truncate text-xs text-ink-3" title={ban.reason ?? undefined}>
                  {ban.reason ?? "No reason given"}
                </p>
              </div>
              <div className="flex items-center gap-2">
                <Chip tone={until ? "amber" : "rose"}>{until ? `Until ${until}` : "Permanent"}</Chip>
                <GhostButton size="sm" isDisabled={busy} onPress={() => onPardon(ban.ip)}>
                  Pardon
                </GhostButton>
              </div>
            </div>
          );
        })}
      </div>
      <form className="flex flex-wrap items-end gap-3" onSubmit={submit}>
        <FormField label="Ban an IP address" value={ip} onChange={setIp} placeholder="203.0.113.7" className="min-w-40 flex-1" />
        <GhostButton type="submit" isDisabled={busy || !trimmed} className="text-rose">
          Ban IP
        </GhostButton>
      </form>
    </Panel>
  );
}
