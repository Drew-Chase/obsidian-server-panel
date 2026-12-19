import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import type { ReactNode } from "react";
import { wasCancelled, type TaskView } from "../../api/tasks";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";
import { ProgressBar } from "../ui/ProgressBar";

interface CopyDialogProps {
  icon: string;
  title: string;
  subtitle: ReactNode;
  /** The background task, once started. The form gives way to its progress. */
  taskId: number | null;
  task: TaskView | undefined;
  confirmLabel: string;
  canConfirm: boolean;
  isPending: boolean;
  error: string | null;
  onConfirm: () => void;
  onClose: () => void;
  /** Leaves only the confirm button, for a dialog whose work is done. */
  finished?: boolean;
  children: ReactNode;
}

export function CopyDialog({
  icon,
  title,
  subtitle,
  taskId,
  task,
  confirmLabel,
  canConfirm,
  isPending,
  error,
  onConfirm,
  onClose,
  finished,
  children,
}: CopyDialogProps) {
  const running = taskId !== null;
  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex items-start gap-3">
            <span className="grid size-10 shrink-0 place-items-center rounded-control bg-accent-tint text-accent">
              <Icon icon={icon} width={18} height={18} />
            </span>
            <div className="min-w-0 space-y-1">
              <Modal.Heading className="text-lg font-semibold text-ink-0">{title}</Modal.Heading>
              <p className="text-xs text-ink-3">{subtitle}</p>
            </div>
          </Modal.Header>
          <Modal.Body className="space-y-4">
            {running ? (
              <div className="space-y-3">
                {task?.status === "failed" ? (
                  <p className="text-sm text-rose">
                    {wasCancelled(task) ? "Cancelled. Nothing was kept." : (task.error ?? "This did not finish.")}
                  </p>
                ) : (
                  <>
                    <ProgressBar value={(task?.progress ?? 0) * 100} />
                    <p className="truncate font-mono text-xs text-ink-3">{task?.message || "Queued…"}</p>
                    <p className="text-xs text-ink-3">You can close this window. The work carries on in Tasks.</p>
                  </>
                )}
              </div>
            ) : (
              <>
                {children}
                {error && <p className="text-sm text-rose">{error}</p>}
              </>
            )}
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            {!finished && <GhostButton onPress={onClose}>{running ? "Close" : "Cancel"}</GhostButton>}
            {!running && (
              <PrimaryButton isDisabled={!canConfirm || isPending} isPending={isPending} onPress={onConfirm}>
                {confirmLabel}
              </PrimaryButton>
            )}
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
