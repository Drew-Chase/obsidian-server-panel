import { Button, Modal, type UseOverlayStateReturn } from "@heroui/react";
import { useState, type FormEvent } from "react";
import type { UserProfile } from "../../api/auth";
import { useSaveUserBackupLimits, useUserBackupQuota, type BackupLimits } from "../../api/backupLimits";
import { useCreateUser, useDeleteUser, useSetUserPassword, useUpdateUser } from "../../api/users";
import { LimitFields } from "../../components/backups/LimitFields";
import { parseLimits, toLimitsDraft } from "../../components/backups/limits";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { GhostButton } from "../../components/ui/GhostButton";
import { FormField } from "../account/FormField";
import { SwitchRow } from "../../components/ui/SwitchRow";
import { errorMessage } from "../account/errorMessage";
import { formatRange, parseRange, sameRange, useSetPortRange, useUserPorts, type PortMove } from "../../api/ports";
import { PortMoves, PortRangeField } from "./PortRangeField";
import { SuspendAccount } from "./SuspendAccount";
import { useSetUserLimits, useUserLimits, useVisibility, type ResourceLimits } from "../../api/hosting";
import { parseResourceLimits, sameLimits, toResourceDraft } from "../../components/hosting/limits";
import { ResourceLimitFields } from "../../components/hosting/ResourceLimitFields";

const UNLIMITED: BackupLimits = { max_count: null, max_bytes: null };
const NO_LIMITS: ResourceLimits = { memory_limit_mb: null, disk_limit_gb: null };

interface UserDialogProps {
  state: UseOverlayStateReturn;
  user: UserProfile | null;
}

export function UserDialog({ state, user }: UserDialogProps) {
  return (
    <Modal state={state}>
      <Modal.Backdrop>
        <Modal.Container>
          <Modal.Dialog className="rounded-card border border-line-strong bg-panel sm:max-w-md">
            <Modal.Header>
              <Modal.Heading className="font-display text-xl font-bold text-ink-0">
                {user ? `Edit ${user.username}` : "New user"}
              </Modal.Heading>
            </Modal.Header>
            <UserFormLoader key={user?.id ?? "new"} user={user} onClose={state.close} />
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
    </Modal>
  );
}

function UserFormLoader({ user, onClose }: { user: UserProfile | null; onClose: () => void }) {
  const quota = useUserBackupQuota(user?.id);
  const limits = useUserLimits(user?.id);
  if (!user) return <UserForm user={null} backupLimits={UNLIMITED} resourceLimits={NO_LIMITS} onClose={onClose} />;
  if (!quota.data || !limits.data) {
    const failure = quota.error ?? limits.error;
    return (
      <Modal.Body>
        {failure ? (
          <p className="text-sm text-rose">{failure.message}</p>
        ) : (
          <div className="h-40 animate-shimmer rounded-control bg-raised" />
        )}
      </Modal.Body>
    );
  }
  return <UserForm user={user} backupLimits={quota.data.limits} resourceLimits={limits.data} onClose={onClose} />;
}

function parseLimit(value: string): number | undefined | null {
  const trimmed = value.trim();
  if (trimmed === "") return undefined;
  const parsed = Number(trimmed);
  return Number.isInteger(parsed) && parsed >= 0 ? parsed : null;
}

interface UserFormProps {
  user: UserProfile | null;
  backupLimits: BackupLimits;
  resourceLimits: ResourceLimits;
  onClose: () => void;
}

