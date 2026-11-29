import { cn } from "@heroui/react";
import type { ReactNode } from "react";
import type { TickSource, TickStats } from "../../../api/instances";
import type { LoaderKind } from "../../../api/loaders";
import { Sparkline } from "./Sparkline";

const TPS_MAX = 20;
const MSPT_BUDGET = 50;
const MSPT_WARN = 40;

const SOURCE_LABEL: Record<TickSource, string> = {
  tick_query: "tick query",
  paper_mspt: "mspt",
  bukkit_tps: "tps",
  forge_tps: "forge tps",
  neo_forge_tps: "neoforge tps",
  spark: "spark",
};

interface TickTileProps {
  ticks: TickStats;
  loader: LoaderKind;
  tile: (label: string, children: ReactNode) => ReactNode;
}

export function TickTiles({ ticks, loader, tile }: TickTileProps) {
  const markers = lagPositions(ticks);
  const consoleTps = ticks.tps === null ? ticks.console_tps : null;
  const tps = ticks.tps ?? consoleTps;
  const note = statusNote(ticks, loader);
  const stalled = ticks.status === "no_response";
  const tpsNote = stalled
    ? note.text
    : ticks.tps_source
      ? `via ${SOURCE_LABEL[ticks.tps_source]}`
      : consoleTps !== null
        ? "from console /tps"
        : note.text;
  const msptNote =
    !stalled && ticks.mspt_source ? `${ticks.mspt_stat ?? "average"} via ${SOURCE_LABEL[ticks.mspt_source]}` : note.text;

  return (
    <>
      {tile(
        "TPS",
        <>
          <Value className={tps !== null ? tpsClass(tps) : "text-ink-3"}>{tps !== null ? tps.toFixed(1) : "—"}</Value>
          <Sparkline values={ticks.history.map((sample) => sample.tps)} max={TPS_MAX} markers={markers} className="h-8 w-full overflow-visible" />
          <Note tone={note.tone}>{tpsNote}</Note>
        </>,
      )}
      {tile(
        "MSPT",
        <>
          <Value className={ticks.mspt !== null ? msptClass(ticks.mspt) : "text-ink-3"} title={msptTitle(ticks)}>
            {ticks.mspt !== null ? `${ticks.mspt.toFixed(1)} ms` : "—"}
          </Value>
          <Sparkline
            values={ticks.history.map((sample) => sample.mspt)}
            max={Math.max(MSPT_BUDGET, ...ticks.history.map((sample) => sample.mspt ?? 0))}
            markers={markers}
            className="h-8 w-full overflow-visible"
          />
          <Note tone={note.tone}>{msptNote}</Note>
        </>,
      )}
    </>
  );
}

function lagPositions(ticks: TickStats): number[] {
  const first = ticks.history[0]?.at;
  const last = ticks.history[ticks.history.length - 1]?.at;
  if (first === undefined || last === undefined || last <= first) return [];
  return ticks.lag_markers.filter((at) => at >= first && at <= last).map((at) => (at - first) / (last - first));
}

function statusNote(ticks: TickStats, loader: LoaderKind): { text: string; tone: "muted" | "danger" } {
  switch (ticks.status) {
    case "no_response":
      return { text: "No response — the server is stalling", tone: "danger" };
    case "disabled":
      return { text: "RCON is off for this server", tone: "muted" };
    case "unavailable":
      return {
        text: loader === "vanilla" ? "Not available on this version" : "Not available on this version. Install spark.",
        tone: "muted",
      };
    case "live":
      return { text: "Not reported by this server", tone: "muted" };
    default:
      return { text: "Waiting for RCON", tone: "muted" };
  }
}

function msptTitle(ticks: TickStats): string | undefined {
  if (!ticks.mspt_source) return undefined;
  const stat = ticks.mspt_stat === "median" ? "Median" : "Average";
  return `${stat} milliseconds per tick, from ${SOURCE_LABEL[ticks.mspt_source]}. Above ${MSPT_BUDGET} ms the server falls behind.`;
}

function tpsClass(tps: number): string {
  if (tps >= 19) return "text-green";
  if (tps >= 15) return "text-amber";
  return "text-rose";
}

function msptClass(mspt: number): string {
  if (mspt < MSPT_WARN) return "text-green";
  if (mspt <= MSPT_BUDGET) return "text-amber";
  return "text-rose";
}

function Value({ children, className, title }: { children: ReactNode; className: string; title?: string }) {
  return (
    <p className={cn("font-mono text-xl font-semibold tabular-nums", className)} title={title}>
      {children}
    </p>
  );
}

function Note({ children, tone }: { children: ReactNode; tone: "muted" | "danger" }) {
  return (
    <p className={cn("truncate font-mono text-[11px]", tone === "danger" ? "text-rose" : "text-ink-3")}>{children}</p>
  );
}
