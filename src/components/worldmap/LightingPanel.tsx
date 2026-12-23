import { Slider } from "@heroui/react";
import { SwitchRow } from "../ui/SwitchRow";
import { PanelHeader } from "./PanelHeader";
import type { LightSettings } from "./structure/light-shader";

interface LightingPanelProps {
  light: LightSettings;
  /** Whether the dimension has a sky. Without one there is no night to switch to. */
  hasSky: boolean;
  onChange: (light: LightSettings) => void;
  onClose: () => void;
}

/** How the 3D view is lit: how bright dark places are, and whether the sun is up. */
export function LightingPanel({ light, hasSky, onChange, onClose }: LightingPanelProps) {
  const percent = Math.round(light.brightness * 100);
  return (
    <aside className="pointer-events-auto flex shrink-0 flex-col overflow-hidden rounded-panel border border-line-strong bg-panel/95 shadow-lift backdrop-blur-md">
      <PanelHeader icon="lucide:sun" title="Lighting" closeLabel="Close the lighting panel" onClose={onClose} />
      <div className="space-y-1 px-4 py-3">
        <div className="flex items-center justify-between text-sm">
          <span id="map-brightness" className="font-medium text-ink-1">
            Brightness
          </span>
          <span className="font-mono text-[11px] text-ink-3">{percent}%</span>
        </div>
        <Slider
          aria-labelledby="map-brightness"
          minValue={0}
          maxValue={100}
          step={5}
          value={percent}
          onChange={(value) => onChange({ ...light, brightness: (Array.isArray(value) ? value[0] : value) / 100 })}
          className="w-full"
        >
          <Slider.Track className="relative h-6 bg-transparent">
            <span aria-hidden className="pointer-events-none absolute inset-x-0 top-1/2 h-1.5 -translate-y-1/2 rounded-full bg-input" />
            <Slider.Fill className="top-1/2 h-1.5 -translate-y-1/2 rounded-full bg-accent" />
            <Slider.Thumb className="size-4 cursor-grab rounded-full border-2 border-ink-0 bg-accent data-[dragging=true]:cursor-grabbing" />
          </Slider.Track>
        </Slider>
        <p className="text-xs leading-relaxed text-ink-3">How much light places without any get. At 0% a cave is as dark as in the game.</p>
        <SwitchRow
          label="Night"
          description={hasSky ? "Dims the sky, so torches and other light sources stand out." : "This dimension has no sky."}
          isSelected={hasSky && light.night}
          isDisabled={!hasSky}
          onChange={(night) => onChange({ ...light, night })}
          className="pb-1"
        />
      </div>
    </aside>
  );
}
