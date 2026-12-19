import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { cancelUpload } from "../../api/files";
import { useWorldAction, worldNameFromFile, worldNameProblem } from "../../api/worlds";
import { formatBytes } from "../backups/format";
import { errorMessage } from "../files/fileUtils";
import { uploadFile } from "../files/uploadFile";
import { FormField } from "../instance/FormField";
import { CheckboxRow } from "../ui/CheckboxRow";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";
import { ProgressBar } from "../ui/ProgressBar";

interface UploadWorldDialogProps {
  instanceId: number;
  worlds: string[];
  active: string;
  canActivate: boolean;
  canReplace: boolean;
  canBackup: boolean;
  onStarted: (taskId: number) => void;
  onClose: () => void;
}

export function UploadWorldDialog({
  instanceId,
  worlds,
  active,
  canActivate,
  canReplace,
  canBackup,
  onStarted,
  onClose,
}: UploadWorldDialogProps) {
  const picker = useRef<HTMLInputElement>(null);
  const abort = useRef<AbortController | null>(null);
  const importWorld = useWorldAction(instanceId);
  const [file, setFile] = useState<File | null>(null);
  const [name, setName] = useState("");
  const [replace, setReplace] = useState(false);
  const [activate, setActivate] = useState(canActivate);
  const [backup, setBackup] = useState(canBackup);
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => () => abort.current?.abort(), []);

  const trimmed = name.trim();
  const exists = worlds.includes(trimmed);
  const problem = worldNameProblem(trimmed, replace && exists ? [] : worlds);
  const busy = progress !== null;
  const replacingActive = replace && exists && trimmed === active;

  const choose = (picked: File | undefined) => {
    if (!picked) return;
    setFile(picked);
    setName(worldNameFromFile(picked.name));
    setError(null);
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!file || problem || busy) return;
    const controller = new AbortController();
    const scope = { worldsOf: instanceId };
    abort.current = controller;
    setError(null);
    setProgress(0);
    let uploadId: string | null = null;
    try {
      uploadId = await uploadFile({ scope, path: "world.zip", file, onProgress: setProgress, signal: controller.signal });
      const started = await importWorld.mutateAsync({
        kind: "import",
        uploadId,
        name: trimmed,
        replace: replace && exists,
        activate,
        backup,
      });
      onStarted(started.task_id);
    } catch (failure) {
      if (uploadId) void cancelUpload(scope, uploadId).catch(() => undefined);
      if (!controller.signal.aborted) setError(errorMessage(failure));
      setProgress(null);
    }
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <form onSubmit={submit}>
            <Modal.Header className="flex items-center gap-3">
              <span className="grid size-10 place-items-center rounded-control bg-secondary-tint text-secondary">
                <Icon icon="lucide:upload" width={18} height={18} />
              </span>
              <Modal.Heading className="text-lg font-semibold text-ink-0">Upload world</Modal.Heading>
            </Modal.Header>
            <Modal.Body className="space-y-4 text-sm text-ink-2">
              <p>
                Upload a zip of a world folder. Singleplayer saves work, and so do zips of a whole server: only the world
                and its Nether and End folders are kept.
              </p>
              <input
                ref={picker}
                type="file"
                accept=".zip,application/zip"
                hidden
                onChange={(event) => choose(event.target.files?.[0])}
              />
              <div className="flex items-center gap-3 rounded-control border border-line bg-input px-3 py-2.5">
                <Icon icon="lucide:file-archive" width={18} height={18} className="shrink-0 text-ink-3" />
                <span className="min-w-0 flex-1 truncate font-mono text-xs text-ink-1">
                  {file ? `${file.name} · ${formatBytes(file.size)}` : "No file chosen"}
                </span>
                <GhostButton size="sm" isDisabled={busy} onPress={() => picker.current?.click()}>
                  Choose zip
                </GhostButton>
              </div>
              {file && (
                <>
                  <FormField label="World name" value={name} onChange={setName} isDisabled={busy} />
                  {exists && (
                    <CheckboxRow isSelected={replace} onChange={setReplace} isDisabled={busy || !canReplace}>
                      Replace the existing {trimmed}
                      {!canReplace && <span className="block text-xs text-ink-3">You need permission to delete files.</span>}
                    </CheckboxRow>
                  )}
                  {!replacingActive && (
                    <CheckboxRow isSelected={activate} onChange={setActivate} isDisabled={busy || !canActivate}>
                      Make it the active world
                    </CheckboxRow>
                  )}
                  <CheckboxRow isSelected={backup} onChange={setBackup} isDisabled={busy || !canBackup}>
                    Back up the server first
                  </CheckboxRow>
                </>
              )}
              {busy && (
                <div className="space-y-2">
                  <ProgressBar value={(progress ?? 0) * 100} />
                  <p className="font-mono text-xs text-ink-3">UPLOADING {Math.floor((progress ?? 0) * 100)}%</p>
                </div>
              )}
              {file && trimmed && problem && <p className="text-rose">{problem}</p>}
              {error && <p className="text-rose">{error}</p>}
            </Modal.Body>
            <Modal.Footer className="flex justify-end gap-2">
              <GhostButton onPress={onClose}>Cancel</GhostButton>
              <PrimaryButton type="submit" isDisabled={!file || !!problem || busy}>
                {busy ? "Uploading…" : "Upload"}
              </PrimaryButton>
            </Modal.Footer>
          </form>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
