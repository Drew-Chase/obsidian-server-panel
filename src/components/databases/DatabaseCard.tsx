import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import type { InstanceDatabase } from "../../api/databases";
import { CopyButton } from "../../pages/account/CopyButton";
import { Chip } from "../ui/Chip";
import { GhostButton } from "../ui/GhostButton";

interface DatabaseCardProps {
  database: InstanceDatabase;
  busy: boolean;
  onRotate: () => void;
  onImport: () => void;
  onRemove: () => void;
}

const MASK = "••••••••••••••••";

export function DatabaseCard({ database, busy, onRotate, onImport, onRemove }: DatabaseCardProps) {
  const [revealed, setRevealed] = useState(false);
  const rows: { label: string; value: string; display?: string; secret?: boolean }[] = [
    { label: "Address", value: `${database.address}:${database.port}` },
    { label: "Database", value: database.name },
    { label: "Username", value: database.username },
    { label: "Password", value: database.password, display: revealed ? database.password : MASK, secret: true },
    { label: "JDBC URL", value: database.jdbc_url },
  ];

  return (
    <article className="rounded-panel border border-line bg-raised/40 p-4">
      <header className="mb-3 flex flex-wrap items-center gap-x-3 gap-y-2">
        <Icon icon="lucide:database" width={16} height={16} className="text-accent" />
        <h3 className="font-mono text-sm text-ink-0">{database.name}</h3>
        <Chip tone="secondary">{database.host_name}</Chip>
        <Chip>FROM {database.remote}</Chip>
        <div className="ml-auto flex flex-wrap items-center gap-2">
          <GhostButton size="sm" isDisabled={busy} onPress={onRotate}>
            <Icon icon="lucide:key-round" width={14} height={14} />
            New password
          </GhostButton>
          {database.dumped_at && (
            <GhostButton size="sm" isDisabled={busy} onPress={onImport}>
              <Icon icon="lucide:database-backup" width={14} height={14} />
              Load dump
            </GhostButton>
          )}
          <GhostButton size="sm" isDisabled={busy} className="text-rose" onPress={onRemove}>
            <Icon icon="lucide:trash-2" width={14} height={14} />
            Delete
          </GhostButton>
        </div>
      </header>
      <dl className="divide-y divide-line">
        {rows.map((row) => (
          <div key={row.label} className="flex flex-wrap items-center gap-x-4 gap-y-1 py-2">
            <dt className="w-24 shrink-0 font-mono text-[11px] tracking-wider text-ink-3 uppercase">{row.label}</dt>
            <dd className="min-w-0 flex-1 truncate font-mono text-xs text-ink-1">{row.display ?? row.value}</dd>
            <div className="flex items-center gap-2">
              {row.secret && (
                <GhostButton size="sm" onPress={() => setRevealed((shown) => !shown)}>
                  <Icon icon={revealed ? "lucide:eye-off" : "lucide:eye"} width={14} height={14} />
                  {revealed ? "Hide" : "Show"}
                </GhostButton>
              )}
              <CopyButton value={row.value} />
            </div>
          </div>
        ))}
      </dl>
      {database.dumped_at && (
        <p className="mt-2 font-mono text-[11px] text-ink-4">DUMPED {new Date(database.dumped_at).toLocaleString().toUpperCase()}</p>
      )}
    </article>
  );
}
