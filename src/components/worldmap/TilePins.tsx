import { Icon } from "@iconify-icon/react";
import type { MapWaypoint } from "./map-source";
import { BannerSwatch } from "./WaypointsPanel";

/** Undoes the map layer's zoom, so a marker keeps its size on screen. The layer sets the variable every frame. */
const UNZOOM = "scale(var(--map-unzoom, 1))";

/** A named banner on the top-down map, at its block in the layer's pixels. The name hides when the map is zoomed far out. */
export function TileWaypoint({ waypoint, left, top }: { waypoint: MapWaypoint; left: number; top: number }) {
  return (
    <div className="pointer-events-none absolute size-0" style={{ left, top }}>
      <div className="absolute bottom-0 left-0 flex origin-bottom-left items-end gap-1.5" style={{ transform: `${UNZOOM} translateX(-6px)` }}>
        <BannerSwatch colour={waypoint.color} />
        <span className="rounded bg-canvas/80 px-1.5 py-0.5 font-mono text-[11px] leading-none whitespace-nowrap text-ink-0 group-data-[labels=hidden]/map:hidden">
          {waypoint.name}
        </span>
      </div>
    </div>
  );
}

/** The block the last click picked. */
export function TilePin({ left, top }: { left: number; top: number }) {
  return (
    <div className="pointer-events-none absolute size-0" style={{ left, top }}>
      <div className="absolute bottom-0 left-0 origin-bottom-left" style={{ transform: UNZOOM }}>
        <Icon icon="lucide:map-pin" width={22} height={22} className="block -translate-x-1/2 text-accent drop-shadow-[0_1px_2px_rgba(0,0,0,0.9)]" />
      </div>
    </div>
  );
}