function UserForm({ user, backupLimits, resourceLimits, onClose }: UserFormProps) {
  const { portRanges } = useVisibility();
  const create = useCreateUser();
  const update = useUpdateUser();
  const remove = useDeleteUser();
  const setUserPassword = useSetUserPassword();
  const setPortRange = useSetPortRange();
  const ports = useUserPorts(portRanges ? (user?.id ?? null) : null);
  const saveBackupLimits = useSaveUserBackupLimits();
  const saveResourceLimits = useSetUserLimits();
  const [username, setUsername] = useState("");
  const [email, setEmail] = useState(user?.email ?? "");
  const [password, setPassword] = useState("");
  const [isAdmin, setIsAdmin] = useState(user?.is_admin ?? false);
  const [limit, setLimit] = useState(user ? String(user.instance_limit) : "");
  const [backups, setBackups] = useState(() => toLimitsDraft(backupLimits));
  const [resources, setResources] = useState(() => toResourceDraft(resourceLimits));
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [rangeText, setRangeText] = useState<string | null>(null);
  const [moved, setMoved] = useState<PortMove[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const saving =
    create.isPending || update.isPending || setUserPassword.isPending || setPortRange.isPending || saveBackupLimits.isPending || saveResourceLimits.isPending;
  const currentRange = ports.data?.range ?? null;
  const rangeValue = rangeText ?? (currentRange ? formatRange(currentRange).replace("–", "-") : "");
  const parsedRange = parseRange(rangeValue);
  const pending = saving || remove.isPending;

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const instanceLimit = parseLimit(limit);
    if (instanceLimit === null) {
      setError("The instance limit must be a whole number.");
      return;
    }
    if (parsedRange === null) {
      setError("The port range must look like 30000-30019.");
      return;
    }
    const range = parsedRange === "none" ? null : parsedRange;
    const limits = parseLimits(backups);
    if (typeof limits === "string") {
      setError(limits);
      return;
    }
    const limitsChanged = JSON.stringify(limits) !== JSON.stringify(backupLimits);
    const resourceLimitsDraft = parseResourceLimits(resources);
    if (typeof resourceLimitsDraft === "string") {
      setError(resourceLimitsDraft);
      return;
    }
    const resourcesChanged = !sameLimits(resourceLimitsDraft, resourceLimits);
    setError(null);
    try {
      if (user) {
        await update.mutateAsync({
          id: user.id,
          body: { email: email.trim(), is_admin: isAdmin, instance_limit: instanceLimit },
        });
        if (password) await setUserPassword.mutateAsync({ id: user.id, password });
        if (limitsChanged) await saveBackupLimits.mutateAsync({ userId: user.id, limits });
        if (resourcesChanged) await saveResourceLimits.mutateAsync({ userId: user.id, limits: resourceLimitsDraft });
        if (portRanges && !ports.data?.pinned && !sameRange(range, currentRange)) {
          const change = await setPortRange.mutateAsync({ id: user.id, range });
          if (change.moved.length > 0) {
            setMoved(change.moved);
            return;
          }
        }
      } else {
        const created = await create.mutateAsync({
          username: username.trim(),
          email: email.trim() || undefined,
          password,
          is_admin: isAdmin,
          instance_limit: instanceLimit,
        });
        if (portRanges && range) await setPortRange.mutateAsync({ id: created.id, range });
        if (limitsChanged) await saveBackupLimits.mutateAsync({ userId: created.id, limits });
        if (resourcesChanged) await saveResourceLimits.mutateAsync({ userId: created.id, limits: resourceLimitsDraft });
      }
      onClose();
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const destroy = () => {
    if (!user) return;
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    remove.mutate(user.id, { onSuccess: onClose, onError: (err) => setError(errorMessage(err)) });
  };

  if (moved) {
    return (
      <div className="flex flex-col">
        <Modal.Body>
          <PortMoves moved={moved} />
        </Modal.Body>
        <Modal.Footer className="flex justify-end">
          <PrimaryButton onPress={onClose}>Done</PrimaryButton>
        </Modal.Footer>
      </div>
    );
  }

  return (
    <form onSubmit={submit} className="flex flex-col">
      <Modal.Body className="space-y-5">
        {!user && (
          <>
            <FormField label="Username" value={username} onChange={setUsername} autoComplete="off" autoFocus isRequired />
            <FormField label="Temporary password" type="password" value={password} onChange={setPassword} autoComplete="new-password" isRequired />
          </>
        )}
        {user && (
          <FormField
            label="New password"
            type="password"
            value={password}
            onChange={setPassword}
            autoComplete="new-password"
            description="Optional. Replaces the password and signs the user out everywhere."
          />
        )}
        <FormField
          label="Email"
          type="email"
          value={email}
          onChange={setEmail}
          autoComplete="off"
          description={`${user ? "Leave blank to remove the address." : "Optional."} The user confirms a new address before it can receive password resets.`}
        />
        <FormField
          label="Instance limit"
          inputMode="numeric"
          value={limit}
          onChange={setLimit}
          placeholder="Server default"
          description="How many instances this user may create. Leave blank for the default."
        />
        <div className="space-y-2">
          <p className="text-sm font-medium text-ink-2">Backup limits</p>
          <LimitFields
            draft={backups}
            onChange={setBackups}
            countDescription="Across every server this user owns. Blank for no limit."
            sizeDescription="Space on disk after deduplication. Blank for no limit."
          />
        </div>
        <div className="space-y-2">
          <p className="text-sm font-medium text-ink-2">Resource limits</p>
          <ResourceLimitFields
            draft={resources}
            onChange={setResources}
            memoryDescription="The most memory one of their servers may use, and all of their running servers together. Blank for no limit."
            diskDescription="What their server folders and backups may hold together. Blank for no limit."
          />
        </div>
        <SwitchRow
          label="Administrator"
          description="Administrators manage users, settings and every instance."
          isSelected={isAdmin}
          onChange={setIsAdmin}
        />
        {portRanges && (
          <PortRangeField value={rangeValue} onChange={setRangeText} parsed={parsedRange} overview={user ? ports.data : undefined} />
        )}
        {user && !user.is_admin && <SuspendAccount user={user} />}
        {error && (
          <p role="alert" className="text-sm text-rose">
            {error}
          </p>
        )}
      </Modal.Body>
      <Modal.Footer className="flex flex-wrap items-center justify-between gap-3">
        {user ? (
          <Button variant="ghost" onPress={destroy} isPending={remove.isPending} className="rounded-control text-rose">
            {confirmDelete ? "Confirm delete" : "Delete user"}
          </Button>
        ) : (
          <span />
        )}
        <div className="flex gap-2">
          <GhostButton onPress={onClose} isDisabled={pending}>
            Cancel
          </GhostButton>
          <PrimaryButton type="submit" isPending={saving}>
            {user ? "Save changes" : "Create user"}
          </PrimaryButton>
        </div>
      </Modal.Footer>
    </form>
  );
}
