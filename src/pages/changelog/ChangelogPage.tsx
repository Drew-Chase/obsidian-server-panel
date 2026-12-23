import { Icon } from "@iconify-icon/react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { useCurrentUser } from "../../api/session";
import { useReleases, useUpdateStatus, useVersions } from "../../api/updates";
import { useLoadMoreOnView } from "../../components/content/useLoadMoreOnView";
import { useSmoothScroll } from "../../components/layout/SmoothScroll";
import { EmptyState } from "../../components/ui/EmptyState";
import { GhostButton } from "../../components/ui/GhostButton";
import { PageHeader } from "../../components/ui/PageHeader";
import { errorMessage } from "../account/errorMessage";
import { useSettingsScrollSpy } from "../settings/useSettingsScrollSpy";
import { RELEASES_URL, anchorOf, isLoaded, showsUpdate, versionFromHash } from "./changelog";
import { ReleaseArticle } from "./ReleaseArticle";
import { UpdateSteps } from "./UpdateSteps";
import { VersionNav } from "./VersionNav";

const SCROLL_OFFSET = -24;

export function ChangelogPage() {
  const location = useLocation();
  const navigate = useNavigate();
  const lenis = useSmoothScroll();
  const status = useUpdateStatus();
  const versions = useVersions();
  const releases = useReleases();
  const { data: user } = useCurrentUser();
  const scroller = useRef<HTMLElement | null>(null);
  const [target, setTarget] = useState<string | null>(null);

  const loaded = useMemo(() => releases.data?.pages.flatMap((page) => page.releases) ?? [], [releases.data]);
  const anchors = useMemo(() => loaded.map((release) => anchorOf(release.version)), [loaded]);
  const active = versionFromHash(useSettingsScrollSpy(anchors, anchors[0] ?? ""));
  const updating = showsUpdate(status.data, user?.is_admin === true);
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } = releases;

  const loadNext = useCallback(() => void fetchNextPage(), [fetchNextPage]);
  const sentinel = useLoadMoreOnView(scroller, hasNextPage && !isFetchingNextPage && !isFetchNextPageError, loadNext);

  useEffect(() => {
    setTarget(versionFromHash(location.hash));
  }, [location.key]);

  useEffect(() => {
    if (!target) return;
    if (isLoaded(loaded, target)) {
      const element = document.getElementById(anchorOf(target));
      setTarget(null);
      // A web font that arrives after the jump changes every height above the release.
      void document.fonts.ready.then(() => {
        if (element && lenis) lenis.scrollTo(element, { offset: SCROLL_OFFSET });
        else element?.scrollIntoView({ block: "start" });
      });
      return;
    }
    const unknown = versions.data !== undefined && !versions.data.some((entry) => entry.version === target);
    if (unknown || isFetchNextPageError || (releases.isSuccess && !hasNextPage)) setTarget(null);
    else if (releases.isSuccess && !isFetchingNextPage) void fetchNextPage();
  }, [target, loaded, versions.data, releases.isSuccess, hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage, lenis]);

  const select = (version: string) => navigate({ hash: anchorOf(version) }, { replace: true });
  const current = status.data?.current_version;

  return (
    <div
      ref={(node) => {
        scroller.current = node?.closest("main") ?? null;
      }}
      className="mx-auto w-full max-w-[1920px]"
    >
      <PageHeader
        title="Changelog"
        subtitle={current ? `What changed in each release. This panel runs v${current}.` : "What changed in each release."}
        actions={
          <a
            href={RELEASES_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex h-9 items-center gap-2 rounded-control border border-line-strong px-3 text-sm font-medium text-ink-1 transition-colors hover:bg-raised"
          >
            <Icon icon="simple-icons:github" width={14} height={14} />
            Releases on GitHub
          </a>
        }
      />
      <div className="flex flex-col gap-8 px-4 pb-8 sm:px-8 md:flex-row">
        {(versions.data?.length ?? 0) > 0 && <VersionNav versions={versions.data ?? []} active={target ?? active} onSelect={select} />}
        <div className="mx-auto flex w-full max-w-4xl min-w-0 flex-1 flex-col gap-6">
          {releases.isPending && <Loading />}
          {releases.isError && loaded.length === 0 && (
            <EmptyState
              icon="lucide:cloud-off"
              title="The release notes could not be loaded"
              description={errorMessage(releases.error)}
              action={<GhostButton onPress={() => void releases.refetch()}>Try again</GhostButton>}
            />
          )}
          {releases.isSuccess && loaded.length === 0 && <NothingToShow checksOff={status.data?.check_enabled === false} />}
          {loaded.map((release, index) => {
            const featured = updating && index === 0 && release.newer;
            return (
              <ReleaseArticle key={release.version} release={release} current={release.version === current} featured={featured}>
                {featured && status.data && <UpdateSteps method={status.data.method} release={release} />}
              </ReleaseArticle>
            );
          })}
          {isFetchingNextPage && <Loading />}
          {isFetchNextPageError && (
            <div className="flex items-center justify-between gap-4 rounded-panel border border-line bg-panel px-5 py-4">
              <p className="text-sm text-rose">Older releases could not be loaded.</p>
              <GhostButton size="sm" onPress={loadNext}>
                Try again
              </GhostButton>
            </div>
          )}
          <div ref={sentinel} aria-hidden />
        </div>
      </div>
    </div>
  );
}

function NothingToShow({ checksOff }: { checksOff: boolean }) {
  return checksOff ? (
    <EmptyState
      icon="lucide:cloud-off"
      title="Update checks are off"
      description="The panel does not ask GitHub for releases. An administrator can turn the check on under Settings, Updates, or you can read the notes on GitHub."
    />
  ) : (
    <EmptyState icon="lucide:scroll-text" title="No releases yet" description="Nothing has been published so far." />
  );
}

function Loading() {
  return <div aria-label="Loading releases" className="h-64 animate-shimmer rounded-panel bg-raised" />;
}
