import { useActivityUsers, type ActivityScope, type ActivitySource } from "../../api/activity";
import { useInstances } from "../../api/instances";
import { OptionSelect, type SelectOption } from "../runtime/OptionSelect";
import { CATEGORIES, PERIODS, SOURCE_LABELS } from "./labels";

export const ALL = "all";

export interface FilterState {
  search: string;
  category: string;
  userId: string;
  source: string;
  period: string;
  instanceId: string;
}

export const EMPTY_FILTERS: FilterState = {
  search: "",
  category: ALL,
  userId: ALL,
  source: ALL,
  period: "week",
  instanceId: ALL,
};

interface ActivityFilterBarProps {
  scope: ActivityScope;
  value: FilterState;
  onChange: (next: FilterState) => void;
}

const CATEGORY_OPTIONS: SelectOption[] = [
  { id: ALL, label: "Everything" },
  ...CATEGORIES.map(({ id, label }) => ({ id, label })),
];

const SOURCE_OPTIONS: SelectOption[] = [
  { id: ALL, label: "Anywhere" },
  ...(Object.entries(SOURCE_LABELS) as [ActivitySource, string][]).map(([id, label]) => ({ id, label })),
];

const PERIOD_OPTIONS: SelectOption[] = PERIODS.map(({ id, label }) => ({ id, label }));

export function ActivityFilterBar({ scope, value, onChange }: ActivityFilterBarProps) {
  const users = useActivityUsers(scope);
  const set = (key: keyof FilterState) => (next: string | null) => onChange({ ...value, [key]: next ?? ALL });
  const userOptions: SelectOption[] = [
    { id: ALL, label: "Everyone" },
    ...(users.data ?? []).map((user) => ({ id: String(user.user_id), label: user.username })),
  ];

  return (
    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-[minmax(12rem,1fr)_repeat(auto-fit,minmax(9rem,11rem))]">
      <label className="flex flex-col gap-1">
        <span className="text-sm font-medium text-ink-2">Search</span>
        <input
          type="search"
          value={value.search}
          onChange={(event) => onChange({ ...value, search: event.target.value })}
          placeholder="Path, command, name…"
          className="h-9 rounded-control border border-line bg-input px-3 text-sm text-ink-1 placeholder:text-ink-4 focus:border-accent"
        />
      </label>
      {scope.kind === "panel" && <ServerSelect value={value.instanceId} onChange={set("instanceId")} />}
      <OptionSelect label="Type" options={CATEGORY_OPTIONS} value={value.category} onChange={set("category")} />
      <OptionSelect label="User" options={userOptions} value={value.userId} onChange={set("userId")} />
      <OptionSelect label="Via" options={SOURCE_OPTIONS} value={value.source} onChange={set("source")} />
      <OptionSelect label="When" options={PERIOD_OPTIONS} value={value.period} onChange={set("period")} />
    </div>
  );
}

function ServerSelect({ value, onChange }: { value: string; onChange: (next: string | null) => void }) {
  const instances = useInstances();
  const options: SelectOption[] = [
    { id: ALL, label: "Every server" },
    ...(instances.data ?? []).map((instance) => ({ id: String(instance.id), label: instance.name })),
  ];
  return <OptionSelect label="Server" options={options} value={value} onChange={onChange} />;
}
