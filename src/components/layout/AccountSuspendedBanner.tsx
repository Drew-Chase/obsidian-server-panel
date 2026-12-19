import { Icon } from "@iconify-icon/react";
import { useCurrentUser } from "../../api/session";

export function AccountSuspendedBanner() {
  const me = useCurrentUser();
  if (!me.data?.suspended_at) return null;

  return (
    <div role="status" className="flex items-start gap-3 border-b border-rose/40 bg-rose/10 px-4 py-3 sm:px-8">
      <Icon icon="lucide:octagon-pause" width={18} height={18} className="mt-0.5 shrink-0 text-rose" />
      <p className="text-sm text-ink-1">
        Your account is suspended. Your servers are stopped and can't start, but nothing has been deleted.
        {me.data.suspension_reason && <span className="text-ink-2"> Reason: {me.data.suspension_reason}</span>}
      </p>
    </div>
  );
}
