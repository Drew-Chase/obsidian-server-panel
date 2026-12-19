import type { LogHit, LogSearchResult } from "../../../api/logs";
import { EmptyState } from "../../ui/EmptyState";

interface LogSearchResultsProps {
  text: string;
  result: LogSearchResult | undefined;
  isFetching: boolean;
  error: string | null;
  onOpen: (hit: LogHit) => void;
}

export function LogSearchResults({ text, result, isFetching, error, onOpen }: LogSearchResultsProps) {
  if (error) return <p className="p-4 text-sm text-rose">{error}</p>;
  if (!result) return <p className="p-4 text-sm text-ink-3">Searching…</p>;
  if (result.hits.length === 0) {
    return <EmptyState icon="lucide:search-x" title="No matches" description={`No log or crash report mentions "${text}".`} />;
  }
  return (
    <div className="min-h-0 flex-1 overflow-y-auto rounded-panel border border-line bg-canvas" data-native-scroll>
      <p className="border-b border-line px-4 py-2.5 font-mono text-[11px] tracking-wider text-ink-3 uppercase">
        {result.hits.length} {result.hits.length === 1 ? "match" : "matches"} across all logs
        {isFetching && " · searching"}
      </p>
      {result.truncated && (
        <p className="border-b border-line px-4 py-2 text-sm text-amber">
          The search stopped early. Narrow it to see the rest.
        </p>
      )}
      <ul className="divide-y divide-line/60">
        {result.hits.map((hit) => (
          <li key={`${hit.path}:${hit.line}`}>
            <button
              type="button"
              onClick={() => onOpen(hit)}
              className="flex w-full min-w-0 flex-col gap-0.5 px-4 py-2.5 text-left outline-none transition-colors hover:bg-raised/60 focus-visible:bg-raised"
            >
              <span className="flex items-center gap-2">
                <span className="truncate text-sm text-ink-1">{hit.name}</span>
                <span className="shrink-0 font-mono text-[11px] text-ink-3">line {hit.line}</span>
              </span>
              <span className="truncate font-mono text-xs text-ink-2">{hit.snippet}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
