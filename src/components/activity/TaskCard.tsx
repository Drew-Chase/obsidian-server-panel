import { cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { formatDistanceToNow } from "date-fns";
import { Link } from "react-router";
import { useCancelTask, wasCancelled, type TaskStatus, type TaskView } from "../../api/tasks";
import { Chip } from "../../components/ui/Chip";
import { GhostButton } from "../../components/ui/GhostButton";
import { ProgressBar } from "../../components/ui/ProgressBar";
import type { Tone } from "../../components/ui/tone";

const STATUS: Record<TaskStatus, { label: string; tone: Tone; icon: string; badge: string }> = {
  running: { label: "Running", tone: "secondary", icon: "lucide:loader-circle", badge: "bg-secondary-tint text-secondary" },
  finished: { label: "Done", tone: "green", icon: "lucide:check", badge: "bg-green/12 text-green" },
  failed: { label: "Failed", tone: "rose", icon: "lucide:x", badge: "bg-rose/12 text-rose" },
};

function instanceLink(task: TaskView): string | null {
  const id = task.result?.instance_id;
  return typeof id === "number" ? `/instances/${id}` : null;
}

const CANCELLED: (typeof STATUS)[TaskStatus] = { label: "Cancelled", tone: "neutral", icon: "lucide:ban", badge: "bg-raised text-ink-2" };

interface TaskCardProps {
  task: TaskView;
  dismissing: boolean;
  onDismiss: () => void;
  onNavigate: () => void;
}

export function TaskCard({ task, dismissing, onDismiss, onNavigate }: TaskCardProps) {
  const cancel = useCancelTask();
  const cancelled = wasCancelled(task);
  const status = cancelled ? CANCELLED : STATUS[task.status];
  const running = task.status === "running";
  const link = instanceLink(task);
  const detail = running ? task.message : task.status === "finished" ? "Completed" : null;

  return (
    <article className="flex animate-tick-in gap-3">
      <span className={cn("grid size-8 shrink-0 place-items-center rounded-control", status.badge)}>
        <Icon icon={status.icon} width={16} height={16} className={running ? "animate-spin" : undefined} />
      </span>
      <div className="min-w-0 flex-1 space-y-2">
        <header className="flex items-start justify-between gap-2">
          <div className="min-w-0 space-y-1.5">
            <h3 className="truncate text-sm font-semibold text-ink-0">{task.title}</h3>
            <div className="flex flex-wrap items-center gap-1.5">
              <Chip tone={status.tone} pulse={running}>
                {status.label}
              </Chip>
              <Chip>{task.kind.replace(/[._]/g, " ")}</Chip>
              {task.owner === null && <Chip tone="ember">Global</Chip>}
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1">
            {link && !running && (
              <Link
                to={link}
                onClick={onNavigate}
                className="rounded-control px-2 py-1 text-xs font-medium text-accent hover:bg-accent-tint"
              >
                Open
              </Link>
            )}
            {running && task.cancellable && (
              <GhostButton size="sm" isDisabled={cancel.isPending} onPress={() => cancel.mutate(task.id)}>
                Cancel
              </GhostButton>
            )}
            {!running && (
              <GhostButton size="sm" isDisabled={dismissing} onPress={onDismiss}>
                Dismiss
              </GhostButton>
            )}
          </div>
        </header>

        {running && (
          <div className="flex items-center gap-3">
            <ProgressBar value={task.progress * 100} className="flex-1" />
            <span className="w-10 text-right font-mono text-xs text-ink-3">{Math.round(task.progress * 100)}%</span>
          </div>
        )}
        {detail && <p className="text-sm text-ink-2">{detail}</p>}
        {cancel.isError && running && <p className="text-xs text-rose">{cancel.error.message}</p>}
        {task.error && !cancelled && (
          <pre className="rounded-control border border-rose/30 bg-rose/10 p-2.5 font-mono text-xs whitespace-pre-wrap text-rose">
            {task.error}
          </pre>
        )}
        <p className="font-mono text-[10px] text-ink-4 uppercase">
          #{task.id} · updated {formatDistanceToNow(new Date(task.updated_at), { addSuffix: true })}
        </p>
      </div>
    </article>
  );
}
