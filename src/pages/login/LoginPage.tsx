import { Icon } from "@iconify-icon/react";
import { WebAuthnError } from "@simplewebauthn/browser";
import { Link, useLocation, useNavigate, useSearchParams } from "react-router";
import { useEffect, useState, type FormEvent } from "react";
import { Trans, useTranslation } from "react-i18next";
import { useLogin, type LoginBody } from "../../api/auth";
import { ApiError } from "../../api/client";
import { usePasskeySignIn, usePasskeySupport } from "../../api/passkeys";
import { useHealth } from "../../api/session";
import { startSsoSignIn } from "../../api/sso";
import { AuthCard } from "../../components/ui/AuthCard";
import { GhostButton } from "../../components/ui/GhostButton";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { FormField } from "../account/FormField";

type Step = "credentials" | "totp" | "email";

const SSO_ERRORS = new Set([
  "expired",
  "disabled",
  "provider",
  "cancelled",
  "no_account",
  "admin_account",
  "taken",
  "failed",
  "unavailable",
]);

export function LoginPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const from = (location.state as { from?: string } | null)?.from ?? "/";
  const { data: health } = useHealth();
  const login = useLogin();
  const passkey = usePasskeySignIn();
  const passkeys = usePasskeySupport();
  const [step, setStep] = useState<Step>("credentials");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [searchParams] = useSearchParams();
  const [error, setError] = useState<string | null>(() => {
    const code = searchParams.get("sso_error");
    if (!code) return null;
    return t(`login.ssoErrors.${SSO_ERRORS.has(code) ? code : "failed"}`);
  });
  const [redirecting, setRedirecting] = useState(false);
  const ssoName = health?.sso_name ?? null;
  const showPasskey = !passkeys.blocker;

  useEffect(() => {
    const reset = () => setRedirecting(false);
    window.addEventListener("pageshow", reset);
    return () => window.removeEventListener("pageshow", reset);
  }, []);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    const body: LoginBody = { username: username.trim(), password };
    if (step === "totp") body.totp_code = code.trim();
    if (step === "email") body.email_code = code.trim();

    try {
      const result = await login.mutateAsync(body);
      if (result.status === "authenticated") {
        navigate(from, { replace: true });
        return;
      }
      setStep(result.status === "totp_required" ? "totp" : "email");
      setCode("");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : t("auth.unreachable"));
    }
  };

  const signInWithPasskey = async () => {
    setError(null);
    try {
      const result = await passkey.mutateAsync();
      if (result.status === "authenticated") navigate(from, { replace: true });
    } catch (err) {
      if (err instanceof WebAuthnError) {
        setError(err.name === "NotAllowedError" ? t("login.passkeyCancelled") : err.message);
      } else {
        setError(err instanceof ApiError ? err.message : t("auth.unreachable"));
      }
    }
  };

  const signInWithSso = () => {
    setError(null);
    setRedirecting(true);
    startSsoSignIn(from);
  };

  const backToCredentials = () => {
    setStep("credentials");
    setError(null);
  };

  const verifying = step !== "credentials";
  const headline =
    step === "credentials" ? (
      <Trans i18nKey="login.welcome" components={{ accent: <span className="text-accent" /> }} />
    ) : step === "totp" ? (
      t("login.totpTitle")
    ) : (
      t("login.emailTitle")
    );
  const subtitle =
    step === "credentials"
      ? t("login.signInSubtitle")
      : step === "totp"
        ? t("login.totpSubtitle")
        : t("login.emailSubtitle");

  return (
    <AuthCard
      headline={headline}
      subtitle={subtitle}
      footer={
        health?.smtp_enabled && !verifying ? (
          <Link to="/reset-password" className="shrink-0 whitespace-nowrap text-accent hover:underline">
            {t("auth.forgotPassword")}
          </Link>
        ) : null
      }
    >
      <form onSubmit={submit} className="space-y-5">
        {step === "credentials" ? (
          <>
            <FormField
              label={t("login.username")}
              value={username}
              onChange={setUsername}
              autoComplete="username"
              autoFocus
              isRequired
            />
            <FormField
              label={t("login.password")}
              type="password"
              value={password}
              onChange={setPassword}
              autoComplete="current-password"
              isRequired
            />
          </>
        ) : (
          <FormField
            label={step === "totp" ? t("login.authCode") : t("login.emailCode")}
            value={code}
            onChange={setCode}
            autoComplete="one-time-code"
            inputMode={step === "totp" ? "text" : "numeric"}
            placeholder={step === "totp" ? t("login.authCodePlaceholder") : t("login.emailCodePlaceholder")}
            maxLength={step === "totp" ? 16 : 6}
            autoFocus
            isRequired
          />
        )}
        {error && (
          <p role="alert" className="text-sm text-rose">
            {error}
          </p>
        )}
        <div className="flex gap-3">
          {verifying && (
            <GhostButton className="h-11" onPress={backToCredentials} isDisabled={login.isPending}>
              {t("auth.back")}
            </GhostButton>
          )}
          <PrimaryButton type="submit" className="h-11 flex-1" isPending={login.isPending} isDisabled={passkey.isPending || redirecting}>
            {verifying ? t("auth.verify") : t("auth.signIn")}
          </PrimaryButton>
        </div>
        {!verifying && (showPasskey || ssoName) && (
          <>
            <div className="flex items-center gap-3 font-mono text-[11px] text-ink-4 uppercase">
              <span className="h-px flex-1 bg-line" />
              {t("login.or")}
              <span className="h-px flex-1 bg-line" />
            </div>
            {ssoName && (
              <GhostButton
                className="h-11 w-full"
                onPress={signInWithSso}
                isPending={redirecting}
                isDisabled={login.isPending || passkey.isPending}
              >
                <Icon icon="lucide:log-in" width={16} height={16} />
                {t("login.sso", { name: ssoName })}
              </GhostButton>
            )}
            {showPasskey && (
              <GhostButton
                className="h-11 w-full"
                onPress={signInWithPasskey}
                isPending={passkey.isPending}
                isDisabled={login.isPending || redirecting}
              >
                <Icon icon="lucide:key-round" width={16} height={16} />
                {t("login.passkey")}
              </GhostButton>
            )}
          </>
        )}
      </form>
    </AuthCard>
  );
}
