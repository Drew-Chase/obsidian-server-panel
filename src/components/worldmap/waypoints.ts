import type { MapWaypoint } from "./map-source";

/** A block the views can be sent to, or that a click picked. `y` is unknown where no height is rendered. */
export interface MapPoint {
  x: number;
  y: number | null;
  z: number;
}

/** A request to move the views to a place. A new `nonce` moves them once. */
export interface MapPlace extends MapPoint {
  nonce: number;
}

/** The game's dye colours, by the name a banner block carries. */
const DYES: Record<string, string> = {
  white: "#F9FFFE",
  orange: "#F9801D",
  magenta: "#C74EBD",
  light_blue: "#3AB3DA",
  yellow: "#FED83D",
  lime: "#80C71F",
  pink: "#F38BAA",
  gray: "#474F52",
  light_gray: "#9D9D97",
  cyan: "#169C9C",
  purple: "#8932B8",
  blue: "#3C44AA",
  brown: "#835432",
  green: "#5E7C16",
  red: "#B02E26",
  black: "#1D1D21",
};

export function dyeColour(name: string): string {
  return DYES[name] ?? DYES.white;
}

export function waypointKey(waypoint: MapWaypoint): string {
  return `${waypoint.x},${waypoint.y},${waypoint.z}`;
}

/** What a copied point holds: the three numbers a teleport command takes. */
export function pointText(point: MapPoint): string {
  return point.y === null ? `${point.x} ~ ${point.z}` : `${point.x} ${point.y} ${point.z}`;
}
