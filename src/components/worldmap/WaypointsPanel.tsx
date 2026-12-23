import type { MapWaypoint } from "./map-source";
import { PanelHeader } from "./PanelHeader";
import { dyeColour, waypointKey } from "./waypoints";

interface WaypointsPanelProps {
  waypoints: readonly MapWaypoint[];
  onChoose: (waypoint: MapWaypoint) => void;
  onClose: () => void;
}

/** Every banner a player named in this dimension. Choosing one moves the view to it. */
export function WaypointsPanel({ waypoints, onChoose, onClose }: WaypointsPanelProps) {
  return (
    <aside className="pointer-events-auto flex min-h-[10rem] shrink-0 flex-col overflow-hidden rounded-panel border border-line-strong bg-panel/95 shadow-lift backdrop-blur-md">
      <PanelHeader icon="lucide:flag" title="Waypoints" count={waypoints.length} closeLabel="Close the waypoints panel" onClose={onClose} />
      {waypoints.length === 0 ? (
        <p className="px-4 py-5 text-sm leading-relaxed text-ink-3">
          No named banners here yet. Name a banner on an anvil and place it in the world, and it shows up after the next render.
        </p>
      ) : (
        <ul className="max-h-72 overflow-y-auto p-2" data-native-scroll>
          {waypoints.map((waypoint) => (
            <li key={waypointKey(waypoint)}>
              <button
                type="button"
                onClick={() => onChoose(waypoint)}
                className="flex w-full items-center gap-3 rounded-control px-2 py-2 text-left outline-none transition-colors hover:bg-raised focus-visible:ring-2 focus-visible:ring-accent"
              >
                <BannerSwatch colour={waypoint.color} />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium text-ink-0">{waypoint.name}</span>
                  <span className="block truncate font-mono text-[11px] text-ink-3">
                    {waypoint.x}, {waypoint.y}, {waypoint.z}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </aside>
  );
}

/** A banner in its dye colour. */
export function BannerSwatch({ colour }: { colour: string }) {
  return (
    <span
      aria-hidden
      className="block h-5 w-3 shrink-0 ring-1 ring-white/50 [clip-path:polygon(0_0,100%_0,100%_100%,50%_78%,0_100%)]"
      style={{ backgroundColor: dyeColour(colour) }}
    />
  );
}
