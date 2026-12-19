import { hasPermission, useUpdateInstance, type InstanceView } from "../../../api/instances";
import { useCreateSchedule, useSchedules, type Schedule, type ScheduleRecord } from "../../../api/schedules";
import { PRESETS } from "../../schedules/presets";
import { GhostButton } from "../../ui/GhostButton";
import { Panel } from "../../ui/Panel";
import { StatusDot } from "../../ui/StatusDot";
import { SwitchRow } from "../../ui/SwitchRow";
import { isActive, isSleeping } from "../status";

const STOP_WHEN_EMPTY = PRESETS.find((preset) => preset.id === "stop-when-empty");

function emptyMinutes(schedule: Schedule): number | null {
  return schedule.trigger.kind === "empty_for" ? schedule.trigger.minutes : null;
}

export function SleepPanel({ view }: { view: InstanceView }) {
  const update = useUpdateInstance(view.id);

  return (
    <Panel title="Sleep">
      <div className="space-y-4">
        <SwitchRow
          label="Wake when a player joins"
          description="While the server is stopped, a light listener keeps its port open and shows it as sleeping in the server list. A player who joins starts it and is asked to join again once it is up. Players its whitelist or bans would turn away don't wake it."
          isSelected={view.wake_on_join}
          isDisabled={update.isPending}
          onChange={(wake_on_join) => update.mutate({ wake_on_join })}
        />
        {view.wake_on_join && <ListenerState view={view} />}
        {view.wake_on_join && hasPermission(view, "schedules.manage") && <EmptyStop instanceId={view.id} />}
        {update.error && <p className="text-sm text-rose">{update.error.message}</p>}
      </div>
    </Panel>
  );
}

function ListenerState({ view }: { view: InstanceView }) {
  const sleeping = isSleeping(view.status);
  const message = sleeping
    ? `Sleeping on port ${view.port}. The next player to join wakes it.`
    : isActive(view.status)
      ? "The listener takes over the port when the server stops."
      : view.suspension
        ? "A suspended server does not sleep."
        : "The listener is not running. Check the console for the reason.";
  return (
    <p className="flex items-center gap-2 text-sm text-ink-2">
      <StatusDot tone={sleeping ? "secondary" : "neutral"} pulse={sleeping} />
      {message}
    </p>
  );
}

function stopsWhenEmpty(record: ScheduleRecord): number | null {
  const { steps, enabled } = record.schedule;
  const minutes = emptyMinutes(record.schedule);
  return enabled && steps.some((step) => step.action.type === "stop") ? minutes : null;
}

function EmptyStop({ instanceId }: { instanceId: number }) {
  const schedules = useSchedules(instanceId);
  const create = useCreateSchedule(instanceId);
  if (!schedules.data) return null;
  const existing = schedules.data.find((record) => stopsWhenEmpty(record) !== null);

  if (existing) {
    const minutes = stopsWhenEmpty(existing);
    return (
      <p className="text-sm text-ink-3">
        The schedule “{existing.schedule.name}” stops the server after {minutes} {minutes === 1 ? "minute" : "minutes"} without
        players.
      </p>
    );
  }
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-control border border-line bg-input/60 p-4">
      <p className="min-w-0 flex-1 text-sm text-ink-2">Nothing stops this server when it empties, so it only sleeps after a manual stop.</p>
      {STOP_WHEN_EMPTY && (
        <GhostButton size="sm" isDisabled={create.isPending} onPress={() => create.mutate(STOP_WHEN_EMPTY.schedule)}>
          Stop it after {emptyMinutes(STOP_WHEN_EMPTY.schedule)} minutes empty
        </GhostButton>
      )}
      {create.error && <p className="w-full text-sm text-rose">{create.error.message}</p>}
    </div>
  );
}
