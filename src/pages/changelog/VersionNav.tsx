import { cn } from "@heroui/react";
import { useEffect, useRef, type MouseEvent } from "react";
import type { VersionEntry } from "../../api/updates";
import { Chip } from "../../components/ui/Chip";
import { anchorOf } from "./changelog";
import { formatReleaseDate } from "./ReleaseArticle";

const EDGE = 8;
const TAG = "shrink-0 px-1.5 py-0.5 text-[9px]";

interface VersionNavProps {
  versions: VersionEntry[];
  /** The version the page is scrolled to. */
  active: string | null;
  onSelect: (version: string) => void;
}

export function VersionNav({ versions, active, onSelect }: VersionNavProps) {
  const list = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const container = list.current;
    const item = container?.querySelector<HTMLElement>('[aria-current="true"]');
    if (!container || !item) return;
    const outer = container.getBoundingClientRect();
    const inner = item.getBoundingClientRect();
    const top = inner.top < outer.top ? inner.top - outer.top - EDGE : Math.max(0, inner.bottom - outer.bottom + EDGE);
    const left = inner.left < outer.left ? inner.left - outer.left - EDGE : Math.max(0, inner.right - outer.right + EDGE);
    if (top !== 0 || left !== 0) container.scrollBy({ top, left });
  }, [active]);

  const select = (version: string) => (event: MouseEvent) => {
    event.preventDefault();
    onSelect(version);
  };

  return (
    // The scroll area is a child, because OverlayScrollbars makes its element `position: relative`, which would undo the sticky.
    <nav aria-label="Versions" className="max-w-full md:sticky md:top-6 md:w-52 md:shrink-0 md:self-start">
      <div
        ref={list}
        className="flex gap-1 overflow-x-auto [scrollbar-width:none] md:max-h-[calc(100dvh-3rem)] md:flex-col md:overflow-x-hidden md:overflow-y-auto md:pr-4 md:[scrollbar-width:auto]"
      >
        {versions.map((entry) => {
          const selected = entry.version === active;
          return (
            <a
              key={entry.version}
              href={`#${anchorOf(entry.version)}`}
              onClick={select(entry.version)}
              aria-current={selected ? "true" : undefined}
              className={cn(
                "flex shrink-0 items-center justify-between gap-3 rounded-control px-3 py-2 transition-colors",
                selected ? "bg-raised text-ink-0" : "text-ink-3 hover:bg-raised hover:text-ink-1",
              )}
            >
              <span className="min-w-0">
                <span className="block font-mono text-sm font-medium">v{entry.version}</span>
                <span className="hidden font-mono text-[10px] tracking-wider text-ink-4 uppercase md:block">
                  {formatReleaseDate(entry.published_at)}
                </span>
              </span>
              {entry.newer && <Chip tone="accent" className={TAG}>New</Chip>}
              {entry.current && <Chip tone="secondary" className={TAG}>Current</Chip>}
            </a>
          );
        })}
      </div>
    </nav>
  );
}
