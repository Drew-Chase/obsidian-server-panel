import { cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { format } from "date-fns";
import type { MouseEvent, ReactNode } from "react";
import type { Release } from "../../api/updates";
import { Chip } from "../../components/ui/Chip";
import { anchorOf } from "./changelog";

interface ReleaseArticleProps {
  release: Release;
  current: boolean;
  /** The update an administrator can install: highlighted, with the steps under its notes. */
  featured?: boolean;
  children?: ReactNode;
}

export function formatReleaseDate(value: string | null): string {
  return value ? format(new Date(value), "d MMM yyyy") : "";
}

function openInNewTab(event: MouseEvent<HTMLElement>) {
  const link = (event.target as HTMLElement).closest("a");
  if (!link?.href) return;
  event.preventDefault();
  window.open(link.href, "_blank", "noopener,noreferrer");
}

export function ReleaseArticle({ release, current, featured = false, children }: ReleaseArticleProps) {
  return (
    <article
      id={anchorOf(release.version)}
      className={cn("scroll-mt-6 rounded-panel border bg-panel p-5 sm:p-6", featured ? "border-accent/45" : "border-line")}
    >
      <header className="mb-4 flex flex-wrap items-center gap-x-3 gap-y-2">
        <h2 className="font-mono text-xl font-semibold text-ink-0">v{release.version}</h2>
        {release.newer && (
          <Chip tone="accent" pulse={featured}>
            {featured ? "Update available" : "New"}
          </Chip>
        )}
        {current && <Chip tone="secondary">Current</Chip>}
        <span className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">{formatReleaseDate(release.published_at)}</span>
        <a
          href={release.url}
          target="_blank"
          rel="noopener noreferrer"
          className="ml-auto inline-flex items-center gap-1.5 text-xs font-medium text-ink-3 transition-colors hover:text-ink-0"
        >
          GitHub
          <Icon icon="lucide:external-link" width={12} height={12} />
        </a>
      </header>
      {release.html.trim() === "" ? (
        <p className="text-sm text-ink-3">This release was published without notes.</p>
      ) : (
        // Sanitised on the server with ammonia (crates/obsidian-content/src/render.rs), so it is safe to inject.
        <div className="rendered-html [&>*:first-child]:mt-0" onClick={openInNewTab} dangerouslySetInnerHTML={{ __html: release.html }} />
      )}
      {children}
    </article>
  );
}
