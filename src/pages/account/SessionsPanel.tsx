import { Button } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import Bowser from "bowser";
import { formatDistanceToNow } from "date-fns";
import { useState } from "react";
import { useRevokeOtherSessions, useRevokeSession, useSessions, type SessionInfo } from "../../api/auth";
import { Chip } from "../../components/ui/Chip";
import { GhostButton } from "../../components/ui/GhostButton";
import { errorMessage } from "./errorMessage";
import { Feedback } from "./Feedback";

function describe(userAgent: string | null): { label: string; icon: string } {
  if (!userAgent) return { label: "Unknown device", icon: "lucide:monitor" };
  const { browser, os, platform } = Bowser.parse(userAgent);
  const parts = [browser.name, os.name].filter(Boolean);
  const icon = platform.type === "mobile" || platform.type === "tablet" ? "lucide:smartphone" : "lucide:monitor";
  return { label: parts.length > 0 ? parts.join(" on ") : userAgent, icon };
}

export function SessionsPanel() {
  const sessions = useSessions();
  const revokeOthers = useRevokeOtherSessions();
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (sessions.isPending) return <div className="h-16 animate-shimmer rounded-control bg-raised" />;
  if (sessions.isError) return <p className="text-sm text-rose">{sessions.error.message}</p>;

  const others = sessions.data.filter((session) => !session.current).length;
  const signOutOthers = () => {
    setMessage(null);
    setError(null);
    revokeOthers.mutate(undefined, {
      onSuccess: ({ signed_out }) => setMessage(`Signed out ${signed_out} other ${signed_out === 1 ? "session" : "sessions"}.`),
      onError: (err) => setError(errorMessage(err)),
    });
  };

  return (
    <div className="space-y-4">
      <ul className="divide-y divide-line">
        {sessions.data.map((session) => (
          <SessionRow key={session.id} session={session} onError={setError} />
        ))}
      </ul>
      <Feedback error={error} saved={message} />
      {others > 0 && (
        <GhostButton onPress={signOutOthers} isPending={revokeOthers.isPending}>
          <Icon icon="lucide:log-out" width={16} height={16} />
          Sign out everywhere else
        </GhostButton>
      )}
    </div>
  );
}

function SessionRow({ session, onError }: { session: SessionInfo; onError: (message: string) => void }) {
  const revoke = useRevokeSession();
  const { label, icon } = describe(session.user_agent);
  const lastSeen = formatDistanceToNow(new Date(session.last_seen_at), { addSuffix: true });
  const signedIn = formatDistanceToNow(new Date(session.created_at), { addSuffix: true });

  return (
    <li className="flex items-center justify-between gap-4 py-3">
      <div className="flex min-w-0 items-center gap-3">
        <Icon icon={icon} width={18} height={18} className="shrink-0 text-ink-3" />
        <div className="min-w-0 space-y-0.5">
          <p className="flex flex-wrap items-center gap-2 text-sm text-ink-1">
            <span className="truncate" title={session.user_agent ?? undefined}>
              {label}
            </span>
            {session.current && <Chip tone="green">This device</Chip>}
          </p>
          <p className="truncate text-xs text-ink-3">
            <span className="font-mono">{session.ip ?? "unknown address"}</span> · signed in {signedIn}
            {!session.current && ` · active ${lastSeen}`}
          </p>
        </div>
      </div>
      {!session.current && (
        <Button
          size="sm"
          variant="ghost"
          isPending={revoke.isPending}
          onPress={() => revoke.mutate(session.id, { onError: (err) => onError(errorMessage(err)) })}
          className="shrink-0 rounded-control text-rose"
        >
          Sign out
        </Button>
      )}
    </li>
  );
}
