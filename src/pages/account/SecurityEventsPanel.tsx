import { formatDistanceToNow } from "date-fns";
import { useSecurityEvents } from "../../api/auth";
import { EmptyState } from "../../components/ui/EmptyState";

const LABELS: Record<string, string> = {
  login_success: "Signed in",
  login_failed: "Failed sign-in",
  new_ip_login: "Signed in from a new address",
  email_code: "Email sign-in code sent",
  totp: "Two-factor code used",
  totp_enabled: "Two-factor turned on",
  totp_disabled: "Two-factor turned off",
  password_changed: "Password changed",
  password_reset: "Password reset by email",
  password_reset_by_admin: "Password replaced by an administrator",
  password_reset_by_cli: "Password replaced from the command line",
  password_replaced: "Replaced another user's password",
  sftp_login: "Signed in over SFTP",
  sftp_login_failed: "Failed SFTP sign-in",
  sftp_login_blocked: "SFTP sign-in refused",
  api_token_created: "API token created",
  api_token_revoked: "API token revoked",
  ssh_key_added: "SSH key added",
  ssh_key_removed: "SSH key removed",
  passkey_added: "Passkey added",
  passkey_removed: "Passkey removed",
  sso_linked: "Single sign-on connected",
  sso_unlinked: "Single sign-on disconnected",
  account_created_by_sso: "Account created by single sign-on",
  password_set: "Password set",
  trusted_ip_revoked: "Trusted address removed",
  session_revoked: "Signed out a session",
  sessions_revoked: "Signed out every other session",
  totp_every_login_on: "Two-factor asked at every sign-in",
  totp_every_login_off: "Two-factor skipped on trusted addresses",
  two_factor_policy_changed: "Changed who must use two-factor",
  invite_accepted: "Account created from invite",
  invite_created: "Invite created",
  invite_revoked: "Invite revoked",
  user_created: "Account created",
  user_updated: "Account updated",
  user_deleted: "Account deleted",
  instance_transferred: "Transferred a server",
};

export function SecurityEventsPanel() {
  const events = useSecurityEvents();

  if (events.isPending) return <div className="h-16 animate-shimmer rounded-control bg-raised" />;
  if (events.isError) return <p className="text-sm text-rose">{events.error.message}</p>;
  if (events.data.length === 0) {
    return <EmptyState icon="lucide:history" title="No activity yet" description="Sign-ins and security changes appear here." className="py-10" />;
  }

  return (
    <ul className="max-h-96 divide-y divide-line overflow-y-auto">
      {events.data.map((event) => (
        <li key={event.id} className="flex items-center justify-between gap-4 py-3">
          <div className="min-w-0 space-y-0.5">
            <p className="text-sm text-ink-1">{LABELS[event.kind] ?? event.kind.replace(/_/g, " ")}</p>
            {event.details && <p className="truncate text-xs text-ink-3">{event.details}</p>}
          </div>
          <p className="shrink-0 text-right font-mono text-[11px] text-ink-3 uppercase">
            {event.ip && <span className="block">{event.ip}</span>}
            {formatDistanceToNow(new Date(event.created_at), { addSuffix: true })}
          </p>
        </li>
      ))}
    </ul>
  );
}
