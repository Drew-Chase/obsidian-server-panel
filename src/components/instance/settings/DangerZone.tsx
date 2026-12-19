import { useState } from "react";
import { useNavigate } from "react-router";
import { useCurrentUser } from "../../../api/session";
import { useBackupStats } from "../../../api/backups";
import { useDeleteInstance, type InstanceView } from "../../../api/instances";
import { formatBytes } from "../../backups/format";
import { CheckboxRow } from "../../ui/CheckboxRow";
import { FormField } from "../FormField";
import { GhostButton } from "../../ui/GhostButton";
import { Panel } from "../../ui/Panel";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { TransferOwnership } from "./TransferOwnership";
import { SuspendServer } from "./SuspendServer";
import { useVisibility } from "../../../api/hosting";
import { ScriptRiskDialog } from "../../ui/ScriptRiskDialog";
import { useReinstallWithReview } from "../useReinstallWithReview";
import { isActive } from "../status";

export function DangerZone({ view }: { view: InstanceView }) {
  const navigate = useNavigate();
  const me = useCurrentUser();
  const { suspendServer } = useVisibility();
  const review = useReinstallWithReview(view.id);
  const remove = useDeleteInstance(view.id);
  const [confirming, setConfirming] = useState(false);
  const [typed, setTyped] = useState("");
  const [dropBackups, setDropBackups] = useState(false);
  const stats = useBackupStats(view.id);
  const backups = stats.data?.snapshots ?? 0;

  const busy = isActive(view.status) || view.status.installing;
  const isAdmin = me.data?.is_admin === true;
  const canDelete = me.data !== undefined && (isAdmin || (me.data.id === view.owner_id && !view.suspension));
  const confirmed = typed === view.name;

  return (
    <Panel title="Maintenance">
      <div className="space-y-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <p className="text-sm font-medium text-ink-1">Reinstall server files</p>
            <p className="text-xs text-ink-3">Re-downloads the server jar and runtime. Stop the server first.</p>
          </div>
          <GhostButton isDisabled={busy || review.reinstall.isPending || review.checking} onPress={review.start}>
            Reinstall
          </GhostButton>
        </div>
        {(review.reinstall.error || review.checkError) && (
          <p className="text-sm text-rose">{review.reinstall.error?.message ?? review.checkError}</p>
        )}
        {review.report && (
          <ScriptRiskDialog
            isOpen
            report={review.report}
            title="Reinstall server"
            subject={view.name}
            confirmLabel="Run script and reinstall"
            isPending={review.reinstall.isPending}
            error={review.reinstall.error?.message ?? null}
            onConfirm={review.confirm}
            onCancel={review.cancel}
            onClose={review.cancel}
          />
        )}

        {canDelete && <TransferOwnership view={view} />}

        {isAdmin && suspendServer && <SuspendServer view={view} />}

        {canDelete && (
          <div className="space-y-3 border-t border-line pt-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <p className="text-sm font-medium text-rose">Delete instance</p>
                <p className="text-xs text-ink-3">
                  Removes the server, its world and its files. This cannot be undone. Its backups are kept unless you
                  choose otherwise.
                </p>
              </div>
              {!confirming && (
                <GhostButton isDisabled={busy} onPress={() => setConfirming(true)} className="border-rose/40 text-rose">
                  Delete
                </GhostButton>
              )}
            </div>
            {confirming && (
              <div className="space-y-3">
                {backups > 0 && (
                  <div className="space-y-2 rounded-control border border-line bg-input px-3 py-3">
                    <p className="text-xs leading-relaxed text-ink-3">
                      This server has {backups} {backups === 1 ? "backup" : "backups"} using{" "}
                      {formatBytes(stats.data?.stored_bytes ?? 0)}. Kept backups can be restored to a new server from
                      the New server page.
                    </p>
                    <CheckboxRow isSelected={dropBackups} onChange={setDropBackups}>
                      Delete its backups too
                    </CheckboxRow>
                  </div>
                )}
                <FormField label={`Type "${view.name}" to confirm`} value={typed} onChange={setTyped} />
                {remove.error && <p className="text-sm text-rose">{remove.error.message}</p>}
                <div className="flex justify-end gap-2">
                  <GhostButton
                    onPress={() => {
                      setConfirming(false);
                      setTyped("");
                      setDropBackups(false);
                    }}
                  >
                    Cancel
                  </GhostButton>
                  <PrimaryButton
                    isDisabled={!confirmed || remove.isPending}
                    isPending={remove.isPending}
                    onPress={() =>
                      remove.mutate(dropBackups && backups > 0 ? "delete" : "keep", { onSuccess: () => navigate("/") })
                    }
                  >
                    Delete permanently
                  </PrimaryButton>
                </div>
              </div>
            )}
          </div>
        )}
      </div>
    </Panel>
  );
}
