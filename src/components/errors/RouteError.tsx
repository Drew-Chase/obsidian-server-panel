import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@heroui/react";
import { isRouteErrorResponse, useRouteError } from "react-router";
import { AuroraBackground } from "../ui/AuroraBackground";
import { EmptyState } from "../ui/EmptyState";
import { Logo } from "../ui/Logo";
import { isChunkError, reloadOnceForStaleChunk } from "./staleChunk";

function describe(error: unknown): string {
  if (isRouteErrorResponse(error)) return `${error.status} ${error.statusText}`;
  if (error instanceof Error) return error.message;
  return typeof error === "string" ? error : "";
}

export function RouteError({ inline = false }: { inline?: boolean }) {
  const { t } = useTranslation();
  const error = useRouteError();
  const stale = isChunkError(error);

  useEffect(() => {
    if (stale) reloadOnceForStaleChunk();
    else console.error(error);
  }, [stale, error]);

  const detail = describe(error);
  const content = (
    <div className="flex w-full max-w-lg flex-col items-center gap-6">
      {!inline && <Logo size={56} glow />}
      <EmptyState
        className="w-full"
        icon={stale ? "lucide:refresh-cw" : "lucide:triangle-alert"}
        title={stale ? t("errorPage.staleTitle") : t("errorPage.title")}
        description={
          <>
            {stale ? t("errorPage.staleBody") : t("errorPage.body")}
            {!stale && detail && (
              <code className="mt-3 block break-words rounded-lg bg-bg-3 px-3 py-2 text-left font-mono text-xs text-ink-2">
                {detail}
              </code>
            )}
          </>
        }
        action={
          <div className="flex gap-2">
            <Button variant="primary" onPress={() => window.location.reload()}>
              {t("errorPage.reload")}
            </Button>
            <Button variant="secondary" onPress={() => window.location.assign("/")}>
              {t("errorPage.home")}
            </Button>
          </div>
        }
      />
    </div>
  );

  if (inline) return <div className="grid place-items-center p-8">{content}</div>;
  return <AuroraBackground className="grid place-items-center p-8">{content}</AuroraBackground>;
}
