import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { hasPermission, usePowerAction, type InstanceView } from "../../api/instances";
import { useHealth } from "../../api/session";
import { GhostButton } from "../ui/GhostButton";
import { isActive, isTransitioning } from "./status";

export function RunnerNotice({ view }: { view: InstanceView }) {
  const { status } = view;
  const power = usePowerAction(view.id);
  const { data: health } = useHealth();
  const [dismissed, setDismissed] = useState<number | null>(null);
  const runner = status.runner;
  if (!runner?.restart_suggested || !isActive(status) || dismissed === view.id) return null;

  const started = runner.build ? `Obsidian ${runner.build}` : "an older version of Obsidian";
  const current = health?.version ? ` (now ${health.version})` : "";

  return (
    <section role="status" className="mx-4 sm:mx-8 mt-6 flex gap-3 rounded-panel border border-amber/40 bg-amber/10 px-4 py-3">
      <Icon icon="lucide:refresh-ccw-dot" width={18} height={18} className="mt-0.5 shrink-0 text-amber" />
      <div className="min-w-0 flex-1 space-y-1">
        <p className="font-mono text-[11px] tracking-wider text-amber uppercase">Restart suggested</p>
        {runner.isolation_pending ? (
          <p className="text-sm text-ink-1">
            This server started without isolation, so it can still write outside its own folder. Restart it when convenient to confine it.
          </p>
        ) : (
          <p className="text-sm text-ink-1">
            This server was started by {started}
            {current}. It keeps working, but restart it when convenient so it runs under the updated supervisor.
          </p>
        )}
        {power.error && <p className="text-xs text-rose">{power.error.message}</p>}
      </div>
      {hasPermission(view, "power.restart") && (
        <GhostButton
          size="sm"
          className="shrink-0 self-center"
          isDisabled={power.isPending || isTransitioning(status)}
          onPress={() => power.mutate("restart")}
        >
          <Icon icon="lucide:rotate-cw" width={14} height={14} />
          Restart
        </GhostButton>
      )}
      <GhostButton isIconOnly size="sm" aria-label="Dismiss restart suggestion" onPress={() => setDismissed(view.id)}>
        <Icon icon="lucide:x" width={14} height={14} />
      </GhostButton>
    </section>
  );
}
