import { format } from "date-fns";
import { useState } from "react";
import type { UserProfile } from "../../api/auth";
import { useSuspendUser, useUnsuspendUser } from "../../api/provisioning";
import { useUsers } from "../../api/users";
import { GhostButton } from "../../components/ui/GhostButton";
import { FormField } from "../account/FormField";
import { errorMessage } from "../account/errorMessage";

export function SuspendAccount({ user: initial }: { user: UserProfile }) {
  const users = useUsers();
  const user = users.data?.find((candidate) => candidate.id === initial.id) ?? initial;
  const suspend = useSuspendUser();
  const lift = useUnsuspendUser();
  const [reason, setReason] = useState(user.suspension_reason ?? "");
  const error = suspend.error ?? lift.error;

  if (user.suspended_at) {
    return (
      <div className="space-y-2 rounded-control border border-rose/40 bg-rose/10 px-3 py-3">
        <p className="text-sm font-medium text-ink-0">Suspended since {format(new Date(user.suspended_at), "d MMM yyyy")}</p>
        {user.suspension_reason && <p className="text-xs text-ink-2">Reason: {user.suspension_reason}</p>}
        <p className="text-xs text-ink-3">Lifting it lets their servers start again. They stay stopped until someone starts them.</p>
        <GhostButton size="sm" isPending={lift.isPending} onPress={() => lift.mutate(user.id)}>
          Lift suspension
        </GhostButton>
        {error && <p className="text-xs text-rose">{errorMessage(error)}</p>}
      </div>
    );
  }

  return (
    <div className="space-y-3 rounded-control border border-line px-3 py-3">
      <FormField
        label="Suspension reason"
        value={reason}
        onChange={setReason}
        autoComplete="off"
        description="Suspending stops their servers and keeps them from starting, running schedules or using SFTP. Nothing is deleted, and they can still sign in to look."
      />
      <GhostButton
        size="sm"
        isPending={suspend.isPending}
        onPress={() => suspend.mutate({ id: user.id, reason })}
        className="border-rose/40 text-rose"
      >
        Suspend account
      </GhostButton>
      {error && <p className="text-xs text-rose">{errorMessage(error)}</p>}
    </div>
  );
}
