import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { errorMessage } from "../../pages/account/errorMessage";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";

interface BackupMoveDialogProps {
  from: string;
  to: string;
  onChoose: (moveExisting: boolean) => Promise<void>;
  onClose: () => void;
}

export function BackupMoveDialog({ from, to, onChoose, onClose }: BackupMoveDialogProps) {
  const [busy, setBusy] = useState<"move" | "leave" | null>(null);
  const [error, setError] = useState<string | null>(null);

  const choose = async (moveExisting: boolean) => {
    setBusy(moveExisting ? "move" : "leave");
    setError(null);
    try {
      await onChoose(moveExisting);
      onClose();
    } catch (failure) {
      setError(errorMessage(failure));
      setBusy(null);
    }
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && !busy && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex items-center gap-3">
            <span className="grid size-10 place-items-center rounded-control bg-secondary-tint text-secondary">
              <Icon icon="lucide:folder-input" width={18} height={18} />
            </span>
            <Modal.Heading className="text-lg font-semibold text-ink-0">Move the existing backups?</Modal.Heading>
          </Modal.Header>
          <Modal.Body className="space-y-3 text-sm text-ink-2">
            <p>New backups will be saved to:</p>
            <p className="break-all rounded-control bg-raised px-3 py-2 font-mono text-xs text-ink-1">{to}</p>
            <p>
              <span className="font-medium text-ink-1">Move them</span> copies every server's snapshots there and then deletes
              the old copy. Backups and restores wait until the move is done.
            </p>
            <p>
              <span className="font-medium text-ink-1">Leave them</span> keeps the old snapshots in{" "}
              <code className="break-all font-mono text-xs text-ink-1">{from}</code>. They are hidden in the panel until you
              switch back to that folder.
            </p>
            {error && <p className="text-rose">{error}</p>}
          </Modal.Body>
          <Modal.Footer className="flex flex-wrap justify-end gap-2">
            <GhostButton isDisabled={busy !== null} onPress={onClose}>
              Cancel
            </GhostButton>
            <GhostButton isDisabled={busy !== null} isPending={busy === "leave"} onPress={() => choose(false)}>
              Leave them
            </GhostButton>
            <PrimaryButton isDisabled={busy !== null} isPending={busy === "move"} onPress={() => choose(true)}>
              Move them
            </PrimaryButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
