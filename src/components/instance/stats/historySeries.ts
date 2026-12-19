import type uPlot from "uplot";
import type { HistoryPoint } from "../../../api/history";
import { formatBytes } from "../../files/fileUtils";

type Metric = Exclude<keyof HistoryPoint, "at" | "span">;

export interface SeriesSpec {
  label: string;
  /** A point field, or a fixed reference value such as the memory limit. */
  source: Metric | number;
  color: string;
  dashed?: boolean;
  filled?: boolean;
}

export interface ChartSpec {
  title: string;
  series: SeriesSpec[];
  /** The y axis reaches at least this high, so a quiet server does not look busy. */
  floor: number;
  format: (value: number) => string;
  summary: (points: HistoryPoint[]) => string | null;
}

const MIB = 1024 * 1024;
const TPS_TARGET = 20;
const MSPT_BUDGET = 50;

/**
 * Aligns the points for uPlot. A missing bucket becomes a row of nulls, so the lines break where the server was
 * not running instead of bridging the gap.
 */
export function alignHistory(points: HistoryPoint[], series: SeriesSpec[]): uPlot.AlignedData {
  const times: number[] = [];
  const columns: (number | null)[][] = series.map(() => []);
  const push = (at: number, point: HistoryPoint | null) => {
    times.push(at);
    series.forEach((spec, index) => {
      const value = typeof spec.source === "number" ? spec.source : point ? point[spec.source] : null;
      columns[index].push(value);
    });
  };
  points.forEach((point, index) => {
    const previous = points[index - 1];
    if (previous && point.at > previous.at + previous.span) push(previous.at + previous.span, null);
    push(point.at, point);
  });
  return [times, ...columns];
}

function mean(values: (number | null)[]): number | null {
  const present = values.filter((value): value is number => value !== null);
  return present.length > 0 ? present.reduce((sum, value) => sum + value, 0) / present.length : null;
}

function extreme(values: (number | null)[], pick: (a: number, b: number) => number): number | null {
  const present = values.filter((value): value is number => value !== null);
  return present.length > 0 ? present.reduce(pick) : null;
}

function summarize(average: number | null, edge: number | null, edgeLabel: string, format: (value: number) => string) {
  if (average === null || edge === null) return null;
  return `avg ${format(average)} · ${edgeLabel} ${format(edge)}`;
}

const percent = (value: number) => `${value.toFixed(value < 10 ? 1 : 0)}%`;
const count = (value: number) => (Number.isInteger(value) ? String(value) : value.toFixed(1));
const ticks = (value: number) => value.toFixed(1);
const millis = (value: number) => `${value.toFixed(value < 10 ? 1 : 0)} ms`;

export function chartSpecs(memoryMaxMb: number): ChartSpec[] {
  const limit = memoryMaxMb * MIB;
  return [
    {
      title: "CPU",
      series: [
        { label: "Average", source: "cpu_avg", color: "--secondary", filled: true },
        { label: "Peak", source: "cpu_max", color: "--secondary-soft", dashed: true },
      ],
      floor: 10,
      format: percent,
      summary: (points) =>
        summarize(mean(points.map((p) => p.cpu_avg)), extreme(points.map((p) => p.cpu_max), Math.max), "peak", percent),
    },
    {
      title: "Memory",
      series: [
        { label: "Average", source: "memory_avg", color: "--secondary", filled: true },
        { label: "Peak", source: "memory_max", color: "--secondary-soft", dashed: true },
        ...(limit > 0 ? [{ label: "Limit", source: limit, color: "--ink-4", dashed: true }] : []),
      ],
      floor: limit,
      format: formatBytes,
      summary: (points) =>
        summarize(
          mean(points.map((p) => p.memory_avg)),
          extreme(points.map((p) => p.memory_max), Math.max),
          "peak",
          formatBytes,
        ),
    },
    {
      title: "Players",
      series: [
        { label: "Average", source: "players_avg", color: "--accent", filled: true },
        { label: "Peak", source: "players_max", color: "--accent-hover", dashed: true },
      ],
      floor: 1,
      format: count,
      summary: (points) =>
        summarize(
          mean(points.map((p) => p.players_avg)),
          extreme(points.map((p) => p.players_max), Math.max),
          "peak",
          count,
        ),
    },
    {
      title: "TPS",
      series: [
        { label: "Average", source: "tps_avg", color: "--green", filled: true },
        { label: "Lowest", source: "tps_min", color: "--amber", dashed: true },
      ],
      floor: TPS_TARGET,
      format: ticks,
      summary: (points) =>
        summarize(mean(points.map((p) => p.tps_avg)), extreme(points.map((p) => p.tps_min), Math.min), "low", ticks),
    },
    {
      title: "MSPT",
      series: [
        { label: "Average", source: "mspt_avg", color: "--secondary", filled: true },
        { label: "Peak", source: "mspt_max", color: "--rose", dashed: true },
        { label: "Budget", source: MSPT_BUDGET, color: "--ink-4", dashed: true },
      ],
      floor: MSPT_BUDGET,
      format: millis,
      summary: (points) =>
        summarize(mean(points.map((p) => p.mspt_avg)), extreme(points.map((p) => p.mspt_max), Math.max), "peak", millis),
    },
  ];
}
