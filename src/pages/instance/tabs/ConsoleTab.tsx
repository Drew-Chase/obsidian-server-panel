import { useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import { useInstanceId } from "../../../components/instance/useInstanceId";
import { CommandInput } from "../../../components/instance/console/CommandInput";
import { ConsoleView } from "../../../components/instance/console/ConsoleView";
import { LogsPanel } from "../../../components/instance/logbook/LogsPanel";
import { isActive, isRunning } from "../../../components/instance/status";
import { StatusChip } from "../../../components/instance/InstanceChips";
import { JoinAddressChip } from "../../../components/hosting/JoinAddressChip";
import { HistoryPanel } from "../../../components/instance/stats/HistoryPanel";
import { StatsStrip } from "../../../components/instance/stats/StatsStrip";
import { useStatsHistory } from "../../../components/instance/stats/useStatsHistory";
import { consoleKey, useConsoleBacklog, useInstance, useSendCommand } from "../../../api/instances";
import { useLiveConsole } from "../../../api/instanceLive";
import { GhostButton } from "../../../components/ui/GhostButton";
import { SectionTabs, type SectionTab } from "../../../components/ui/SectionTabs";
import { PlayersPanels } from "./PlayersTab";

type ConsoleMode = "live" | "history" | "logs";

const VIEWS: SectionTab<ConsoleMode>[] = [
  { id: "live", label: "Live" },
  { id: "history", label: "History" },
  { id: "logs", label: "Past logs" },
];

export function ConsoleTab() {
  const id = useInstanceId();
  const queryClient = useQueryClient();
  const [params, setParams] = useSearchParams();
  const instance = useInstance(id);
  const backlog = useConsoleBacklog(id);
  const send = useSendCommand(id);
  useLiveConsole(id);

  const requested = params.get("view");
  const view: ConsoleMode = requested === "logs" || requested === "history" ? requested : "live";
  const changeView = (next: ConsoleMode) =>
    setParams(
      (current) => {
        const updated = new URLSearchParams(current);
        if (next !== "live") updated.set("view", next);
        else updated.delete("view");
        return updated;
      },
      { replace: true },
    );

  const lines = backlog.data ?? [];
  const status = instance.data?.status;
  const active = status ? isActive(status) : false;
  const running = status ? isRunning(status) : false;
  const live = useStatsHistory(id, running);

  return (
    <div className="grid grid-cols-1 min-h-[30rem] flex-none items-stretch gap-5 px-4 sm:px-8 pb-8 xl:h-[calc(100dvh_-_var(--instance-top-h,0px)_-_1.5rem)] xl:grid-rows-1 xl:grid-cols-[20rem_minmax(0,1fr)]">
      <aside className="order-last flex min-h-0 min-w-0 flex-col xl:order-first xl:overflow-y-auto xl:pr-4">
        <PlayersPanels />
      </aside>
      <div className="flex min-h-0 min-w-0 flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <SectionTabs label="Console view" tabs={VIEWS} value={view} onChange={changeView} />
            {view === "live" && instance.data && <StatusChip instance={instance.data} />}
            {view === "live" && instance.data && <JoinAddressChip view={instance.data} />}
            {view === "live" && <span className="font-mono text-xs text-ink-3">{lines.length} lines</span>}
          </div>
          {view === "live" && (
            <div className="flex items-center gap-2">
              {send.error && <span className="text-xs text-rose">{send.error.message}</span>}
              <GhostButton size="sm" onPress={() => queryClient.setQueryData(consoleKey(id), [])}>
                Clear
              </GhostButton>
            </div>
          )}
        </div>
        {view === "logs" ? (
          <LogsPanel instanceId={id} />
        ) : view === "history" ? (
          <HistoryPanel id={id} memoryMaxMb={instance.data?.memory_max_mb ?? 0} />
        ) : (
          <>
            <StatsStrip
              running={running}
              stats={live.stats}
              cpu={live.cpu}
              memory={live.memory}
              memoryMaxMb={instance.data?.memory_max_mb ?? 0}
              loader={instance.data?.loader ?? "vanilla"}
            />
            {backlog.isError && <p className="text-sm text-rose">{backlog.error.message}</p>}
            <ConsoleView lines={lines} />
            <CommandInput disabled={!active} onSubmit={(line) => send.mutate(line)} />
          </>
        )}
      </div>
    </div>
  );
}
