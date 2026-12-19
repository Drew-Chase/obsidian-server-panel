import { useEffect, useMemo } from "react";
import { isProxy, useLoaderBuilds, type LoaderKind } from "../../api/loaders";
import { SearchSelect } from "../ui/SearchSelect";
import { versionLabel } from "./loaderMeta";

interface LoaderVersionSelectProps {
  loader: LoaderKind | null;
  mcVersion: string | null;
  value: string | null;
  onChange: (version: string | null) => void;
  isDisabled?: boolean;
  /** Whether an empty build takes the newest stable one. A saved instance keeps an empty build empty until its loader or version changes. */
  autoPick?: boolean;
}

export function LoaderVersionSelect({ loader, mcVersion, value, onChange, isDisabled, autoPick = true }: LoaderVersionSelectProps) {
  const { data, isLoading, isError } = useLoaderBuilds(loader, mcVersion);
  const latestStable = data?.find((build) => build.stable)?.version ?? null;
  const options = useMemo(
    () =>
      (data ?? []).map((build) => ({
        id: build.version,
        label: build.version,
        detail: !build.stable ? "Unstable" : build.version === latestStable ? "Latest" : undefined,
      })),
    [data, latestStable],
  );
  const notRequired = data !== undefined && data.length === 0;
  const onlyUnstable = data !== undefined && data.length > 0 && latestStable === null;
  const chosenUnstable = data?.some((build) => build.version === value && !build.stable) ?? false;

  useEffect(() => {
    if (autoPick && value === null && latestStable !== null && !isDisabled) onChange(latestStable);
  }, [autoPick, value, latestStable, isDisabled, onChange]);

  const placeholder = !mcVersion
    ? `Choose a ${versionLabel(loader).toLowerCase()} first`
    : isLoading
      ? "Loading builds…"
      : isError
        ? "Loader versions could not be loaded"
        : notRequired
          ? isProxy(loader) ? "No build needed" : "No loader version needed"
          : onlyUnstable
            ? "Choose a build"
            : "Search builds";

  const warning = chosenUnstable
    ? "This build is not marked stable by its maintainers. Expect bugs and possible world damage."
    : onlyUnstable && value === null
      ? "No stable build exists for this version. Choose an unstable build to continue."
      : null;

  return (
    <SearchSelect
      label={isProxy(loader) ? "Build" : "Loader version"}
      emptyText="No build matches"
      options={options}
      value={value}
      onChange={onChange}
      placeholder={placeholder}
      description={warning && <span className="text-amber">{warning}</span>}
      isDisabled={isDisabled || !mcVersion || isLoading || isError || notRequired}
    />
  );
}
