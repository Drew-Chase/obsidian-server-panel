import { Modal } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useState, type FormEvent, type ReactNode } from "react";
import { useWorldAction, worldNameProblem, type WorldAction } from "../../api/worlds";
import { errorMessage } from "../files/fileUtils";
import { FormField } from "../instance/FormField";
import { CheckboxRow } from "../ui/CheckboxRow";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";

export type WorldChangeKind = "reset" | "create" | "activate" | "delete";

interface WorldChangeDialogProps {
  instanceId: number;
  kind: WorldChangeKind;
  /** The world being switched to or deleted, or the active world for a reset. */
  world: string;
  taken: string[];
  canBackup: boolean;
  onStarted: (taskId: number) => void;
  onClose: () => void;
}

const COPY: Record<WorldChangeKind, { title: string; icon: string; confirm: string; danger: boolean }> = {
  reset: { title: "Reset world", icon: "lucide:rotate-ccw", confirm: "Reset world", danger: true },
  create: { title: "New world", icon: "lucide:sparkles", confirm: "Create world", danger: false },
  activate: { title: "Switch world", icon: "lucide:arrow-right-left", confirm: "Switch world", danger: false },
  delete: { title: "Delete world", icon: "lucide:trash-2", confirm: "Delete world", danger: true },
};

export function WorldChangeDialog({ instanceId, kind, world, taken, canBackup, onStarted, onClose }: WorldChangeDialogProps) {
  const start = useWorldAction(instanceId);
  const [name, setName] = useState("");
  const [seed, setSeed] = useState("");
  const [backup, setBackup] = useState(canBackup);
  const [error, setError] = useState<string | null>(null);
  const copy = COPY[kind];
  const trimmedName = name.trim();
  const nameProblem = kind === "create" ? worldNameProblem(trimmedName, taken) : null;

  const action = (): WorldAction => {
    switch (kind) {
      case "reset":
        return { kind, seed: seed.trim(), backup };
      case "create":
        return { kind, name: trimmedName, seed: seed.trim(), backup };
      case "activate":
      case "delete":
        return { kind, name: world, backup };
    }
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (nameProblem || start.isPending) return;
    setError(null);
    start.mutate(action(), {
      onSuccess: (started) => onStarted(started.task_id),
      onError: (failure) => setError(errorMessage(failure)),
    });
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <form onSubmit={submit}>
            <Modal.Header className="flex items-center gap-3">
              <span
                className={`grid size-10 place-items-center rounded-control ${copy.danger ? "bg-rose/12 text-rose" : "bg-secondary-tint text-secondary"}`}
              >
                <Icon icon={copy.icon} width={18} height={18} />
              </span>
              <Modal.Heading className="text-lg font-semibold text-ink-0">{copy.title}</Modal.Heading>
            </Modal.Header>
            <Modal.Body className="space-y-4 text-sm text-ink-2">
              <Description kind={kind} world={world} />
              {kind === "create" && (
                <FormField label="Name" value={name} onChange={setName} placeholder="survival-2" />
              )}
              {(kind === "reset" || kind === "create") && (
                <FormField
                  label="Seed"
                  value={seed}
                  onChange={setSeed}
                  placeholder="Random"
                  hint="Leave empty for a random seed. Text seeds work too."
                />
              )}
              <CheckboxRow isSelected={backup} onChange={setBackup} isDisabled={!canBackup}>
                Back up the server first
                {!canBackup && <span className="block text-xs text-ink-3">You need permission to create backups.</span>}
              </CheckboxRow>
              {name && nameProblem && <p className="text-rose">{nameProblem}</p>}
              {error && <p className="text-rose">{error}</p>}
            </Modal.Body>
            <Modal.Footer className="flex justify-end gap-2">
              <GhostButton onPress={onClose}>Cancel</GhostButton>
              <PrimaryButton
                type="submit"
                isDisabled={!!nameProblem || start.isPending}
                className={copy.danger ? "bg-rose text-ink-0 hover:bg-rose/85" : undefined}
              >
                {start.isPending ? "Starting…" : copy.confirm}
              </PrimaryButton>
            </Modal.Footer>
          </form>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

function Description({ kind, world }: { kind: WorldChangeKind; world: string }): ReactNode {
  const name = <span className="font-mono text-ink-1">{world}</span>;
  switch (kind) {
    case "reset":
      return (
        <p>
          Deletes {name} with its Nether and End. The server generates a new world from the seed on its next start.
        </p>
      );
    case "create":
      return <p>The server switches to the new world and generates it from the seed on its next start. {name} is kept.</p>;
    case "activate":
      return <p>The server loads {name} from its next start. The current world is kept.</p>;
    case "delete":
      return <p>Deletes {name} with its Nether and End folders.</p>;
  }
}
