import { Modal } from "@heroui/react";
import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router";
import { useTransferInstance, type InstanceView } from "../../../api/instances";
import { useMemberCandidates, usePermissionCatalog } from "../../../api/members";
import { useCurrentUser } from "../../../api/session";
import { RoleSegment } from "../../members/RoleSegment";
import { UsernameField } from "../../members/UsernameField";
import { GhostButton } from "../../ui/GhostButton";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { useDebouncedValue } from "../../ui/useDebouncedValue";

const MIN_SEARCH_LENGTH = 2;
const SEARCH_DEBOUNCE_MS = 250;
const NO_ACCESS = "none";

export function TransferOwnership({ view }: { view: InstanceView }) {
  const [open, setOpen] = useState(false);

  return (
    <div className="flex flex-wrap items-center justify-between gap-3 border-t border-line pt-5">
      <div>
        <p className="text-sm font-medium text-ink-1">Transfer ownership</p>
        <p className="text-xs text-ink-3">
          Gives this server to another user. It keeps its port and files, and counts toward their instance limit.
        </p>
      </div>
      <GhostButton onPress={() => setOpen(true)}>
        Transfer
      </GhostButton>
      {open && <TransferModal view={view} onClose={() => setOpen(false)} />}
    </div>
  );
}

function TransferModal({ view, onClose }: { view: InstanceView; onClose: () => void }) {
  const navigate = useNavigate();
  const me = useCurrentUser();
  const catalog = usePermissionCatalog();
  const transfer = useTransferInstance(view.id);
  const [username, setUsername] = useState("");
  const [keep, setKeep] = useState(NO_ACCESS);
  const debounced = useDebouncedValue(username, SEARCH_DEBOUNCE_MS);
  const candidates = useMemberCandidates(view.id, debounced, true);

  const searchable = debounced.trim().length >= MIN_SEARCH_LENGTH;
  const chosen = username.trim();
  const roles = [NO_ACCESS, ...(catalog.data?.roles.map((preset) => preset.role) ?? [])];
  const keepsAccess = keep !== NO_ACCESS || me.data?.is_admin === true;

  const submit = () => {
    if (!chosen) return;
    transfer.mutate(
      { username: chosen, keepAccessAs: keep === NO_ACCESS ? null : keep },
      {
        onSuccess: () => {
          onClose();
          if (!keepsAccess) navigate("/");
        },
      },
    );
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(next) => !next && onClose()}>
      <Modal.Container size="lg">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex flex-col items-start gap-1">
            <Modal.Heading className="text-lg font-semibold text-ink-0">Transfer {view.name}</Modal.Heading>
            <p className="text-sm text-ink-3">The new owner gets full control. Only they or an administrator can transfer it again.</p>
          </Modal.Header>
          <Modal.Body>
            <form
              className="space-y-5"
              onSubmit={(event: FormEvent) => {
                event.preventDefault();
                submit();
              }}
            >
              <UsernameField
                value={username}
                onChange={setUsername}
                suggestions={candidates.data ?? []}
                emptyText={searchable ? "No panel user matches" : "Type at least two letters"}
                isDisabled={transfer.isPending}
              />
              <div className="space-y-2">
                <p className="text-sm font-medium text-ink-2">Previous owner keeps</p>
                <RoleSegment roles={roles} value={keep} onChange={setKeep} disabled={transfer.isPending} />
              </div>
              {transfer.error && <p className="text-sm text-rose">{transfer.error.message}</p>}
            </form>
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            <GhostButton onPress={onClose}>Cancel</GhostButton>
            <PrimaryButton isPending={transfer.isPending} isDisabled={transfer.isPending || !chosen} onPress={submit}>
              Transfer server
            </PrimaryButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
