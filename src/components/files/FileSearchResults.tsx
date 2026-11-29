import { cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import type { FileMatch, FileSearchResult } from "../../api/files";
import { EmptyState } from "../ui/EmptyState";

interface FileSearchResultsProps {
  query: string;
  contents: boolean;
  result: FileSearchResult | undefined;
  isFetching: boolean;
  error: string | null;
  onOpen: (match: FileMatch) => void;
}

export function FileSearchResults({ query, contents, result, isFetching, error, onOpen }: FileSearchResultsProps) {
  if (error) return <p className="p-6 text-sm text-rose">{error}</p>;
  if (!result) return <p className="p-6 text-sm text-ink-3">Searching…</p>;
  if (result.matches.length === 0) {
    return <EmptyState icon="lucide:search-x" title="No matches" description={`Nothing here matches "${query}".`} />;
  }

  return (
    <div>
      <p className="border-b border-line px-4 py-2.5 font-mono text-[11px] tracking-wider text-ink-3 uppercase">
        {result.matches.length} {result.matches.length === 1 ? "match" : "matches"}
        {isFetching && " · searching"}
      </p>
      {result.truncated && (
        <p className="border-b border-line px-4 py-2 text-sm text-amber">
          Showing the first {result.matches.length} matches. Narrow the search to see the rest.
        </p>
      )}
      <ul className="divide-y divide-line/60">
        {result.matches.map((match) => (
          <li key={`${match.path}:${match.line ?? 0}`}>
            <button
              type="button"
              onClick={() => onOpen(match)}
              className="flex w-full min-w-0 items-start gap-3 px-4 py-2.5 text-left outline-none transition-colors hover:bg-raised/60 focus-visible:bg-raised"
            >
              <Icon
                icon={match.is_dir ? "lucide:folder" : "lucide:file"}
                className={cn("mt-0.5 shrink-0", match.is_dir ? "text-secondary" : "text-ink-3")}
                width={16}
                height={16}
              />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="flex min-w-0 items-center gap-2">
                  <span className="truncate text-sm text-ink-1">{match.name}</span>
                  {match.line !== null && <span className="shrink-0 font-mono text-[11px] text-ink-3">line {match.line}</span>}
                </span>
                <span className="truncate font-mono text-[11px] text-ink-3">{match.path}</span>
                {match.snippet !== null && <span className="truncate font-mono text-xs text-ink-2">{match.snippet}</span>}
              </span>
            </button>
          </li>
        ))}
      </ul>
      {contents && (
        <p className="px-4 py-2.5 font-mono text-[11px] text-ink-4">Files over 2 MiB and binary files are not searched.</p>
      )}
    </div>
  );
}
