import { Button } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { formatDistanceToNow } from "date-fns";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router";
import { useConnectSso, useDisconnectSso, useSsoIdentities } from "../../api/sso";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { errorMessage } from "./errorMessage";
import { Feedback } from "./Feedback";

const KNOWN_ERRORS = ["expired", "disabled", "provider", "cancelled", "taken", "failed", "unavailable"];

function relative(iso: string | null): string {
  return iso ? formatDistanceToNow(new Date(iso), { addSuffix: true }) : "never";
}

function host(issuer: string): string {
  try {
    return new URL(issuer).host;
  } catch {
    return issuer;
  }
}

/** Connected single sign-on accounts. `providerName` is set while single sign-on is on. */
export function SsoPanel({ providerName }: { providerName: string | null }) {
  const { t } = useTranslation();
  const [params] = useSearchParams();
  const identities = useSsoIdentities();
  const connect = useConnectSso();
  const disconnect = useDisconnectSso();
  const [saved, setSaved] = useState<string | null>(() =>
    params.get("sso") === "linked" ? "Single sign-on connected. You can now sign in with it." : null,
  );
  const [error, setError] = useState<string | null>(() => {
    const code = params.get("sso_error");
    if (!code) return null;
    return t(`login.ssoErrors.${KNOWN_ERRORS.includes(code) ? code : "failed"}`);
  });
  const connected = identities.data ?? [];

  const start = () => {
    setSaved(null);
    setError(null);
    connect.mutate(undefined, { onError: (err) => setError(errorMessage(err)) });
  };

  const remove = (id: number) => {
    setSaved(null);
    setError(null);
    disconnect.mutate(id, {
      onSuccess: () => setSaved("Single sign-on disconnected."),
      onError: (err) => setError(errorMessage(err)),
    });
  };

  return (
    <div className="space-y-4">
      <p className="text-sm text-ink-2">
        {providerName
          ? `Sign in with ${providerName} instead of your password. The provider then handles your password and two-factor.`
          : "Single sign-on is turned off, so these connections can't sign in until an administrator sets it up again."}
      </p>
      {identities.isPending && <div className="h-12 animate-shimmer rounded-control bg-raised" />}
      {identities.isError && <p className="text-sm text-rose">{identities.error.message}</p>}
      {connected.length > 0 && (
        <ul className="divide-y divide-line">
          {connected.map((identity) => (
            <li key={identity.id} className="flex items-center justify-between gap-4 py-3">
              <div className="min-w-0 space-y-0.5">
                <p className="truncate text-sm font-medium text-ink-1">{identity.email ?? host(identity.issuer)}</p>
                <p className="truncate font-mono text-[11px] text-ink-3 uppercase">
                  {host(identity.issuer)} · connected {relative(identity.created_at)} · used {relative(identity.last_used_at)}
                </p>
              </div>
              <Button
                size="sm"
                variant="ghost"
                isPending={disconnect.isPending && disconnect.variables === identity.id}
                onPress={() => remove(identity.id)}
                className="shrink-0 rounded-control text-rose"
              >
                Disconnect
              </Button>
            </li>
          ))}
        </ul>
      )}
      <Feedback error={error} saved={saved} />
      {providerName && identities.isSuccess && connected.length === 0 && (
        <PrimaryButton onPress={start} isPending={connect.isPending}>
          <Icon icon="lucide:link" width={16} height={16} />
          Connect {providerName}
        </PrimaryButton>
      )}
    </div>
  );
}
