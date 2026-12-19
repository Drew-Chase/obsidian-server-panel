import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import type { BanOptions } from "../../../api/instances";
import { GhostButton } from "../../ui/GhostButton";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { OptionSelect } from "../../runtime/OptionSelect";
import { FormField } from "../FormField";
import { CUSTOM_DURATION, DURATION_OPTIONS, durationSeconds } from "./banDuration";

const MAX_REASON = 200;

interface BanDialogProps {
  title: string;
  subject: string;
  onConfirm: (options: BanOptions) => Promise<void>;
  onClose: () => void;
}

export function BanDialog({ title, subject, onConfirm, onClose }: BanDialogProps) {
  const [reason, setReason] = useState("");
  const [choice, setChoice] = useState("forever");
  const [customHours, setCustomHours] = useState("24");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async () => {
    const seconds = durationSeconds(choice, customHours);
    if (seconds === "invalid") {
      setError("Enter a number of hours, at least one minute.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await onConfirm({
        reason: reason.trim() || undefined,
        duration_secs: seconds ?? undefined,
      });
      onClose();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
      setBusy(false);
    }
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex items-center gap-3">
            <span className="grid size-10 place-items-center rounded-control bg-rose/12 text-rose">
              <Icon icon="lucide:ban" width={18} height={18} />
            </span>
            <div className="min-w-0">
              <Modal.Heading className="text-lg font-semibold text-ink-0">{title}</Modal.Heading>
              <p className="truncate font-mono text-[11px] text-ink-3">{subject}</p>
            </div>
          </Modal.Header>
          <Modal.Body className="space-y-4 text-sm text-ink-2">
            <OptionSelect label="Duration" options={DURATION_OPTIONS} value={choice} onChange={(value) => setChoice(value ?? "forever")} />
            {choice === CUSTOM_DURATION && (
              <FormField label="Hours" type="number" value={customHours} onChange={setCustomHours} hint="Fractions are fine, for example 0.5." />
            )}
            <FormField
              label="Reason"
              value={reason}
              onChange={(value) => setReason(value.slice(0, MAX_REASON))}
              placeholder="Shown to the player when they try to join"
            />
            {error && <p className="text-rose">{error}</p>}
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            <GhostButton onPress={onClose}>Cancel</GhostButton>
            <PrimaryButton isDisabled={busy} onPress={submit} className="bg-rose text-ink-0 hover:bg-rose/85">
              {busy ? "Working…" : "Ban"}
            </PrimaryButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
