import { useState } from "react";
import type { InstanceView } from "../../../api/instances";
import { useSuspendInstance, useUnsuspendInstance } from "../../../api/provisioning";
import { FormField } from "../FormField";
import { GhostButton } from "../../ui/GhostButton";
import { PrimaryButton } from "../../ui/PrimaryButton";

export function SuspendServer({ view }: { view: InstanceView }) {
  const suspend = useSuspendInstance(view.id);
  const lift = useUnsuspendInstance(view.id);
  const [confirming, setConfirming] = useState(false);
  const [reason, setReason] = useState("");
  const ownSuspension = view.suspension?.scope === "server";
  const error = suspend.error ?? lift.error;

  return (
    <div className="space-y-3 border-t border-line pt-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <p className="text-sm font-medium text-ink-1">{ownSuspension ? "Lift suspension" : "Suspend server"}</p>
          <p className="text-xs text-ink-3">
            {ownSuspension
              ? "Lets the server start again. It stays stopped until someone starts it."
              : "Stops the server and keeps it from starting, running schedules or being reached over SFTP. Its files and backups are kept."}
          </p>
        </div>
        {ownSuspension ? (
          <GhostButton isPending={lift.isPending} onPress={() => lift.mutate()}>
            Lift
          </GhostButton>
        ) : (
          !confirming && (
            <GhostButton onPress={() => setConfirming(true)} className="border-rose/40 text-rose">
              Suspend
            </GhostButton>
          )
        )}
      </div>
      {confirming && !ownSuspension && (
        <div className="space-y-3">
          <FormField label="Reason (shown to the owner and members)" value={reason} onChange={setReason} />
          <div className="flex justify-end gap-2">
            <GhostButton onPress={() => setConfirming(false)}>Cancel</GhostButton>
            <PrimaryButton
              isPending={suspend.isPending}
              onPress={() =>
                suspend.mutate(reason, {
                  onSuccess: () => {
                    setConfirming(false);
                    setReason("");
                  },
                })
              }
            >
              Suspend server
            </PrimaryButton>
          </div>
        </div>
      )}
      {error && <p className="text-sm text-rose">{error.message}</p>}
    </div>
  );
}
