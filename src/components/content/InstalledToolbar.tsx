import { SearchField, ToggleButton, cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import type { ReactNode } from "react";
import type { ReleaseChannel } from "../../api/contentUpdates";
import { PrimaryButton } from "../ui/PrimaryButton";
import { SectionTabs, type SectionTab } from "../ui/SectionTabs";

const UPDATE_CHANNELS: SectionTab<ReleaseChannel>[] = [
  { id: "release", label: "Release" },
  { id: "beta", label: "Beta" },
  { id: "alpha", label: "Alpha" },
];

interface InstalledToolbarProps {
  query: string;
  onQueryChange: (query: string) => void;
  disabledCount: number;
  disabledOn: boolean;
  onDisabledChange: (on: boolean) => void;
  updateCount: number;
  updatesOn: boolean;
  onUpdatesChange: (on: boolean) => void;
  busy: boolean;
  onUpdateAll: () => void;
  channel: ReleaseChannel | null;
  onChannelChange: ((channel: ReleaseChannel) => void) | null;
}

export function InstalledToolbar({
  query,
  onQueryChange,
  disabledCount,
  disabledOn,
  onDisabledChange,
  updateCount,
  updatesOn,
  onUpdatesChange,
  busy,
  onUpdateAll,
  channel,
  onChannelChange,
}: InstalledToolbarProps) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <SearchField aria-label="Filter installed content" value={query} onChange={onQueryChange} className="min-w-56 flex-1">
        <SearchField.Group>
          <SearchField.SearchIcon />
          <SearchField.Input placeholder="Filter installed content" />
          <SearchField.ClearButton />
        </SearchField.Group>
      </SearchField>
      {disabledCount > 0 && (
        <FilterToggle selected={disabledOn} count={disabledCount} onChange={onDisabledChange}>
          Disabled
        </FilterToggle>
      )}
      {updateCount > 0 && (
        <>
          <FilterToggle selected={updatesOn} count={updateCount} onChange={onUpdatesChange}>
            Updates
          </FilterToggle>
          <PrimaryButton size="sm" isDisabled={busy} onPress={onUpdateAll}>
            <Icon icon="lucide:arrow-up-circle" width={15} height={15} />
            Update all
          </PrimaryButton>
        </>
      )}
      {channel && onChannelChange && (
        <div className="flex items-center gap-2" title="Newer builds from less stable channels are skipped unless the installed build is already on one">
          <span className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Updates from</span>
          <SectionTabs label="Update channel" tabs={UPDATE_CHANNELS} value={channel} onChange={onChannelChange} />
        </div>
      )}
    </div>
  );
}

interface FilterToggleProps {
  selected: boolean;
  count: number;
  onChange: (on: boolean) => void;
  children: ReactNode;
}

function FilterToggle({ selected, count, onChange, children }: FilterToggleProps) {
  return (
    <ToggleButton
      size="sm"
      isSelected={selected}
      onChange={onChange}
      className={cn(
        "gap-2 rounded-control border font-medium",
        selected ? "border-accent bg-accent-tint text-[#d9a8ff]" : "border-line bg-input text-ink-3 hover:text-ink-1",
      )}
    >
      {children}
      <span className="font-mono text-xs tabular-nums">{count}</span>
    </ToggleButton>
  );
}
