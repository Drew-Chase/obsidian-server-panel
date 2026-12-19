import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useRef } from "react";
import {
  canDownload,
  isStopped,
  useResumeInstall,
  useSupplyInstallFile,
  useUnfinishedInstalls,
  type PendingFile,
  type UnfinishedInstall,
} from "../../api/modpackInstalls";
import { Chip } from "../ui/Chip";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";
import { installStatus, stoppedAt } from "./describe";
import { InstallActions } from "./InstallActions";

interface UnfinishedInstallDialogProps {
  instanceId: number | null;
  onClose: () => void;
  onRemoved?: () => void;
}

export function UnfinishedInstallDialog({ instanceId, onClose, onRemoved }: UnfinishedInstallDialogProps) {
  const installs = useUnfinishedInstalls();
  const install = installs.data?.find((entry) => entry.instance_id === instanceId);

  return (
    <Modal.Backdrop isOpen={instanceId !== null} onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="lg">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex items-start gap-3">
            <span className="grid size-10 shrink-0 place-items-center rounded-control bg-amber/12 text-amber">
              <Icon icon="lucide:package-x" width={18} height={18} />
            </span>
            <div className="min-w-0 space-y-1">
              <Modal.Heading className="text-lg font-semibold text-ink-0">
                {install ? `Finish ${install.instance_name}` : "Modpack install"}
              </Modal.Heading>
              <p className="font-mono text-[11px] text-ink-3 uppercase">Unfinished modpack install</p>
            </div>
          </Modal.Header>
          <Modal.Body className="space-y-4">
            {install ? (
              <InstallBody install={install} onRemoved={onRemoved ?? onClose} />
            ) : (
              <p className="flex items-center gap-2 text-sm text-green">
                <Icon icon="lucide:circle-check" width={16} height={16} />
                {installs.isPending ? "Loading…" : "Every file is in place. Nothing is left to finish."}
              </p>
            )}
          </Modal.Body>
          <Modal.Footer className="flex justify-end">
            <GhostButton onPress={onClose}>Close</GhostButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

function InstallBody({ install, onRemoved }: { install: UnfinishedInstall; onRemoved: () => void }) {
  const resume = useResumeInstall();
  const stopped = isStopped(install);
  const status = installStatus(install);
  const retryable = install.files.filter(canDownload);

  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <Chip tone={status.tone} pulse={install.running}>
          {status.label}
        </Chip>
        {install.running && <span className="text-xs text-ink-3">Follow its progress in Tasks.</span>}
      </div>
      {stopped && (
        <p className="flex items-start gap-2 rounded-control border border-amber/40 bg-input px-3 py-2.5 text-sm text-ink-2">
          <Icon icon="lucide:triangle-alert" width={16} height={16} className="mt-px shrink-0 text-amber" />
          <span>
            The install stopped {stoppedAt(install.step)}
            {install.error ? `: ${install.error}` : "."}{" "}
            {install.resumable
              ? "Resume continues where it stopped."
              : "It cannot be resumed. Upload the missing files, keep the server as it is, or remove it."}
          </span>
        </p>
      )}
      {install.files.length > 0 && (
        <section className="space-y-2">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-sm font-semibold text-ink-0">
              {install.files.length} missing {install.files.length === 1 ? "file" : "files"}
            </h3>
            {!stopped && retryable.length > 0 && (
              <PrimaryButton
                size="sm"
                isDisabled={install.running || resume.isPending}
                isPending={resume.isPending}
                onPress={() => resume.mutate({ instanceId: install.instance_id })}
              >
                <Icon icon="lucide:refresh-cw" width={14} height={14} />
                Retry all
              </PrimaryButton>
            )}
          </div>
          {resume.error && <p className="text-xs text-rose">{resume.error.message}</p>}
          <ul className="max-h-80 divide-y divide-line overflow-y-auto rounded-control border border-line pr-4">
            {install.files.map((file) => (
              <FileRow key={file.key} install={install} file={file} />
            ))}
          </ul>
          <p className="text-xs text-ink-3">
            Files the author keeps off automatic downloads open on their download page. Download them there, then upload
            them here. Files with a published checksum must match it.
          </p>
        </section>
      )}
      <InstallActions install={install} showKeep onRemoved={onRemoved} />
    </>
  );
}

function FileRow({ install, file }: { install: UnfinishedInstall; file: PendingFile }) {
  const input = useRef<HTMLInputElement>(null);
  const supply = useSupplyInstallFile(install.instance_id);
  const resume = useResumeInstall();
  const stopped = isStopped(install);
  const busy = install.running || supply.isPending || resume.isPending;

  return (
    <li className="space-y-1.5 px-3 py-2.5">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 space-y-1">
          <p className="truncate font-mono text-xs text-ink-1" title={file.target ?? file.label}>
            {file.label}
          </p>
          <div className="flex flex-wrap items-center gap-1.5">
            {file.blocked && <Chip tone="amber">Manual download</Chip>}
            {file.target && <span className="truncate font-mono text-[10px] text-ink-4">{file.target}</span>}
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {file.page_url && (
            <a
              href={file.page_url}
              target="_blank"
              rel="noreferrer noopener"
              className="inline-flex items-center gap-1 rounded-control px-2 py-1 text-xs font-medium text-accent hover:bg-accent-tint"
            >
              <Icon icon="lucide:external-link" width={13} height={13} />
              Download page
            </a>
          )}
          {!stopped && canDownload(file) && !file.blocked && (
            <GhostButton
              size="sm"
              isIconOnly
              aria-label={`Retry ${file.label}`}
              isDisabled={busy}
              onPress={() => resume.mutate({ instanceId: install.instance_id, files: [file.key] })}
            >
              <Icon icon="lucide:refresh-cw" width={14} height={14} />
            </GhostButton>
          )}
          <GhostButton size="sm" isDisabled={busy} isPending={supply.isPending} onPress={() => input.current?.click()}>
            <Icon icon="lucide:upload" width={14} height={14} />
            Upload
          </GhostButton>
          <input
            ref={input}
            type="file"
            hidden
            onChange={(event) => {
              const picked = event.target.files?.[0];
              event.target.value = "";
              if (picked) supply.mutate({ key: file.key, file: picked });
            }}
          />
        </div>
      </div>
      {file.error && <p className="text-xs break-words text-ink-3">{file.error}</p>}
      {(supply.error ?? resume.error) && <p className="text-xs text-rose">{(supply.error ?? resume.error)?.message}</p>}
    </li>
  );
}
