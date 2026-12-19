import { useEffect, useMemo, useRef, useState } from "react";
import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";
import type { HistoryPoint } from "../../../api/history";
import { GlassCard } from "../../ui/GlassCard";
import { alignHistory, type ChartSpec } from "./historySeries";

const HEIGHT = 170;
const AXIS_FONT = "11px JetBrains Mono, ui-monospace, monospace";
const FILL_ALPHA = 0.14;
const TIME_FORMAT = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

interface HistoryChartProps {
  spec: ChartSpec;
  points: HistoryPoint[];
  from: number;
  to: number;
  syncKey: string;
}

function cssVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || "#888888";
}

function translucent(color: string, alpha: number): string {
  const hex = /^#([0-9a-f]{6})$/i.exec(color)?.[1];
  if (!hex) return color;
  const [r, g, b] = [0, 2, 4].map((offset) => parseInt(hex.slice(offset, offset + 2), 16));
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function options(spec: ChartSpec, width: number, syncKey: string, range: { current: [number, number] }): uPlot.Options {
  const ink = cssVar("--ink-3");
  const grid = cssVar("--line");
  const show = (value: number | null) => (value === null || value === undefined ? "—" : spec.format(value));
  return {
    width,
    height: HEIGHT,
    cursor: { sync: { key: syncKey, setSeries: false }, drag: { x: false, y: false }, points: { size: 6 } },
    legend: { show: true, live: true },
    scales: {
      x: { time: true, range: () => range.current },
      y: { range: (_, __, max) => [0, Math.max(spec.floor, max ?? 0) * 1.1 || 1] },
    },
    axes: [
      { stroke: ink, font: AXIS_FONT, grid: { stroke: grid, width: 1 }, ticks: { stroke: grid, width: 1 } },
      {
        stroke: ink,
        font: AXIS_FONT,
        size: 64,
        grid: { stroke: grid, width: 1 },
        ticks: { stroke: grid, width: 1 },
        values: (_, splits) => splits.map(spec.format),
      },
    ],
    series: [
      { label: "Time", value: (_, at) => (at === null || at === undefined ? "—" : TIME_FORMAT.format(new Date(at * 1000))) },
      ...spec.series.map((series): uPlot.Series => {
        const color = cssVar(series.color);
        return {
          label: series.label,
          stroke: color,
          width: series.dashed ? 1 : 1.5,
          dash: series.dashed ? [4, 4] : undefined,
          fill: series.filled ? translucent(color, FILL_ALPHA) : undefined,
          points: { show: false },
          value: (_, value) => show(value),
        };
      }),
    ],
  };
}

export function HistoryChart({ spec, points, from, to, syncKey }: HistoryChartProps) {
  const container = useRef<HTMLDivElement>(null);
  const [chart, setChart] = useState<uPlot | null>(null);
  const range = useRef<[number, number]>([from, to]);
  const data = useMemo(() => alignHistory(points, spec.series), [points, spec.series]);
  const summary = useMemo(() => spec.summary(points), [spec, points]);
  useEffect(() => {
    const element = container.current;
    if (!element) return;
    const plot = new uPlot(options(spec, element.clientWidth, syncKey, range), alignHistory([], spec.series), element);
    setChart(plot);
    const observer = new ResizeObserver(([entry]) => {
      const width = Math.floor(entry.contentRect.width);
      if (width > 0 && width !== plot.width) plot.setSize({ width, height: HEIGHT });
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
      plot.destroy();
      setChart(null);
    };
  }, [spec, syncKey]);

  useEffect(() => {
    range.current = [from, to];
    chart?.setData(data);
  }, [chart, data, from, to]);

  return (
    <GlassCard className="p-4">
      <div className="mb-2 flex items-baseline justify-between gap-3">
        <span className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">{spec.title}</span>
        <span className="truncate font-mono text-[11px] text-ink-2">{summary ?? "No readings"}</span>
      </div>
      <div ref={container} className="obsidian-chart w-full min-w-0" />
    </GlassCard>
  );
}
