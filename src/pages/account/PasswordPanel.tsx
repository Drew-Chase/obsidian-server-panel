import { useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useChangePassword } from "../../api/auth";
import { currentUserKey } from "../../api/session";
import type { CurrentUser } from "../../api/types";
import { CheckboxRow } from "../../components/ui/CheckboxRow";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { FormField } from "./FormField";
import { errorMessage } from "./errorMessage";
import { Feedback } from "./Feedback";

export function PasswordPanel({ user }: { user: CurrentUser }) {
  const change = useChangePassword();
  const queryClient = useQueryClient();
  const firstPassword = !user.has_password;
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [confirm, setConfirm] = useState("");
  const [keepTokens, setKeepTokens] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setSaved(null);
    if (next !== confirm) {
      setError("The new passwords do not match.");
      return;
    }
    setError(null);
    change.mutate(
      { current_password: current, new_password: next, keep_api_tokens: keepTokens },
      {
        onSuccess: () => {
          setCurrent("");
          setNext("");
          setConfirm("");
          setSaved(
            firstPassword
              ? "Password set. You can now sign in with it too."
              : "Password changed. Other sessions and trusted addresses were removed.",
          );
          if (firstPassword) void queryClient.invalidateQueries({ queryKey: currentUserKey });
        },
        onError: (err) => setError(errorMessage(err)),
      },
    );
  };

  return (
    <form onSubmit={submit} className="space-y-4">
      {firstPassword ? (
        <p className="text-sm text-ink-2">
          This account was created by single sign-on and has no password yet. Set one to sign in without the provider, use
          SFTP or change your email address.
        </p>
      ) : (
        <FormField
          label="Current password"
          type="password"
          value={current}
          onChange={setCurrent}
          autoComplete="current-password"
          isRequired
        />
      )}
      <FormField label="New password" type="password" value={next} onChange={setNext} autoComplete="new-password" isRequired />
      <FormField
        label="Confirm new password"
        type="password"
        value={confirm}
        onChange={setConfirm}
        autoComplete="new-password"
        isRequired
      />
      {!firstPassword && (
        <CheckboxRow isSelected={keepTokens} onChange={setKeepTokens}>
          Keep my API tokens, SSH keys, passkeys and single sign-on connections
          <span className="block text-xs text-ink-3">
            Leave this off if someone else may know your password. Tools then need a new token, and SSH keys, passkeys and
            single sign-on must be added again.
          </span>
        </CheckboxRow>
      )}
      <Feedback error={error} saved={saved} />
      <PrimaryButton
        type="submit"
        isPending={change.isPending}
        isDisabled={(!firstPassword && !current) || !next || !confirm}
      >
        {firstPassword ? "Set password" : "Change password"}
      </PrimaryButton>
    </form>
  );
}
