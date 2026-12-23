import { CanvasTexture, Group, LinearFilter, MathUtils, type PerspectiveCamera, Sprite, SpriteMaterial, SRGBColorSpace } from "three";
import type { MapWaypoint } from "./map-source";
import { dyeColour, type MapPoint, waypointKey } from "./waypoints";

/** Labels keep this height on screen at every distance, in pixels. */
const LABEL_PIXELS = 24;
const PIN_PIXELS = 30;
const CANVAS_HEIGHT = 56;
const FONT_SIZE = 28;
const FONT = `600 ${FONT_SIZE}px "JetBrains Mono", ui-monospace, monospace`;
const PADDING = 14;
const FLAG_WIDTH = 22;
const BACKGROUND = "rgba(10, 6, 9, 0.82)";
const PIN_COLOUR = "#B24BFF";
/** A banner stands about two blocks tall, and its label sits just above it. */
const BANNER_TOP = 2.1;
const RENDER_ORDER = 11;

interface Label {
  sprite: Sprite;
  texture: CanvasTexture;
  aspect: number;
  pixels: number;
  signature: string;
}

/** The named banners and the picked point of the 3D view, drawn as labels that keep their size on screen. */
export class PlaceMarkers {
  readonly group = new Group();
  private readonly waypoints = new Map<string, Label>();
  private pin?: Label;

  setWaypoints(waypoints: readonly MapWaypoint[]): void {
    const wanted = new Set<string>();
    for (const waypoint of waypoints) {
      const key = waypointKey(waypoint);
      const signature = `${waypoint.name}|${waypoint.color}`;
      wanted.add(key);
      const known = this.waypoints.get(key);
      if (known?.signature === signature) continue;
      if (known) this.remove(known);
      const label = this.add(waypointLabel(waypoint.name, dyeColour(waypoint.color)), LABEL_PIXELS, signature);
      label.sprite.position.set(waypoint.x + 0.5, waypoint.y + BANNER_TOP, waypoint.z + 0.5);
      this.waypoints.set(key, label);
    }
    for (const [key, label] of this.waypoints) {
      if (!wanted.has(key)) {
        this.remove(label);
        this.waypoints.delete(key);
      }
    }
  }

  /** Marks the top of the picked block. A point with no height has nowhere to stand in this view. */
  setPin(point: MapPoint | null): void {
    if (this.pin) {
      this.remove(this.pin);
      this.pin = undefined;
    }
    if (!point || point.y === null) return;
    this.pin = this.add(pinLabel(), PIN_PIXELS, "pin");
    this.pin.sprite.position.set(point.x + 0.5, point.y + 1, point.z + 0.5);
  }

  frame(camera: PerspectiveCamera, viewportHeight: number): void {
    const worldPerPixel = (2 * Math.tan(MathUtils.degToRad(camera.fov) / 2)) / viewportHeight;
    const scale = (label: Label) => {
      const height = label.pixels * label.sprite.position.distanceTo(camera.position) * worldPerPixel;
      label.sprite.scale.set(height * label.aspect, height, 1);
    };
    this.waypoints.forEach(scale);
    if (this.pin) scale(this.pin);
  }

  dispose(): void {
    this.waypoints.forEach((label) => this.remove(label));
    this.waypoints.clear();
    if (this.pin) this.remove(this.pin);
    this.pin = undefined;
  }

  private add(canvas: HTMLCanvasElement, pixels: number, signature: string): Label {
    const texture = new CanvasTexture(canvas);
    texture.colorSpace = SRGBColorSpace;
    texture.minFilter = LinearFilter;
    const sprite = new Sprite(new SpriteMaterial({ map: texture, depthTest: false, transparent: true }));
    sprite.center.set(0.5, 0);
    sprite.renderOrder = RENDER_ORDER;
    this.group.add(sprite);
    return { sprite, texture, aspect: canvas.width / canvas.height, pixels, signature };
  }

  private remove(label: Label): void {
    this.group.remove(label.sprite);
    label.texture.dispose();
    label.sprite.material.dispose();
  }
}

function waypointLabel(name: string, colour: string): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  const measure = canvas.getContext("2d")!;
  measure.font = FONT;
  canvas.width = Math.ceil(measure.measureText(name).width) + PADDING * 3 + FLAG_WIDTH;
  canvas.height = CANVAS_HEIGHT;
  const context = canvas.getContext("2d")!;
  context.fillStyle = BACKGROUND;
  context.beginPath();
  context.roundRect(0, 0, canvas.width, canvas.height, 12);
  context.fill();
  drawBanner(context, PADDING, 10, FLAG_WIDTH, CANVAS_HEIGHT - 20, colour);
  context.font = FONT;
  context.fillStyle = "#ffffff";
  context.textBaseline = "middle";
  context.fillText(name, PADDING * 2 + FLAG_WIDTH, CANVAS_HEIGHT / 2 + 2);
  return canvas;
}

/** A banner's cloth: a rectangle with a notch cut from the bottom, outlined so a dark dye still shows. */
function drawBanner(context: CanvasRenderingContext2D, x: number, y: number, width: number, height: number, colour: string): void {
  context.beginPath();
  context.moveTo(x, y);
  context.lineTo(x + width, y);
  context.lineTo(x + width, y + height);
  context.lineTo(x + width / 2, y + height - 8);
  context.lineTo(x, y + height);
  context.closePath();
  context.fillStyle = colour;
  context.fill();
  context.lineWidth = 2;
  context.strokeStyle = "rgba(255, 255, 255, 0.55)";
  context.stroke();
}

function pinLabel(): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = 48;
  canvas.height = 64;
  const context = canvas.getContext("2d")!;
  context.beginPath();
  context.arc(24, 22, 18, Math.PI * 0.85, Math.PI * 0.15);
  context.lineTo(24, 62);
  context.closePath();
  context.fillStyle = PIN_COLOUR;
  context.fill();
  context.lineWidth = 3;
  context.strokeStyle = "#ffffff";
  context.stroke();
  context.beginPath();
  context.arc(24, 22, 6, 0, Math.PI * 2);
  context.fillStyle = "#ffffff";
  context.fill();
  return canvas;
}
