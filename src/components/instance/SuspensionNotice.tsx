import { Icon } from "@iconify-icon/react";
import { format } from "date-fns";
import type { InstanceView } from "../../api/instances";
import { useUnsuspendInstance } from "../../api/provisioning";
import { useCurrentUser } from "../../api/session";
import { GhostButton } from "../ui/GhostButton";

export function SuspensionNotice({ view }: { view: InstanceView }) {
  const me = useCurrentUser();
  const lift = useUnsuspendInstance(view.id);
  const { suspension } = view;
  if (!suspension) return null;

  const isAdmin = me.data?.is_admin === true;
  const subject = suspension.scope === "account" ? "The owner's account is suspended" : "This server is suspended";
  const access = isAdmin ? "" : " You can look at it, but not change it.";

  return (
    <section role="status" className="mx-4 sm:mx-8 mt-6 flex gap-3 rounded-panel border border-rose/40 bg-rose/10 px-4 py-3">
      <Icon icon="lucide:octagon-pause" width={18} height={18} className="mt-0.5 shrink-0 text-rose" />
      <div className="min-w-0 flex-1 space-y-1">
        <p className="font-mono text-[11px] tracking-wider text-rose uppercase">
          Suspended since {format(new Date(suspension.since), "d MMM yyyy")}
        </p>
        <p className="text-sm text-ink-1">
          {subject}, so it can't start. Its files and backups are kept.{access}
        </p>
        {suspension.reason && <p className="text-sm text-ink-2">Reason: {suspension.reason}</p>}
        {isAdmin && suspension.scope === "account" && (
          <p className="text-xs text-ink-3">Lift it under Settings, Users.</p>
        )}
        {lift.error && <p className="text-xs text-rose">{lift.error.message}</p>}
      </div>
      {isAdmin && suspension.scope === "server" && (
        <GhostButton size="sm" className="shrink-0 self-center" isPending={lift.isPending} onPress={() => lift.mutate()}>
          Lift suspension
        </GhostButton>
      )}
    </section>
  );
}
