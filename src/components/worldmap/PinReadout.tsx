import { Icon } from "@iconify-icon/react";
import { CopyButton } from "../ui/CopyButton";
import { Tip } from "../ui/Tip";
import { type MapPoint, pointText } from "./waypoints";

/** The block the last click picked, with a button that copies its coordinates. */
export function PinReadout({ point, onClear }: { point: MapPoint; onClear: () => void }) {
  return (
    <div
      role="status"
      className="absolute right-3 bottom-3 z-10 flex items-center gap-2 rounded-control border border-line-strong bg-canvas/85 py-1 pr-1 pl-2.5 font-mono text-[11px] text-ink-1 shadow-lift backdrop-blur-md"
    >
      <Icon icon="lucide:map-pin" width={13} height={13} className="text-accent" />
      <span>X {point.x}</span>
      <span>Y {point.y ?? "?"}</span>
      <span>Z {point.z}</span>
      <Tip label="Copy the coordinates" placement="top">
        <span>
          <CopyButton
            value={pointText(point)}
            aria-label="Copy the coordinates"
            className="grid size-7 min-w-0 place-items-center rounded-[9px] p-0 text-ink-2 hover:bg-input hover:text-ink-0"
          >
            {(copied) => <Icon icon={copied ? "lucide:check" : "lucide:copy"} width={13} height={13} />}
          </CopyButton>
        </span>
      </Tip>
      <Tip label="Clear" placement="top">
        <button
          type="button"
          aria-label="Clear the picked point"
          onClick={onClear}
          className="grid size-7 place-items-center rounded-[9px] text-ink-3 outline-none hover:bg-input hover:text-ink-0 focus-visible:ring-2 focus-visible:ring-accent"
        >
          <Icon icon="lucide:x" width={13} height={13} />
        </button>
      </Tip>
    </div>
  );
}
