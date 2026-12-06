import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import type { ScriptReport, ScriptView } from "../../api/scripts";
import { CheckboxRow } from "./CheckboxRow";
import { GhostButton } from "./GhostButton";
import { PrimaryButton } from "./PrimaryButton";

export interface ScriptRiskProps {
  report: ScriptReport;
  title: string;
  subject: string;
  confirmLabel: string;
  isPending?: boolean;
  error?: string | null;
  onConfirm: (digest: string) => void;
  onCancel: () => void;
}

interface ScriptRiskDialogProps extends ScriptRiskProps {
  isOpen: boolean;
  onClose: () => void;
}

export function ScriptRiskDialog({ isOpen, onClose, ...content }: ScriptRiskDialogProps) {
  return (
    <Modal.Backdrop isOpen={isOpen} onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <ScriptRiskContent {...content} onCancel={onClose} />
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

export function ScriptRiskContent({
  report,
  title,
  subject,
  confirmLabel,
  isPending = false,
  error = null,
  onConfirm,
  onCancel,
}: ScriptRiskProps) {
  const [trusted, setTrusted] = useState(false);
  return (
    <>
      <Modal.Header className="flex items-start gap-3">
        <span className="grid size-10 place-items-center rounded-control bg-input text-rose">
          <Icon icon="lucide:shield-alert" width={18} height={18} />
        </span>
        <div className="min-w-0 space-y-1">
          <Modal.Heading className="text-lg font-semibold text-ink-0">This server runs a script</Modal.Heading>
          <p className="truncate font-mono text-[11px] text-ink-3">
            {title} · {subject}
          </p>
        </div>
      </Modal.Header>
      <Modal.Body className="space-y-4">
        <p className="flex items-start gap-2 rounded-control border border-rose/40 bg-input px-3 py-2.5 text-sm text-ink-2">
          <Icon icon="lucide:triangle-alert" width={16} height={16} className="mt-px shrink-0 text-rose" />
          <span>
            Malware could be installed through a script like this. It runs with the panel&apos;s permissions, and the programs it
            downloads can run too. Obsidian cannot check what the script does. Only continue if you trust where this server came
            from.
          </span>
        </p>
        {report.scripts.map((script) => (
          <ScriptDetails key={script.name} script={script} />
        ))}
        <CheckboxRow isSelected={trusted} onChange={setTrusted} isDisabled={isPending}>
          I trust where this server came from and understand the risk.
        </CheckboxRow>
        {error && <p className="text-sm text-rose">{error}</p>}
      </Modal.Body>
      <Modal.Footer className="flex justify-end gap-2">
        <GhostButton autoFocus isDisabled={isPending} onPress={onCancel}>
          Cancel
        </GhostButton>
        <PrimaryButton isDisabled={!trusted || isPending} isPending={isPending} onPress={() => onConfirm(report.digest)}>
          {confirmLabel}
        </PrimaryButton>
      </Modal.Footer>
    </>
  );
}

function ScriptDetails({ script }: { script: ScriptView }) {
  const [open, setOpen] = useState(false);
  const hasDownloads = script.commands.length > 0 || script.urls.length > 0;
  return (
    <div className="space-y-3 rounded-control border border-line bg-input px-3 py-3">
      <div className="flex flex-wrap items-center gap-2 font-mono text-xs text-ink-2">
        <span className="font-semibold text-ink-1">{script.name}</span>
        <span className="text-ink-3">{script.platform === "unix" ? "Linux and macOS" : "Windows"}</span>
        <span className="text-ink-3" title={script.sha256}>
          sha256 {script.sha256.slice(0, 16)}…
        </span>
      </div>
      {hasDownloads ? (
        <div className="space-y-2">
          {script.commands.length > 0 && (
            <ul className="space-y-1 font-mono text-[11px] text-ink-2">
              {script.commands.map((command) => (
                <li key={command} className="break-all">
                  {command}
                </li>
              ))}
            </ul>
          )}
          {script.urls.map((url) => (
            <p key={url} className="break-all font-mono text-[11px] text-ink-3">
              {url}
            </p>
          ))}
        </div>
      ) : (
        <p className="text-xs text-ink-3">No downloads found by text search. The script can still run any command.</p>
      )}
      {script.unpinned && (
        <p className="text-xs text-amber">This downloads the latest release, so the program can change between runs.</p>
      )}
      <button type="button" className="text-xs font-medium text-accent hover:underline" onClick={() => setOpen((value) => !value)}>
        {open ? "Hide script" : "View script"}
      </button>
      {open && (
        <div className="space-y-2">
          <pre className="max-h-72 overflow-auto whitespace-pre-wrap break-words rounded-control bg-panel p-3 font-mono text-[11px] text-ink-2">
            {script.text}
          </pre>
          {script.truncated && <p className="text-xs text-ink-3">Showing the first 64 KB. The checksum covers the whole file.</p>}
        </div>
      )}
    </div>
  );
}
