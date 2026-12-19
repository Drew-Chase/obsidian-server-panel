import { SearchField, ToggleButton, cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { Tip } from "../ui/Tip";

interface FileSearchBarProps {
  query: string;
  onQueryChange: (query: string) => void;
  subfolders: boolean;
  onSubfoldersChange: (on: boolean) => void;
  contents: boolean;
  onContentsChange: (on: boolean) => void;
}

export function FileSearchBar({
  query,
  onQueryChange,
  subfolders,
  onSubfoldersChange,
  contents,
  onContentsChange,
}: FileSearchBarProps) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <SearchField aria-label="Find in this folder" value={query} onChange={onQueryChange} className="min-w-56 flex-1">
        <SearchField.Group>
          <SearchField.SearchIcon />
          <SearchField.Input placeholder="Find in this folder" />
          <SearchField.ClearButton />
        </SearchField.Group>
      </SearchField>
      <ScopeToggle label="Subfolders" icon="lucide:folder-tree" selected={subfolders} onChange={onSubfoldersChange} />
      <ScopeToggle label="File contents" icon="lucide:file-search" selected={contents} onChange={onContentsChange} />
    </div>
  );
}

export interface ScopeToggleProps {
  label: string;
  icon: string;
  selected: boolean;
  onChange: (on: boolean) => void;
}

export function ScopeToggle({ label, icon, selected, onChange }: ScopeToggleProps) {
  return (
    <Tip label={label} placement="top">
      <ToggleButton
        isIconOnly
        size="sm"
        aria-label={label}
        isSelected={selected}
        onChange={onChange}
        className={cn(
          "size-9 min-w-0 rounded-control border",
          selected ? "border-accent bg-accent-tint text-[#d9a8ff]" : "border-line bg-input text-ink-3 hover:text-ink-1",
        )}
      >
        <Icon icon={icon} width={16} height={16} />
      </ToggleButton>
    </Tip>
  );
}
