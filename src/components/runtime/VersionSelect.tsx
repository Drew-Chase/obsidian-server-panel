import { useMemo } from "react";
import { useMinecraftVersions, useUnavailableVersions, type LoaderKind } from "../../api/loaders";
import { SearchSelect } from "../ui/SearchSelect";
import { versionLabel } from "./loaderMeta";

interface VersionSelectProps {
  loader: LoaderKind | null;
  value: string | null;
  onChange: (version: string | null) => void;
  isDisabled?: boolean;
}

export function VersionSelect({ loader, value, onChange, isDisabled }: VersionSelectProps) {
  const { data, isLoading, isError } = useMinecraftVersions(loader);
  const { data: unavailable } = useUnavailableVersions(loader);
  const options = useMemo(() => {
    const reasons = new Map((unavailable ?? []).map((entry) => [entry.version, entry.reason]));
    return (data ?? []).map((version, index) => ({
      id: version,
      label: version,
      detail: reasons.has(version) ? "Unavailable" : index === 0 ? "Latest" : undefined,
      unavailable: reasons.get(version),
    }));
  }, [data, unavailable]);
  const empty = data !== undefined && data.length === 0;

  const placeholder = !loader
    ? "Choose a server type first"
    : isLoading
      ? "Loading versions…"
      : isError
        ? "Versions could not be loaded"
        : empty
          ? "No versions listed"
          : "Search versions";

  return (
    <SearchSelect
      label={versionLabel(loader)}
      isRequired
      emptyText="No version matches"
      options={options}
      value={value}
      onChange={onChange}
      placeholder={placeholder}
      isDisabled={isDisabled || !loader || isLoading || isError || empty}
    />
  );
}
