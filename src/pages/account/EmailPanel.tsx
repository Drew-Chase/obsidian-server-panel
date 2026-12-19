import { useState, type FormEvent } from "react";
import type { CurrentUser } from "../../api/types";
import { useUpdateAccount } from "../../api/auth";
import { useHealth } from "../../api/session";
import { Chip } from "../../components/ui/Chip";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { EmailConfirmation } from "./EmailConfirmation";
import { FormField } from "./FormField";
import { errorMessage } from "./errorMessage";
import { Feedback } from "./Feedback";

export function EmailPanel({ user }: { user: CurrentUser }) {
  const update = useUpdateAccount();
  const smtpEnabled = useHealth().data?.smtp_enabled ?? false;
  const [email, setEmail] = useState(user.email ?? "");
  const [password, setPassword] = useState("");
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    setSaved(null);
    update.mutate(
      { email: email.trim(), password },
      {
        onSuccess: (profile) => {
          setPassword("");
          setEmail(profile.email ?? "");
          setSaved(profile.pending_email && profile.pending_email !== profile.email ? null : "Email updated.");
        },
        onError: (err) => setError(errorMessage(err)),
      },
    );
  };

  return (
    <div className="space-y-4">
      {user.email && (
        <div className="flex flex-wrap items-center gap-2 text-sm text-ink-2">
          <span className="truncate">{user.email}</span>
          {user.email_verified ? <Chip tone="green">Confirmed</Chip> : <Chip tone="amber">Not confirmed</Chip>}
        </div>
      )}
      <EmailConfirmation user={user} smtpEnabled={smtpEnabled} />
      <form onSubmit={submit} className="space-y-4">
        <FormField
          label={user.email ? "New email" : "Email"}
          type="email"
          value={email}
          onChange={setEmail}
          autoComplete="email"
          description={
            smtpEnabled
              ? "Leave blank to remove the address. We email a code to a new address, and it replaces the current one once you confirm it."
              : "Leave blank to remove the address. Password resets need a confirmed one."
          }
        />
        <FormField
          label="Current password"
          type="password"
          value={password}
          onChange={setPassword}
          autoComplete="current-password"
          isRequired
        />
        <Feedback error={error} saved={saved} />
        <PrimaryButton type="submit" isPending={update.isPending} isDisabled={!password}>
          Save email
        </PrimaryButton>
      </form>
    </div>
  );
}
