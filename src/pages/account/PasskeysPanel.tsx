import { Button } from "@heroui/react";
import { formatDistanceToNow } from "date-fns";
import { useState, type FormEvent } from "react";
import {
  passkeyErrorMessage,
  useAddPasskey,
  useDeletePasskey,
  usePasskeys,
  type PasskeyBlocker,
} from "../../api/passkeys";
import { EmptyState } from "../../components/ui/EmptyState";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { Feedback } from "./Feedback";
import { FormField } from "./FormField";

function relative(iso: string | null): string {
  return iso ? formatDistanceToNow(new Date(iso), { addSuffix: true }) : "never";
}

function blockerText(blocker: PasskeyBlocker, origin: string | null): string {
  switch (blocker) {
    case "insecure":
      return "Passkeys need the panel to be opened over HTTPS.";
    case "no-public-url":
      return "Passkeys need the panel's public URL to use HTTPS on a domain name. An administrator can set it in Settings.";
    case "other-origin":
      return `Passkeys belong to ${origin}. Open the panel there to add or use one.`;
    case "unsupported":
      return "This browser does not support passkeys.";
  }
}

export function PasskeysPanel({ blocker, origin }: { blocker: PasskeyBlocker | null; origin: string | null }) {
  const passkeys = usePasskeys();
  const remove = useDeletePasskey();
  const currentRp = origin ? new URL(origin).hostname : null;

  return (
    <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
      {blocker ? <p className="text-sm text-ink-2">{blockerText(blocker, origin)}</p> : <AddPasskey />}
      <div>
        {passkeys.isPending && <div className="h-16 animate-shimmer rounded-control bg-raised" />}
        {passkeys.isError && <p className="text-sm text-rose">{passkeys.error.message}</p>}
        {passkeys.data?.length === 0 && (
          <EmptyState
            icon="lucide:key-round"
            title="No passkeys"
            description="Sign in with your fingerprint, face, screen lock or security key instead of a password and code."
            className="py-10"
          />
        )}
        <ul className="divide-y divide-line">
          {passkeys.data?.map((passkey) => (
            <li key={passkey.id} className="flex items-center justify-between gap-4 py-3">
              <div className="min-w-0 space-y-0.5">
                <p className="truncate text-sm font-medium text-ink-1">{passkey.name}</p>
                <p className="font-mono text-[11px] text-ink-3 uppercase">
                  added {relative(passkey.created_at)} · used {relative(passkey.last_used_at)}
                </p>
                {currentRp && passkey.rp_id !== currentRp && (
                  <p className="text-xs text-amber">Made for {passkey.rp_id}, so it can't sign in at the current address.</p>
                )}
              </div>
              <Button
                size="sm"
                variant="ghost"
                isPending={remove.isPending && remove.variables === passkey.id}
                onPress={() => remove.mutate(passkey.id)}
                className="shrink-0 rounded-control text-rose"
              >
                Remove
              </Button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

function AddPasskey() {
  const add = useAddPasskey();
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    setSaved(null);
    add.mutate(name.trim(), {
      onSuccess: (passkey) => {
        setName("");
        setSaved(`Added ${passkey.name}. You can now sign in with it from the login page.`);
      },
      onError: (err) => setError(passkeyErrorMessage(err)),
    });
  };

  return (
    <form onSubmit={submit} className="space-y-4">
      <p className="text-sm text-ink-2">
        A passkey signs you in without a password or authenticator code. It stays on your device or password manager and
        can't be phished.
      </p>
      <FormField label="Name" value={name} onChange={setName} placeholder="Laptop" description="Optional." maxLength={64} />
      <Feedback error={error} saved={saved} />
      <PrimaryButton type="submit" isPending={add.isPending}>
        Add passkey
      </PrimaryButton>
    </form>
  );
}
