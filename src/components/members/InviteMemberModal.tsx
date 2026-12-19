import { Modal } from "@heroui/react";
import { useState, type FormEvent } from "react";
import { useInstance } from "../../api/instances";
import { useAddMember, useMemberCandidates, useUpdateMember, type PermissionCatalog } from "../../api/members";
import { JoinAddressChip } from "../hosting/JoinAddressChip";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";
import { useDebouncedValue } from "../ui/useDebouncedValue";
import { PermissionMatrix } from "./PermissionMatrix";
import { RoleSegment } from "./RoleSegment";
import { sameMembers } from "./format";
import { UsernameField } from "./UsernameField";

const MIN_SEARCH_LENGTH = 2;
const SEARCH_DEBOUNCE_MS = 250;

interface InviteMemberModalProps {
  instanceId: number;
  catalog: PermissionCatalog;
  onClose: () => void;
}

export function InviteMemberModal({ instanceId, catalog, onClose }: InviteMemberModalProps) {
  const roles = catalog.roles.map((preset) => preset.role);
  const presetFor = (role: string) => catalog.roles.find((preset) => preset.role === role)?.permissions ?? [];

  const [username, setUsername] = useState("");
  const [role, setRole] = useState(roles[0] ?? "viewer");
  const [draft, setDraft] = useState(() => presetFor(role));
  const debouncedSearch = useDebouncedValue(username, SEARCH_DEBOUNCE_MS);
  const candidates = useMemberCandidates(instanceId, debouncedSearch);
  const instance = useInstance(instanceId);
  const add = useAddMember(instanceId);
  const update = useUpdateMember(instanceId);
  const busy = add.isPending || update.isPending;
  const error = add.error ?? update.error;

  const searchable = debouncedSearch.trim().length >= MIN_SEARCH_LENGTH;
  const chosen = username.trim();

  const chooseRole = (next: string) => {
    setRole(next);
    setDraft(presetFor(next));
  };

  const invite = async () => {
    if (!chosen) return;
    update.reset();
    const member = await add.mutateAsync({ username: chosen, role }).catch(() => null);
    if (!member) return;
    if (sameMembers(draft, member.permissions)) {
      onClose();
      return;
    }
    update.mutate({ userId: member.user_id, permissions: draft }, { onSuccess: onClose });
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="lg">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex flex-col items-start gap-1">
            <Modal.Heading className="text-lg font-semibold text-ink-0">Invite member</Modal.Heading>
            <p className="text-sm text-ink-3">Pick a panel user and a role, then adjust what they can do.</p>
            {instance.data?.join_address && (
              <p className="flex flex-wrap items-center gap-2 text-sm text-ink-3">
                Players join at
                <JoinAddressChip view={instance.data} />
              </p>
            )}
          </Modal.Header>
          <Modal.Body>
            <form
              className="space-y-5"
              onSubmit={(event: FormEvent) => {
                event.preventDefault();
                void invite();
              }}
            >
              <div className="flex flex-wrap items-end gap-4">
                <UsernameField
                  value={username}
                  onChange={setUsername}
                  suggestions={candidates.data ?? []}
                  emptyText={searchable ? "No panel user matches" : "Type at least two letters"}
                  isDisabled={busy}
                />
                <RoleSegment roles={roles} value={role} onChange={chooseRole} disabled={busy} />
              </div>
              <PermissionMatrix catalog={catalog.permissions} value={draft} onChange={setDraft} disabled={busy} />
              {error && <p className="text-sm text-rose">{error.message}</p>}
            </form>
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            <GhostButton onPress={onClose}>Cancel</GhostButton>
            <PrimaryButton isPending={busy} isDisabled={busy || !chosen} onPress={() => void invite()}>
              Add member
            </PrimaryButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
