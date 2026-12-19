import { Icon } from "@iconify-icon/react";
import { useEffect, useState } from "react";
import { hasPermission, useInstance } from "../../../api/instances";
import { useTaskById, type TaskView } from "../../../api/tasks";
import { useRefreshAfterWorldChange, useWorlds } from "../../../api/worlds";
import { isActive } from "../../../components/instance/status";
import { useInstanceId } from "../../../components/instance/useInstanceId";
import { EmptyState } from "../../../components/ui/EmptyState";
import { GhostButton } from "../../../components/ui/GhostButton";
import { Panel } from "../../../components/ui/Panel";
import { PrimaryButton } from "../../../components/ui/PrimaryButton";
import { ProgressBar } from "../../../components/ui/ProgressBar";
import { UploadWorldDialog } from "../../../components/worlds/UploadWorldDialog";
import { WorldChangeDialog, type WorldChangeKind } from "../../../components/worlds/WorldChangeDialog";
import { WorldRow } from "../../../components/worlds/WorldRow";

type Dialog = { kind: WorldChangeKind; world: string } | { kind: "upload" };

export function WorldsTab() {
  const instanceId = useInstanceId();
  const instance = useInstance(instanceId);
  const worlds = useWorlds(instanceId);
  const refresh = useRefreshAfterWorldChange(instanceId);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [taskId, setTaskId] = useState<number | null>(null);
  const task = useTaskById(taskId);
  const taskStatus = task?.status;

  useEffect(() => {
    if (taskStatus === "finished" || taskStatus === "failed") refresh();
  }, [taskStatus, refresh]);

  const view = instance.data;
  if (worlds.error) {
    return (
      <div className="px-4 sm:px-8 pb-8">
        <EmptyState icon="lucide:globe-lock" title="Worlds unavailable" description={worlds.error.message} />
      </div>
    );
  }
  if (!view || !worlds.data) return <p className="px-4 sm:px-8 font-mono text-xs text-ink-3">LOADING WORLDS…</p>;

  const list = worlds.data;
  const can = (permission: Parameters<typeof hasPermission>[1]) => hasPermission(view, permission);
  const canBackup = can("backups.create");
  const canSwitch = can("settings.edit");
  const canDelete = can("files.delete");
  const canUpload = can("files.write");
  const running = isActive(view.status);
  const locked = running || taskStatus === "running";
  const names = list.worlds.map((world) => world.name);
  const started = (id: number) => {
    setDialog(null);
    setTaskId(id);
  };

  return (
    <div className="space-y-6 px-4 sm:px-8 pb-8">
      <Panel
        title="Worlds"
        actions={
          <div className="flex flex-wrap gap-2">
            {canUpload && (
              <GhostButton isDisabled={locked} onPress={() => setDialog({ kind: "upload" })}>
                <Icon icon="lucide:upload" width={16} height={16} />
                Upload
              </GhostButton>
            )}
            {canSwitch && (
              <PrimaryButton isDisabled={locked} onPress={() => setDialog({ kind: "create", world: list.active })}>
                New world
              </PrimaryButton>
            )}
          </div>
        }
      >
        {running && (
          <p className="mb-4 flex items-center gap-2 text-sm text-amber">
            <Icon icon="lucide:octagon-pause" width={16} height={16} />
            Stop the server to change worlds. Downloads of a running world may catch it mid-save.
          </p>
        )}
        {task && <TaskLine task={task} />}
        {!list.active_exists && (
          <div className="mb-3 flex items-center gap-3 rounded-control bg-accent-tint px-3 py-3 text-sm text-ink-2">
            <Icon icon="lucide:sparkles" width={18} height={18} className="text-accent" />
            <p className="min-w-0 flex-1">
              The server creates <span className="font-mono text-ink-0">{list.active}</span> on its next start
              {list.seed ? (
                <>
                  {" "}from seed <span className="font-mono text-ink-0">{list.seed}</span>.
                </>
              ) : (
                " from a random seed."
              )}
            </p>
          </div>
        )}
        {list.worlds.length === 0 ? (
          <EmptyState
            icon="lucide:globe"
            title="No worlds yet"
            description="Start the server to generate its first world, or upload one."
          />
        ) : (
          <ul className="divide-y divide-line">
            {list.worlds.map((world) => (
              <WorldRow
                key={world.name}
                instanceId={instanceId}
                world={world}
                locked={locked}
                canSwitch={canSwitch}
                canReset={canDelete && canSwitch}
                canDelete={canDelete}
                onSwitch={() => setDialog({ kind: "activate", world: world.name })}
                onReset={() => setDialog({ kind: "reset", world: world.name })}
                onDelete={() => setDialog({ kind: "delete", world: world.name })}
              />
            ))}
          </ul>
        )}
      </Panel>

      {dialog?.kind === "upload" && (
        <UploadWorldDialog
          instanceId={instanceId}
          worlds={names}
          active={list.active}
          canActivate={canSwitch}
          canReplace={canDelete}
          canBackup={canBackup}
          onStarted={started}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog && dialog.kind !== "upload" && (
        <WorldChangeDialog
          instanceId={instanceId}
          kind={dialog.kind}
          world={dialog.world}
          taken={names}
          canBackup={canBackup}
          onStarted={started}
          onClose={() => setDialog(null)}
        />
      )}
    </div>
  );
}

function TaskLine({ task }: { task: TaskView }) {
  const running = task.status === "running";
  const text = task.status === "failed" ? (task.error ?? `${task.title} failed`) : task.message || task.title;
  return (
    <div className="mb-4 space-y-2">
      <p className={task.status === "failed" ? "font-mono text-xs text-rose" : "font-mono text-xs text-ink-3"}>
        {task.status === "finished" ? `${task.title.toUpperCase()} · DONE` : text.toUpperCase()}
      </p>
      {running && <ProgressBar value={task.progress * 100} />}
    </div>
  );
}
