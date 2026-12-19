import { Input, Label, Modal, TextField } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { deletedServersKey, useRecoverDeletedServer, type ArchivedServer, type SnapshotInfo } from "../../api/backups";
import { IMPORT_LOADERS } from "../../api/imports";
import { instancesKey } from "../../api/instances";
import { useTaskById } from "../../api/tasks";
import { CheckboxRow } from "../ui/CheckboxRow";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";
import { ProgressBar } from "../ui/ProgressBar";
import { archivedName, formatDateTime } from "./format";

interface RestoreDeletedDialogProps {
  archived: ArchivedServer;
  snapshot: SnapshotInfo;
  onClose: () => void;
}

interface RecoverResult {
  instance_id: number;
}

export function RestoreDeletedDialog({ archived, snapshot, onClose }: RestoreDeletedDialogProps) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const recover = useRecoverDeletedServer();
  const server = archived.server;
  const askSoftware = !server?.loader || !server.mc_version;
  const [name, setName] = useState(archivedName(archived));
  const [loader, setLoader] = useState(server?.loader ?? "");
  const [mcVersion, setMcVersion] = useState(server?.mc_version ?? "");
  const [loaderVersion, setLoaderVersion] = useState(server?.loader_version ?? "");
  const [acceptEula, setAcceptEula] = useState(false);
  const [taskId, setTaskId] = useState<number | null>(null);
  const task = useTaskById(taskId);
  const done = useRef(false);
  const result = task?.status === "finished" ? (task.result as RecoverResult | null) : null;

  useEffect(() => {
    if (!result || done.current) return;
    done.current = true;
    void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
    void queryClient.invalidateQueries({ queryKey: deletedServersKey });
    onClose();
    navigate(`/instances/${result.instance_id}`);
  }, [result, queryClient, navigate, onClose]);

  const valid = name.trim() !== "" && loader !== "" && mcVersion.trim() !== "" && acceptEula;

  const start = async () => {
    const started = await recover.mutateAsync({
      key: archived.key,
      snapshot: snapshot.id,
      request: {
        name: name.trim() || null,
        loader: loader || null,
        mc_version: mcVersion.trim() || null,
        loader_version: loaderVersion.trim() || null,
        accept_eula: acceptEula,
      },
    });
    setTaskId(started.task_id);
  };

  const running = taskId !== null;

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex items-start gap-3">
            <span className="grid size-10 place-items-center rounded-control bg-secondary-tint text-secondary">
              <Icon icon="lucide:archive-restore" width={18} height={18} />
            </span>
            <div className="min-w-0 space-y-1">
              <Modal.Heading className="text-lg font-semibold text-ink-0">Restore to a new server</Modal.Heading>
              <p className="text-xs text-ink-3">
                {archivedName(archived)} as it was on {formatDateTime(snapshot.created_at)}.
              </p>
            </div>
          </Modal.Header>
          <Modal.Body className="space-y-5">
            {running ? (
              <div className="space-y-3">
                {task?.status === "failed" ? (
                  <p className="text-sm text-rose">{task.error ?? "The server could not be restored."}</p>
                ) : (
                  <>
                    <ProgressBar value={(task?.progress ?? 0) * 100} />
                    <p className="font-mono text-xs text-ink-3">{task?.message || "Queued…"}</p>
                  </>
                )}
              </div>
            ) : (
              <>
                <TextField value={name} onChange={setName} className="flex flex-col gap-1.5">
                  <Label className="text-sm font-medium text-ink-2">Name</Label>
                  <Input />
                </TextField>
                {askSoftware && (
                  <>
                    <p className="text-xs text-ink-3">
                      This server was deleted before the panel recorded its software. Choose what it ran.
                    </p>
                    <label className="flex flex-col gap-1.5">
                      <span className="text-sm font-medium text-ink-2">Server type</span>
                      <select
                        value={loader}
                        onChange={(event) => setLoader(event.target.value)}
                        className="rounded-control border border-line bg-input px-3 py-2 text-sm text-ink-1"
                      >
                        <option value="">Choose a server type</option>
                        {IMPORT_LOADERS.map((option) => (
                          <option key={option.value} value={option.value}>
                            {option.label}
                          </option>
                        ))}
                      </select>
                    </label>
                    <TextField value={mcVersion} onChange={setMcVersion} className="flex flex-col gap-1.5">
                      <Label className="text-sm font-medium text-ink-2">Minecraft version</Label>
                      <Input placeholder="1.21.4" />
                    </TextField>
                    <TextField value={loaderVersion} onChange={setLoaderVersion} className="flex flex-col gap-1.5">
                      <Label className="text-sm font-medium text-ink-2">Loader version (optional)</Label>
                      <Input placeholder="Latest" />
                    </TextField>
                  </>
                )}
                <CheckboxRow isSelected={acceptEula} onChange={setAcceptEula}>
                  I accept the Minecraft EULA (https://aka.ms/MinecraftEULA).
                </CheckboxRow>
                {recover.error && <p className="text-sm text-rose">{recover.error.message}</p>}
              </>
            )}
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            <GhostButton onPress={onClose}>{running ? "Close" : "Cancel"}</GhostButton>
            {!running && (
              <PrimaryButton
                isDisabled={!valid || recover.isPending}
                isPending={recover.isPending}
                onPress={() => void start().catch(() => undefined)}
              >
                Create server
              </PrimaryButton>
            )}
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
