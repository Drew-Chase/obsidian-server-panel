import { cn, Input, Label, Modal, TextField } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router";
import { instancesKey } from "../../../api/instances";
import {
  analyzeImport,
  createImportDraft,
  discardImport,
  IMPORT_LOADERS,
  startImport,
  type ImportAnalysis,
} from "../../../api/imports";
import { useTaskById } from "../../../api/tasks";
import { FileDropZone } from "../../files/FileDropZone";
import { uploadFile } from "../../files/uploadFile";
import { CheckboxRow } from "../../ui/CheckboxRow";
import { GhostButton } from "../../ui/GhostButton";
import { LeftoverServer } from "./LeftoverServer";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { ProgressBar } from "../../ui/ProgressBar";
import { ScriptRiskContent } from "../../ui/ScriptRiskDialog";

interface ImportServerModalProps {
  isOpen: boolean;
  onClose: () => void;
}

const MISSING = "ring-1 ring-amber";

interface ImportResult {
  instance_id: number;
}

type Phase = "pick" | "uploading" | "analyzing" | "review" | "form" | "starting" | "running" | "failed";

const SUBTITLES: Record<Phase, string> = {
  pick: "Choose the server zip to import.",
  uploading: "Uploading the zip…",
  analyzing: "Reading what is inside…",
  review: "This zip runs a script while the server is installed.",
  form: "Check what was found, fill in anything missing, then create the server.",
  starting: "Starting…",
  running: "Installing the server…",
  failed: "The import did not finish.",
};

