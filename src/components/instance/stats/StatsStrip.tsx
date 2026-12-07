import { cn } from "@heroui/react";
import type { ReactNode } from "react";
import type { InstanceStats } from "../../../api/instances";
import type { LoaderKind } from "../../../api/loaders";
import { GlassCard } from "../../ui/GlassCard";
import { Sparkline } from "./Sparkline";
import { TickTiles } from "./TickTiles";

const MIB = 1024 * 1024;
const CPU_BASE_MAX = 100;

interface StatsStripProps {
  running: boolean;
  stats: InstanceStats | undefined;
  cpu: number[];
  memory: number[];
  memoryMaxMb: number;
  loader: LoaderKind;
}

export function StatsStrip({ running, stats, cpu, memory, memoryMaxMb, loader }: StatsStripProps) {
  if (!running) {
    return (
      <div className="rounded-panel border border-dashed border-line-strong px-5 py-4 font-mono text-[11px] tracking-wider text-ink-3 uppercase">
        Server offline
      </div>
    );
  }

  const cpuMax = Math.max(CPU_BASE_MAX, ...cpu);

  return (
    <div className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-5">
      <Tile label="CPU">
        <Value>{stats ? `${stats.cpu_percent.toFixed(0)}%` : "—"}</Value>
        <Sparkline values={cpu} max={cpuMax} className="h-8 w-full overflow-visible" />
      </Tile>
      <Tile label="Memory">
        <Value>{stats ? `${Math.round(stats.memory_bytes / MIB)} / ${memoryMaxMb} MB` : "—"}</Value>
        <Sparkline values={memory} max={Math.max(memoryMaxMb * MIB, ...memory)} className="h-8 w-full overflow-visible" />
      </Tile>
      <Tile label="Players">
        <Value>{`${stats?.players_online ?? "—"}/${stats?.max_players ?? "—"}`}</Value>
        <p className="truncate font-mono text-[11px] text-ink-3" title={stats?.motd ?? undefined}>
          {stats?.motd ?? " "}
        </p>
      </Tile>
      {stats && (
        <TickTiles ticks={stats.ticks} loader={loader} tile={(label, children) => <Tile key={label} label={label}>{children}</Tile>} />
      )}
    </div>
  );
}

function Tile({ label, children }: { label: string; children: ReactNode }) {
  return (
    <GlassCard className="animate-tick-in p-4">
      <div className="space-y-2">
        <span className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">{label}</span>
        {children}
      </div>
    </GlassCard>
  );
}

function Value({ children, className = "text-ink-0" }: { children: ReactNode; className?: string }) {
  return <p className={cn("font-mono text-xl font-semibold tabular-nums", className)}>{children}</p>;
}
