import { useMemo } from "react";
import { useStartupPresets, type StartupPreset, type StartupPresetSource } from "../../../api/java";
import { SearchSelect, type SearchOption } from "../../ui/SearchSelect";
import { useDebouncedValue } from "../../ui/useDebouncedValue";

const NONE = "none";
const CUSTOM = "custom";
const PRESET_DEBOUNCE_MS = 300;

interface StartupPresetSelectProps {
  source: StartupPresetSource;
  memoryMaxMb: number;
  jvmArgs: string;
  onApply: (args: string, pinMemory: boolean) => void;
  isDisabled?: boolean;
}

function currentId(presets: StartupPreset[], jvmArgs: string): string {
  const trimmed = jvmArgs.trim();
  if (trimmed === "") return NONE;
  return presets.find((preset) => preset.args === trimmed)?.id ?? CUSTOM;
}

export function StartupPresetSelect({ source, memoryMaxMb, jvmArgs, onApply, isDisabled }: StartupPresetSelectProps) {
  const debouncedMemory = useDebouncedValue(memoryMaxMb, PRESET_DEBOUNCE_MS);
  const query = useStartupPresets(source, debouncedMemory);
  const presets = useMemo(() => query.data ?? [], [query.data]);
  const available = useMemo(() => presets.filter((preset) => preset.available), [presets]);
  const unavailable = presets.filter((preset) => !preset.available);
  const selectedId = currentId(presets, jvmArgs);
  const selected = presets.find((preset) => preset.id === selectedId);

  const options = useMemo<SearchOption[]>(() => {
    const list: SearchOption[] = [{ id: NONE, label: "None", detail: "Java defaults" }];
    list.push(
      ...available.map((preset) => ({ id: preset.id, label: preset.label, detail: preset.recommended ? "Recommended" : undefined })),
    );
    if (selectedId === CUSTOM) list.push({ id: CUSTOM, label: "Custom", detail: "Edited by hand" });
    return list;
  }, [available, selectedId]);

  const choose = (id: string | null) => {
    if (id === NONE) onApply("", false);
    const preset = available.find((candidate) => candidate.id === id);
    if (preset) onApply(preset.args, preset.pin_memory);
  };

  return (
    <div className="space-y-1.5">
      <SearchSelect
        label="Startup preset"
        options={options}
        value={selectedId}
        onChange={choose}
        placeholder={query.isPending && query.fetchStatus !== "idle" ? "Loading presets…" : "Choose a preset"}
        isDisabled={isDisabled}
        description={
          selected?.description ??
          (selectedId === CUSTOM
            ? "These flags no longer match a preset, for example after the memory changed. Choose one again to refresh them."
            : "Fills the JVM arguments with tuned garbage collector flags for this Java version and memory.")
        }
      />
      {unavailable.map((preset) => (
        <p key={preset.id} className="text-xs text-ink-4">
          {preset.label}: {preset.unavailable_reason}
        </p>
      ))}
    </div>
  );
}
