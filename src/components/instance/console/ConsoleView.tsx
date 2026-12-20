import { Button } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useLayoutEffect, useRef, useState } from "react";
import type { ConsoleEntry } from "../../../api/instances";
import { ConsoleLine } from "./ConsoleLine";

const PIN_THRESHOLD_PX = 24;

/**
 * The scroll position that shows the last line. scrollHeight cannot be trusted here: OverlayScrollbars moves its bars
 * inside this element with a transform, so after old lines are trimmed the bar still holds the old height, and pinning
 * to scrollHeight would climb past the content every batch until the console shows nothing.
 */
function bottomOf(element: HTMLElement, end: HTMLElement): number {
  const padding = parseFloat(getComputedStyle(element).paddingBottom) || 0;
  const top = end.getBoundingClientRect().top - element.getBoundingClientRect().top - element.clientTop + element.scrollTop;
  return Math.max(0, top + padding - element.clientHeight);
}

export function ConsoleView({ lines }: { lines: ConsoleEntry[] }) {
  const viewport = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLDivElement>(null);
  const [pinned, setPinned] = useState(true);

  useLayoutEffect(() => {
    const element = viewport.current;
    if (pinned && element && end.current) element.scrollTo({ top: bottomOf(element, end.current), behavior: "instant" });
  }, [lines, pinned]);

  const onScroll = () => {
    const element = viewport.current;
    if (!element || !end.current) return;
    setPinned(bottomOf(element, end.current) - element.scrollTop < PIN_THRESHOLD_PX);
  };

  const jumpToLatest = () => {
    const element = viewport.current;
    if (element && end.current) element.scrollTo({ top: bottomOf(element, end.current), behavior: "instant" });
    setPinned(true);
  };

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <div
        ref={viewport}
        onScroll={onScroll}
        role="log"
        aria-label="Server console"
        aria-live="polite"
        data-native-scroll
        className="h-96 min-h-0 overflow-y-auto rounded-panel border border-line bg-canvas p-4 font-mono text-[12.5px] leading-relaxed text-ink-1 xl:h-auto xl:flex-1"
      >
        {lines.length === 0 ? (
          <p className="text-ink-4">No output yet. Start the server to see its console.</p>
        ) : (
          lines.map((entry) => <ConsoleLine key={entry.seq} text={entry.text} />)
        )}
        <div ref={end} aria-hidden />
      </div>
      {!pinned && (
        <Button
          type="button"
          onPress={jumpToLatest}
          className="absolute right-4 bottom-4 flex items-center gap-1.5 rounded-control border border-line-strong bg-raised px-3 py-1.5 font-mono text-[11px] tracking-wider text-ink-1 uppercase shadow-lift"
        >
          <Icon icon="lucide:arrow-down" width={14} height={14} />
          Latest
        </Button>
      )}
    </div>
  );
}
