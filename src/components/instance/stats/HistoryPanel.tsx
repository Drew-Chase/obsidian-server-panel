import { useId, useMemo, useState } from "react";
import { useStatsHistoryRange } from "../../../api/history";
import { EmptyState } from "../../ui/EmptyState";
import { SectionTabs, type SectionTab } from "../../ui/SectionTabs";
import { HistoryChart } from "./HistoryChart";
import { chartSpecs } from "./historySeries";

type Range = "1h" | "6h" | "24h" | "7d" | "30d" | "90d";

const HOUR = 60 * 60;
const DAY = 24 * HOUR;

const RANGE_SECS: Record<Range, number> = {
  "1h": HOUR,
  "6h": 6 * HOUR,
  "24h": DAY,
  "7d": 7 * DAY,
  "30d": 30 * DAY,
  "90d": 90 * DAY,
};

const RANGES: SectionTab<Range>[] = (Object.keys(RANGE_SECS) as Range[]).map((id) => ({ id, label: id }));

function resolutionLabel(seconds: number): string {
  if (seconds >= HOUR) return `${seconds / HOUR}-hour`;
  return `${seconds / 60}-minute`;
}

interface HistoryPanelProps {
  id: number;
  memoryMaxMb: number;
}

export function HistoryPanel({ id, memoryMaxMb }: HistoryPanelProps) {
  const [range, setRange] = useState<Range>("6h");
  const history = useStatsHistoryRange(id, RANGE_SECS[range]);
  const specs = useMemo(() => chartSpecs(memoryMaxMb), [memoryMaxMb]);
  const syncKey = useId();
  const data = history.data;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <SectionTabs label="History range" tabs={RANGES} value={range} onChange={setRange} />
        {data && (
          <span className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">
            {resolutionLabel(data.resolution)} buckets · updates every minute
          </span>
        )}
      </div>
      {history.isError && <p className="text-sm text-rose">{history.error.message}</p>}
      {history.isPending && <div className="h-64 animate-shimmer rounded-panel bg-raised" />}
      {data && data.points.length === 0 && (
        <EmptyState
          icon="lucide:chart-line"
          title="No history for this range"
          description="CPU, memory, players and tick rate are recorded every minute while the server runs, and kept for 90 days."
        />
      )}
      {data && data.points.length > 0 && (
        <div className="grid min-h-0 grid-cols-1 gap-4 overflow-y-auto pr-4 pb-2 2xl:grid-cols-2">
          {specs.map((spec) => (
            <HistoryChart key={spec.title} spec={spec} points={data.points} from={data.from} to={data.to} syncKey={syncKey} />
          ))}
        </div>
      )}
    </div>
  );
}
