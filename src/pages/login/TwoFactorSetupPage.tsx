import { useQueryClient } from "@tanstack/react-query";
import { QRCodeSVG } from "qrcode.react";
import { useState, type FormEvent } from "react";
import { Trans, useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { useLogout, useTotpConfirm, useTotpSetup, type TotpSetup } from "../../api/auth";
import { currentUserKey } from "../../api/session";
import { AuthCard } from "../../components/ui/AuthCard";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { CopyButton } from "../../components/ui/CopyButton";
import { errorMessage } from "../account/errorMessage";
import { FormField } from "../account/FormField";

/** Shown instead of the panel while an administrator requires two-factor and this account has not set it up. */
export function TwoFactorSetupPage() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const logout = useLogout();
  const start = useTotpSetup();
  const confirm = useTotpConfirm(false);
  const [setup, setSetup] = useState<TotpSetup | null>(null);
  const [codes, setCodes] = useState<string[] | null>(null);
  const [code, setCode] = useState("");
  const [error, setError] = useState<string | null>(null);

  const begin = () => {
    setError(null);
    start.mutate(undefined, { onSuccess: setSetup, onError: (err) => setError(errorMessage(err)) });
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    confirm.mutate(code.trim(), {
      onSuccess: (result) => setCodes(result.recovery_codes),
      onError: (err) => setError(errorMessage(err)),
    });
  };

  const finish = () => void queryClient.invalidateQueries({ queryKey: currentUserKey });
  const signOut = () => logout.mutate(undefined, { onSettled: () => navigate("/login", { replace: true }) });

  return (
    <AuthCard
      headline={<Trans i18nKey="twoFactorSetup.headline" components={{ accent: <span className="text-accent" /> }} />}
      subtitle={codes ? t("twoFactorSetup.codesBody") : t("twoFactorSetup.subtitle")}
      footer={
        <button type="button" onClick={signOut} className="text-accent hover:underline">
          {t("twoFactorSetup.signOut")}
        </button>
      }
    >
      {codes ? (
        <div className="space-y-4">
          <p className="text-sm font-semibold text-ink-0">{t("twoFactorSetup.codesTitle")}</p>
          <ul className="grid grid-cols-2 gap-2 font-mono text-sm text-ink-1">
            {codes.map((recovery) => (
              <li key={recovery} className="rounded-control bg-input px-3 py-2">
                {recovery}
              </li>
            ))}
          </ul>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <CopyButton value={codes.join("\n")} label={t("twoFactorSetup.copyAll")} />
            <PrimaryButton onPress={finish}>{t("twoFactorSetup.done")}</PrimaryButton>
          </div>
        </div>
      ) : setup ? (
        <form onSubmit={submit} className="space-y-5">
          <p className="text-sm text-ink-2">{t("twoFactorSetup.scan")}</p>
          <div className="flex flex-col items-center gap-3">
            <div className="rounded-control bg-white p-3">
              <QRCodeSVG value={setup.otpauth_url} size={168} />
            </div>
            <code className="block w-full break-all rounded-control bg-input px-3 py-2 text-center font-mono text-xs text-ink-1">
              {setup.secret}
            </code>
          </div>
          <FormField
            label={t("twoFactorSetup.code")}
            value={code}
            onChange={setCode}
            inputMode="numeric"
            autoComplete="one-time-code"
            maxLength={6}
            autoFocus
            isRequired
          />
          {error && (
            <p role="alert" className="text-sm text-rose">
              {error}
            </p>
          )}
          <PrimaryButton type="submit" className="h-11 w-full" isPending={confirm.isPending} isDisabled={code.trim().length < 6}>
            {t("twoFactorSetup.confirm")}
          </PrimaryButton>
        </form>
      ) : (
        <div className="space-y-4">
          {error && (
            <p role="alert" className="text-sm text-rose">
              {error}
            </p>
          )}
          <PrimaryButton className="h-11 w-full" onPress={begin} isPending={start.isPending}>
            {t("twoFactorSetup.start")}
          </PrimaryButton>
        </div>
      )}
    </AuthCard>
  );
}
