interface SparklineProps {
  /** `null` leaves a gap, for samples the server did not answer. */
  values: readonly (number | null)[];
  max: number;
  /** Positions from 0 to 1 along the line, drawn as warning ticks. */
  markers?: readonly number[];
  className?: string;
}

const VIEW_WIDTH = 100;
const VIEW_HEIGHT = 32;

function runs(values: readonly (number | null)[], scale: number): string[][] {
  const last = values.length - 1;
  const result: string[][] = [];
  let current: string[] = [];
  values.forEach((value, index) => {
    if (value === null) {
      if (current.length > 0) result.push(current);
      current = [];
      return;
    }
    const x = last > 0 ? (index / last) * VIEW_WIDTH : VIEW_WIDTH;
    const clamped = Math.min(Math.max(value, 0), scale);
    const y = VIEW_HEIGHT - (clamped / scale) * VIEW_HEIGHT;
    current.push(`${x.toFixed(2)},${y.toFixed(2)}`);
  });
  if (current.length > 0) result.push(current);
  return result;
}

export function Sparkline({ values, max, markers = [], className }: SparklineProps) {
  const scale = max > 0 ? max : 1;
  const segments = runs(values, scale);

  return (
    <svg
      viewBox={`0 0 ${VIEW_WIDTH} ${VIEW_HEIGHT}`}
      preserveAspectRatio="none"
      className={className}
      aria-hidden
    >
      {segments.map((points) => {
        const first = points[0].split(",")[0];
        const last = points[points.length - 1].split(",")[0];
        const line = points.join(" ");
        return (
          <g key={line}>
            <polygon
              points={`${first},${VIEW_HEIGHT} ${line} ${last},${VIEW_HEIGHT}`}
              style={{ fill: "var(--secondary-tint)" }}
            />
            <polyline
              points={line}
              fill="none"
              vectorEffect="non-scaling-stroke"
              strokeWidth={1.5}
              strokeLinejoin="round"
              strokeLinecap="round"
              style={{ stroke: "var(--secondary)" }}
            />
          </g>
        );
      })}
      {markers.map((position) => {
        const x = (Math.min(Math.max(position, 0), 1) * VIEW_WIDTH).toFixed(2);
        return (
          <line
            key={x}
            x1={x}
            x2={x}
            y1={0}
            y2={VIEW_HEIGHT}
            vectorEffect="non-scaling-stroke"
            strokeWidth={1}
            strokeDasharray="2 2"
            style={{ stroke: "var(--rose)" }}
          />
        );
      })}
    </svg>
  );
}
