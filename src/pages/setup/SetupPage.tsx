import { useTranslation } from "react-i18next";
import { Chip } from "../../components/ui/Chip";
import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router";
import { useCheckSetupCode, useCompleteSetup, type SetupBody } from "../../api/auth";
import { errorMessage } from "../account/errorMessage";
import { AuthCard } from "../../components/ui/AuthCard";
import { GhostButton } from "../../components/ui/GhostButton";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { browserTimezone } from "../settings/timezones";
import { AdminStep, type AdminDraft } from "./AdminStep";
import { DefaultsStep, type DefaultsDraft } from "./DefaultsStep";
import { EmailStep, emptySmtpDraft, type SmtpDraft } from "./EmailStep";
import { useVisibility } from "../../api/hosting";
import { useHealth } from "../../api/session";
import { isManaged } from "../../components/hosting/visibility";

const STEPS = ["admin", "email", "defaults"] as const;
type Step = (typeof STEPS)[number];

/** The tray icon opens the wizard with the code in the fragment, which browsers never send to a server. */
function codeFromLink(): string {
  return new URLSearchParams(window.location.hash.slice(1)).get("code") ?? "";
}

export function SetupPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const setup = useCompleteSetup();
  const checkCode = useCheckSetupCode();
  const [step, setStep] = useState(0);
  const [admin, setAdmin] = useState<AdminDraft>(() => ({
    setupCode: codeFromLink(),
    username: "",
    email: "",
    password: "",
    confirm: "",
  }));
  const [smtp, setSmtp] = useState<SmtpDraft>(emptySmtpDraft);
  const [defaults, setDefaults] = useState<DefaultsDraft>(() => ({
    timezone: browserTimezone(),
    publicUrl: window.location.origin,
    upnp: false,
    stopTimeout: "30",
  }));
  const [error, setError] = useState<string | null>(null);
  const shown = useVisibility();
  const providedSmtp = isManaged(useHealth().data, "smtp");
  const steps: readonly Step[] = providedSmtp ? STEPS.filter((key) => key !== "email") : STEPS;
  const current = steps[step];
  const last = step === steps.length - 1;

  const stepError = (): string | null => {
    if (current === "admin") {
      if (!admin.setupCode.trim()) return t("setup.errors.code");
      if (!admin.username.trim()) return t("setup.errors.username");
      if (!admin.password) return t("setup.errors.password");
      if (admin.password !== admin.confirm) return t("common.passwordsMismatch");
    }
    if (current === "defaults") {
      const secs = Number(defaults.stopTimeout);
      if (!(Number.isInteger(secs) && secs >= 5 && secs <= 600)) {
        return t("setup.errors.stopTimeout");
      }
    }
    if (current === "email" && smtp.enabled && (!smtp.host.trim() || !smtp.from.trim())) {
      return t("setup.errors.smtp");
    }
    return null;
  };

  const next = async (event: FormEvent) => {
    event.preventDefault();
    const problem = stepError();
    setError(problem);
    if (problem) return;
    if (last) return finish();
    if (current === "admin") {
      try {
        await checkCode.mutateAsync(admin.setupCode);
      } catch (err) {
        setError(errorMessage(err));
        return;
      }
    }
    setStep(step + 1);
  };

  const finish = async () => {
    const body: SetupBody = {
      setup_code: admin.setupCode.trim(),
      username: admin.username.trim(),
      email: admin.email.trim() || undefined,
      password: admin.password,
      timezone: defaults.timezone,
      upnp_default: shown.upnp ? defaults.upnp : undefined,
      stop_timeout_secs: Number(defaults.stopTimeout),
      public_url: shown.publicUrl ? defaults.publicUrl.trim() || undefined : undefined,
      smtp: smtp.enabled && !providedSmtp
        ? {
            host: smtp.host.trim(),
            port: Number(smtp.port) || 587,
            username: smtp.username.trim() || undefined,
            password: smtp.password || undefined,
            from: smtp.from.trim(),
            tls: smtp.tls,
          }
        : undefined,
    };
    try {
      await setup.mutateAsync(body);
      navigate("/", { replace: true });
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  return (
    <AuthCard
      headline={t("setup.headline")}
      subtitle={t("setup.subtitle")}
      footer={
        <span className="font-mono text-[11px] uppercase tracking-widest">
          {t("setup.stepOf", { step: step + 1, total: steps.length })}
        </span>
      }
    >
      <ol className="flex flex-wrap gap-2" aria-label={t("setup.progress")}>
        {steps.map((key, index) => (
          <li key={key}>
            <Chip tone={index === step ? "accent" : index < step ? "green" : "neutral"}>
              {index + 1} {t(`setup.steps.${key}`)}
            </Chip>
          </li>
        ))}
      </ol>

      <form onSubmit={(event) => void next(event)} className="space-y-5">
        {current === "admin" && <AdminStep value={admin} onChange={setAdmin} />}
        {current === "email" && <EmailStep value={smtp} onChange={setSmtp} />}
        {current === "defaults" && (
          <DefaultsStep value={defaults} onChange={setDefaults} showPublicUrl={shown.publicUrl} showUpnp={shown.upnp} />
        )}

        {error && (
          <p role="alert" className="text-sm text-rose">
            {error}
          </p>
        )}

        <div className="flex gap-3">
          {step > 0 && (
            <GhostButton className="h-11" onPress={() => setStep(step - 1)} isDisabled={setup.isPending}>
              {t("common.back")}
            </GhostButton>
          )}
          <PrimaryButton type="submit" className="h-11 flex-1" isPending={setup.isPending || checkCode.isPending}>
            {last ? t("setup.finish") : t("common.continue")}
          </PrimaryButton>
        </div>
      </form>
    </AuthCard>
  );
}