export function ImportServerModal({ isOpen, onClose }: ImportServerModalProps) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [phase, setPhase] = useState<Phase>("pick");
  const [draftId, setDraftId] = useState<string | null>(null);
  const [analysis, setAnalysis] = useState<ImportAnalysis | null>(null);
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [mcVersion, setMcVersion] = useState("");
  const [loader, setLoader] = useState("");
  const [loaderVersion, setLoaderVersion] = useState("");
  const [launchIndex, setLaunchIndex] = useState<number | null>(null);
  const [acceptEula, setAcceptEula] = useState(false);
  const [taskId, setTaskId] = useState<number | null>(null);
  const abort = useRef<AbortController | null>(null);
  const done = useRef(false);
  const task = useTaskById(taskId);
  const result = task?.status === "finished" ? (task.result as ImportResult | null) : null;
  const leftover = task?.status === "failed" ? ((task.result as ImportResult | null)?.instance_id ?? null) : null;

  useEffect(() => {
    if (!result || done.current) return;
    done.current = true;
    void queryClient.invalidateQueries({ queryKey: instancesKey, exact: true });
    onClose();
    navigate(`/instances/${result.instance_id}`);
  }, [result, queryClient, navigate, onClose]);

  const launches = analysis?.launch_candidates ?? [];
  const formValid =
    mcVersion.trim() !== "" && loader !== "" && acceptEula && (launches.length <= 1 || launchIndex !== null);

  const reset = () => {
    abort.current?.abort();
    abort.current = null;
    done.current = false;
    setPhase("pick");
    setDraftId(null);
    setAnalysis(null);
    setProgress(0);
    setError(null);
    setName("");
    setMcVersion("");
    setLoader("");
    setLoaderVersion("");
    setLaunchIndex(null);
    setAcceptEula(false);
    setTaskId(null);
  };

  const close = () => {
    if (draftId !== null && taskId === null) void discardImport(draftId).catch(() => undefined);
    reset();
    onClose();
  };

  const begin = async (file: File) => {
    const controller = new AbortController();
    abort.current = controller;
    setError(null);
    setPhase("uploading");
    setProgress(0);
    try {
      const { draft_id } = await createImportDraft();
      setDraftId(draft_id);
      await uploadFile({
        scope: { draftId: draft_id },
        path: "server.zip",
        file,
        onProgress: setProgress,
        signal: controller.signal,
      });
      setPhase("analyzing");
      const found = await analyzeImport(draft_id);
      setAnalysis(found);
      setName(found.name ?? "");
      setMcVersion(found.mc_version ?? "");
      setLoader(found.loader ?? "");
      setLoaderVersion(found.loader_version ?? "");
      setLaunchIndex(found.launch_candidates.length === 1 ? 0 : null);
      setPhase("form");
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : "The server zip could not be read.");
      setPhase("failed");
    }
  };

  const choose = (files: File[]) => {
    const [file] = files;
    if (files.length !== 1 || !file.name.toLowerCase().endsWith(".zip")) {
      setError("Choose a single .zip file.");
      return;
    }
    void begin(file);
  };

  const create = async (scriptAck: string | null) => {
    if (draftId === null) return;
    setError(null);
    setPhase("starting");
    try {
      const started = await startImport(draftId, {
        name: name.trim() || null,
        mc_version: mcVersion.trim() || null,
        loader: loader || null,
        loader_version: loaderVersion.trim() || null,
        launch_index: launchIndex,
        accept_eula: acceptEula,
        script_ack: scriptAck,
      });
      setTaskId(started.task_id);
      setPhase("running");
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : "The server could not be created.");
      setPhase("form");
    }
  };

  const missingMc = analysis?.missing.includes("mc_version") === true && mcVersion.trim() === "";
  const missingLoader = analysis?.missing.includes("loader") === true && loader === "";
  const busy = phase === "uploading" || phase === "analyzing" || phase === "starting";

  return (
    <Modal.Backdrop isOpen={isOpen} onOpenChange={(open) => !open && close()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          {phase === "review" && analysis?.report ? (
            <ScriptRiskContent
              report={analysis.report}
              title="Import server zip"
              subject={name.trim() || "Imported server"}
              confirmLabel="Run script and create server"
              error={error}
              onConfirm={(digest) => void create(digest)}
              onCancel={() => setPhase("form")}
            />
          ) : (
            <>
              <Modal.Header className="flex items-start gap-3">
                <span className="grid size-10 place-items-center rounded-control bg-secondary-tint text-secondary">
                  <Icon icon="lucide:archive-restore" width={18} height={18} />
                </span>
                <div className="min-w-0 space-y-1">
                  <Modal.Heading className="text-lg font-semibold text-ink-0">Import server zip</Modal.Heading>
                  <p className="text-xs text-ink-3">{SUBTITLES[phase]}</p>
                </div>
              </Modal.Header>
              <Modal.Body className="space-y-5">
                {phase === "pick" && (
                  <FileDropZone prompt="Drop the server zip to import it" onFiles={(entries) => choose(entries.map((entry) => entry.file))}>
                    <label className="flex cursor-pointer flex-col items-center gap-3 rounded-control border border-dashed border-line-strong bg-input px-4 py-10 text-center transition-colors focus-within:border-accent hover:border-accent">
                      <Icon icon="lucide:upload-cloud" width={28} height={28} className="text-accent" />
                      <span className="text-sm font-medium text-ink-0">Drag and drop a server zip here, or click to choose one</span>
                      <span className="text-xs text-ink-3">
                        Obsidian reads the zip to find the Minecraft version, the mod loader and how the server starts.
                      </span>
                      <input
                        type="file"
                        accept=".zip,application/zip"
                        className="sr-only"
                        onChange={(event) => {
                          const files = Array.from(event.target.files ?? []);
                          event.target.value = "";
                          if (files.length > 0) choose(files);
                        }}
                      />
                    </label>
                  </FileDropZone>
                )}
                {phase === "uploading" && (
                  <div className="space-y-3">
                    <ProgressBar value={progress * 100} />
                    <p className="font-mono text-xs text-ink-3">Uploading…</p>
                  </div>
                )}
                {phase === "analyzing" && <p className="text-sm text-ink-3">Reading what is inside the zip…</p>}
                {phase === "form" && analysis && (
                  <>
                    {(missingMc || missingLoader) && (
                      <p className="flex items-start gap-2 rounded-control border border-amber/40 bg-input px-3 py-2.5 text-sm text-ink-2">
                        <Icon icon="lucide:triangle-alert" width={16} height={16} className="mt-px shrink-0 text-amber" />
                        Obsidian could not find everything it needs in this zip. Fill in the highlighted fields.
                      </p>
                    )}
                    <TextField value={name} onChange={setName} className="flex flex-col gap-1.5">
                      <Label className="text-sm font-medium text-ink-2">Name</Label>
                      <Input placeholder="Imported server" />
                    </TextField>
                    <TextField value={mcVersion} onChange={setMcVersion} className="flex flex-col gap-1.5">
                      <Label className="text-sm font-medium text-ink-2">Minecraft version</Label>
                      <Input placeholder="1.21.4" className={cn(missingMc && MISSING)} />
                    </TextField>
                    <label className="flex flex-col gap-1.5">
                      <span className="text-sm font-medium text-ink-2">Mod loader</span>
                      <select
                        value={loader}
                        onChange={(event) => setLoader(event.target.value)}
                        aria-invalid={missingLoader}
                        className={cn("rounded-control border border-line bg-input px-3 py-2 text-sm text-ink-1", missingLoader && MISSING)}
                      >
                        <option value="">Choose a loader</option>
                        {IMPORT_LOADERS.map((option) => (
                          <option key={option.value} value={option.value}>
                            {option.label}
                          </option>
                        ))}
                      </select>
                    </label>
                    <TextField value={loaderVersion} onChange={setLoaderVersion} className="flex flex-col gap-1.5">
                      <Label className="text-sm font-medium text-ink-2">Loader version (optional)</Label>
                      <Input placeholder="Detected or latest" />
                    </TextField>
                    {launches.length > 0 && (
                      <fieldset className="space-y-2">
                        <legend className="text-sm font-medium text-ink-2">Launch file</legend>
                        {launches.map((candidate, index) => (
                          <label key={candidate.label} className="flex items-center gap-2 font-mono text-xs text-ink-2">
                            <input
                              type="radio"
                              name="launch"
                              checked={launchIndex === index}
                              onChange={() => setLaunchIndex(index)}
                            />
                            {candidate.label}
                          </label>
                        ))}
                      </fieldset>
                    )}
                    {analysis.missing.includes("launch") && (
                      <p className="text-xs text-ink-3">
                        No launch file was found. Obsidian will try to install the loader instead.
                      </p>
                    )}
                    <CheckboxRow isSelected={acceptEula} onChange={setAcceptEula}>
                      I accept the Minecraft EULA (https://aka.ms/MinecraftEULA).
                    </CheckboxRow>
                  </>
                )}
                {phase === "running" && (
                  <div className="space-y-3">
                    {task?.status === "failed" ? (
                      <>
                        <p className="text-sm text-rose">{task.error ?? "The server could not be installed."}</p>
                        {leftover !== null && <LeftoverServer instanceId={leftover} onDone={close} />}
                      </>
                    ) : (
                      <>
                        <ProgressBar value={(task?.progress ?? 0) * 100} />
                        <p className="font-mono text-xs text-ink-3">{task?.message || "Queued…"}</p>
                      </>
                    )}
                  </div>
                )}
                {error && <p className="text-sm text-rose">{error}</p>}
              </Modal.Body>
              <Modal.Footer className="flex justify-end gap-2">
                <GhostButton onPress={close}>{phase === "running" ? "Close" : "Cancel"}</GhostButton>
                {phase === "form" && (
                  <PrimaryButton
                    isDisabled={!formValid}
                    onPress={() => (analysis?.report ? setPhase("review") : void create(null))}
                  >
                    {analysis?.report ? "Continue" : "Create server"}
                  </PrimaryButton>
                )}
                {busy && <PrimaryButton isPending>Working…</PrimaryButton>}
              </Modal.Footer>
            </>
          )}
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
