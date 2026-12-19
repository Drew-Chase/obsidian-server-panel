import { useState, type FormEvent } from "react";
import { useCancelEmailChange, useConfirmEmail, useSendEmailVerification } from "../../api/auth";
import type { CurrentUser } from "../../api/types";
import { GhostButton } from "../../components/ui/GhostButton";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { FormField } from "./FormField";
import { errorMessage } from "./errorMessage";
import { Feedback } from "./Feedback";

export function EmailConfirmation({ user, smtpEnabled }: { user: CurrentUser; smtpEnabled: boolean }) {
  const send = useSendEmailVerification();
  const confirm = useConfirmEmail();
  const cancel = useCancelEmailChange();
  const [code, setCode] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const pending = user.pending_email;

  const run = (action: () => Promise<unknown>, success: string | null) => {
    setError(null);
    setNotice(null);
    action()
      .then(() => setNotice(success))
      .catch((err: unknown) => setError(errorMessage(err)));
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    run(async () => {
      await confirm.mutateAsync(code.trim());
      setCode("");
    }, "Email address confirmed.");
  };

  if (!pending) {
    if (!user.email || user.email_verified) return null;
    return (
      <div className="space-y-3 rounded-control border border-line bg-raised/40 p-3">
        <p className="text-sm text-ink-2">
          {smtpEnabled
            ? "Confirm this address to receive password reset links."
            : "Confirming an address needs SMTP, which is not set up on this panel yet."}
        </p>
        <Feedback error={error} saved={notice} />
        {smtpEnabled && (
          <GhostButton size="sm" isPending={send.isPending} onPress={() => run(() => send.mutateAsync(), null)}>
            Send confirmation code
          </GhostButton>
        )}
      </div>
    );
  }

  return (
    <form onSubmit={submit} className="space-y-3 rounded-control border border-line bg-raised/40 p-3">
      <p className="text-sm text-ink-2">
        Enter the code we emailed to <span className="font-medium text-ink-0">{pending}</span>.
        {pending !== user.email && " Your current address stays in use until you do."}
      </p>
      <FormField
        label="Confirmation code"
        value={code}
        onChange={setCode}
        inputMode="numeric"
        autoComplete="one-time-code"
        maxLength={12}
        isRequired
      />
      <Feedback error={error} saved={notice} />
      <div className="flex flex-wrap gap-2">
        <PrimaryButton type="submit" size="sm" isPending={confirm.isPending} isDisabled={!code.trim()}>
          Confirm
        </PrimaryButton>
        <GhostButton
          size="sm"
          isPending={send.isPending}
          isDisabled={!smtpEnabled}
          onPress={() => run(() => send.mutateAsync(), "A new code is on its way.")}
        >
          Send a new code
        </GhostButton>
        <GhostButton size="sm" isPending={cancel.isPending} onPress={() => run(() => cancel.mutateAsync(), null)}>
          Cancel
        </GhostButton>
      </div>
    </form>
  );
}
