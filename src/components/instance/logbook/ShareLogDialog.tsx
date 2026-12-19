import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useShareLog, useSharePreview, type RedactionCounts } from "../../../api/logs";
import { CopyButton } from "../../../pages/account/CopyButton";
import { errorMessage, formatBytes } from "../../files/fileUtils";
import { GhostButton } from "../../ui/GhostButton";
import { PrimaryButton } from "../../ui/PrimaryButton";

interface ShareLogDialogProps {
  instanceId: number;
  path: string;
  name: string;
  onClose: () => void;
}

const REDACTION_LABELS: [keyof RedactionCounts, string][] = [
  ["ip_addresses", "IP addresses"],
  ["emails", "email addresses"],
  ["secrets", "passwords, tokens and keys"],
  ["user_folders", "user folder names"],
];

export function ShareLogDialog({ instanceId, path, name, onClose }: ShareLogDialogProps) {
  const preview = useSharePreview(instanceId, path);
  const share = useShareLog(instanceId);
  const data = preview.data;
  const shared = share.data;

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="lg">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex items-center gap-3">
            <span className="grid size-10 place-items-center rounded-control bg-secondary-tint text-secondary">
              <Icon icon="lucide:share-2" width={18} height={18} />
            </span>
            <Modal.Heading className="text-lg font-semibold text-ink-0">Share {name}</Modal.Heading>
          </Modal.Header>
          <Modal.Body className="space-y-4 text-sm text-ink-2">
            {preview.isError && <p className="text-rose">{errorMessage(preview.error)}</p>}
            {!data && !preview.isError && <p className="text-ink-3">Checking what would be uploaded…</p>}
            {data && !shared && (
              <>
                <p>
                  This uploads {data.lines.toLocaleString()} lines ({formatBytes(data.bytes)}) to {data.service}, a public log
                  sharing service. Anyone with the link can read it. Nothing is uploaded until you confirm.
                </p>
                {data.dropped_lines > 0 && (
                  <p className="text-amber">
                    {data.service} accepts at most 25,000 lines and 10 MiB, so the first {data.dropped_lines.toLocaleString()} lines are left out.
                  </p>
                )}
                <div className="space-y-1.5">
                  <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Removed before upload</p>
                  <ul className="grid grid-cols-2 gap-x-4 gap-y-1">
                    {REDACTION_LABELS.map(([key, label]) => (
                      <li key={key} className="flex justify-between gap-2">
                        <span>{label}</span>
                        <span className="font-mono text-ink-1">{data.redactions[key]}</span>
                      </li>
                    ))}
                  </ul>
                </div>
                {data.samples.length > 0 && (
                  <div className="space-y-1.5">
                    <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Examples of what will be sent</p>
                    <pre data-native-scroll className="max-h-40 overflow-auto rounded-control border border-line bg-canvas p-3 font-mono text-xs break-all whitespace-pre-wrap text-ink-2">
                      {data.samples.join("\n")}
                    </pre>
                  </div>
                )}
                <p className="text-ink-3">
                  Player names, chat messages and coordinates stay in the log. Read the file first if any of that is private.
                </p>
                {share.isError && <p className="text-rose">{errorMessage(share.error)}</p>}
              </>
            )}
            {shared && (
              <div className="space-y-3">
                <p className="text-green">Uploaded. Share this link:</p>
                <a href={shared.url} target="_blank" rel="noreferrer" className="block font-mono break-all text-accent underline">
                  {shared.url}
                </a>
                <CopyButton value={shared.url} label="Copy link" />
              </div>
            )}
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            <GhostButton onPress={onClose}>{shared ? "Close" : "Cancel"}</GhostButton>
            {!shared && (
              <PrimaryButton isDisabled={!data || share.isPending} onPress={() => share.mutate(path)}>
                {share.isPending ? "Uploading…" : "Upload"}
              </PrimaryButton>
            )}
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
