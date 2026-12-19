import { Icon } from "@iconify-icon/react";
import { useNavigate } from "react-router";
import { useLogout } from "../../api/auth";
import { usePasskeySupport } from "../../api/passkeys";
import { useCurrentUser, useHealth } from "../../api/session";
import { useSsoIdentities } from "../../api/sso";
import { EmptyState } from "../../components/ui/EmptyState";
import { GhostButton } from "../../components/ui/GhostButton";
import { Panel } from "../../components/ui/Panel";
import { ApiTokensPanel } from "../account/ApiTokensPanel";
import { SshKeysPanel } from "../account/SshKeysPanel";
import { EmailPanel } from "../account/EmailPanel";
import { PasswordPanel } from "../account/PasswordPanel";
import { PasskeysPanel } from "../account/PasskeysPanel";
import { SecurityEventsPanel } from "../account/SecurityEventsPanel";
import { SessionsPanel } from "../account/SessionsPanel";
import { SsoPanel } from "../account/SsoPanel";
import { TotpPanel } from "../account/TotpPanel";
import { TrustedIpsPanel } from "../account/TrustedIpsPanel";

export function AccountSettings() {
  const me = useCurrentUser();
  const logout = useLogout();
  const navigate = useNavigate();
  const passkeys = usePasskeySupport();
  const health = useHealth();
  const identities = useSsoIdentities();
  const ssoName = health.data?.sso_name ?? null;
  const showSso = ssoName !== null || (identities.data?.length ?? 0) > 0;

  if (me.isPending) return <div className="h-64 animate-shimmer rounded-panel bg-raised" />;
  if (me.isError) {
    return <EmptyState icon="lucide:triangle-alert" title="Could not load your account" description={me.error.message} />;
  }

  const user = me.data;
  const signOut = () => logout.mutate(undefined, { onSettled: () => navigate("/login", { replace: true }) });

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0 space-y-1">
          <h2 className="text-xl font-semibold text-ink-0">Account</h2>
          <p className="truncate text-sm text-ink-3">{user.email ? `${user.username} · ${user.email}` : user.username}</p>
        </div>
        <GhostButton onPress={signOut} isPending={logout.isPending}>
          <Icon icon="lucide:log-out" width={16} height={16} />
          Sign out
        </GhostButton>
      </div>
      <div className="grid grid-cols-1 gap-6 md:grid-cols-2">
        <Panel title="Email address">
          <EmailPanel user={user} />
        </Panel>
        <Panel title="Password">
          <PasswordPanel user={user} />
        </Panel>
        <Panel title="Two-factor authentication">
          <TotpPanel user={user} />
        </Panel>
        <Panel title="Trusted addresses">
          <TrustedIpsPanel />
        </Panel>
        {passkeys.blocker !== "insecure" && (
          <Panel title="Passkeys" className="md:col-span-2">
            <PasskeysPanel blocker={passkeys.blocker} origin={passkeys.origin} />
          </Panel>
        )}
        {showSso && (
          <Panel title="Single sign-on" className="md:col-span-2">
            <SsoPanel providerName={ssoName} />
          </Panel>
        )}
        <Panel title="Signed-in sessions" className="md:col-span-2">
          <SessionsPanel />
        </Panel>
        <Panel title="API tokens" className="md:col-span-2">
          <ApiTokensPanel />
        </Panel>
        <Panel title="SSH keys" className="md:col-span-2">
          <SshKeysPanel />
        </Panel>
        <Panel title="Recent activity" className="md:col-span-2">
          <SecurityEventsPanel />
        </Panel>
      </div>
    </div>
  );
}
