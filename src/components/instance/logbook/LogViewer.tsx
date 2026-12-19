import { Icon } from "@iconify-icon/react";
import { PAGE_LINES, type LogPage } from "../../../api/logs";
import { GhostButton } from "../../ui/GhostButton";
import { ConsoleLine } from "../console/ConsoleLine";

interface LogViewerProps {
  page: LogPage | undefined;
  error: string | null;
  filtered: boolean;
  onOffset: (offset: number | null) => void;
  onJump: (line: number) => void;
}

const PAGE = PAGE_LINES;

export function LogViewer({ page, error, filtered, onOffset, onJump }: LogViewerProps) {
  if (error) return <p className="p-4 text-sm text-rose">{error}</p>;
  if (!page) return <p className="p-4 text-sm text-ink-3">Loading…</p>;
  const end = page.offset + page.lines.length;
  const gutter = String(page.lines[page.lines.length - 1]?.number ?? 0).length;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] tracking-wider text-ink-3 uppercase">
        <span>
          {page.total === 0 ? "No lines" : `${page.offset + 1}–${end} of ${page.total} ${filtered ? "matching lines" : "lines"}`}
          {page.truncated && " · file too large to read fully"}
        </span>
        <div className="flex items-center gap-1">
          <GhostButton isIconOnly size="sm" aria-label="First page" isDisabled={page.offset === 0} onPress={() => onOffset(0)}>
            <Icon icon="lucide:chevrons-up" width={14} height={14} />
          </GhostButton>
          <GhostButton isIconOnly size="sm" aria-label="Earlier lines" isDisabled={page.offset === 0} onPress={() => onOffset(Math.max(0, page.offset - PAGE))}>
            <Icon icon="lucide:chevron-up" width={14} height={14} />
          </GhostButton>
          <GhostButton isIconOnly size="sm" aria-label="Later lines" isDisabled={end >= page.total} onPress={() => onOffset(end)}>
            <Icon icon="lucide:chevron-down" width={14} height={14} />
          </GhostButton>
          <GhostButton isIconOnly size="sm" aria-label="Last page" isDisabled={end >= page.total} onPress={() => onOffset(null)}>
            <Icon icon="lucide:chevrons-down" width={14} height={14} />
          </GhostButton>
        </div>
      </div>
      <div
        data-native-scroll
        className="h-96 min-h-0 overflow-auto rounded-panel border border-line bg-canvas p-4 font-mono text-[12.5px] leading-relaxed xl:h-auto xl:flex-1"
      >
        {page.lines.length === 0 ? (
          <p className="text-ink-4">{filtered ? "Nothing matches the filters." : "This file is empty."}</p>
        ) : (
          page.lines.map((line) => (
            <div key={line.number} className="group flex gap-3">
              <span className="shrink-0 text-right text-ink-4 select-none" style={{ minWidth: `${gutter}ch` }}>
                {filtered ? (
                  <button type="button" title="Show in context" onClick={() => onJump(line.number)} className="hover:text-accent">
                    {line.number}
                  </button>
                ) : (
                  line.number
                )}
              </span>
              <div className="min-w-0 flex-1">
                <ConsoleLine text={line.text} />
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
