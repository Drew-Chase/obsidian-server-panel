import { cn } from "@heroui/react";
import { useMemo, useState } from "react";
import { useActivity, type ActivityFilters, type ActivityScope, type ActivitySource } from "../../api/activity";
import { EmptyState } from "../ui/EmptyState";
import { GhostButton } from "../ui/GhostButton";
import { useDebouncedValue } from "../ui/useDebouncedValue";
import { ActivityFilterBar, ALL, EMPTY_FILTERS, type FilterState } from "./ActivityFilterBar";
import { ActivityRow } from "./ActivityRow";
import { PERIODS } from "./labels";

const SEARCH_DEBOUNCE_MS = 300;

function toQuery(state: FilterState, search: string): ActivityFilters {
  const pick = (value: string) => (value === ALL ? undefined : value);
  const number = (value: string) => (value === ALL ? undefined : Number(value));
  return {
    instanceId: number(state.instanceId),
    userId: number(state.userId),
    category: pick(state.category),
    source: pick(state.source) as ActivitySource | undefined,
    search,
    sinceSecs: PERIODS.find((period) => period.id === state.period)?.secs,
  };
}

export function ActivityLog({ scope }: { scope: ActivityScope }) {
  const [filters, setFilters] = useState<FilterState>(EMPTY_FILTERS);
  const search = useDebouncedValue(filters.search, SEARCH_DEBOUNCE_MS);
  const query = useMemo(() => toQuery(filters, search), [filters, search]);
  const activity = useActivity(scope, query);
  const entries = useMemo(() => activity.data?.pages.flatMap((page) => page.entries) ?? [], [activity.data]);

  return (
    <div className="space-y-4">
      <ActivityFilterBar scope={scope} value={filters} onChange={setFilters} />
      {activity.isError && <p className="text-sm text-rose">{activity.error.message}</p>}
      {activity.isPending && <div className="h-40 animate-shimmer rounded-panel bg-raised" />}
      {activity.data && entries.length === 0 && (
        <EmptyState
          icon="lucide:history"
          title="No activity"
          description="Power actions, commands, file changes, content, backups and member changes appear here."
          className="py-10"
        />
      )}
      {entries.length > 0 && (
        <div className={cn("space-y-3", scope.kind === "panel" && "max-h-[36rem] overflow-y-auto pr-4")}>
          <ul className="divide-y divide-line">
            {entries.map((entry) => (
              <ActivityRow key={entry.id} entry={entry} showServer={scope.kind === "panel"} />
            ))}
          </ul>
          {activity.hasNextPage && (
            <GhostButton
              onPress={() => void activity.fetchNextPage()}
              isPending={activity.isFetchingNextPage}
              className="w-full"
            >
              Load older activity
            </GhostButton>
          )}
        </div>
      )}
    </div>
  );
}
