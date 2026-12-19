import { useState, type FormEvent } from "react";
import { Link } from "react-router";
import {
  useRemoveSso,
  useSaveSso,
  useSsoSettings,
  useTestSso,
  type AccountCreation,
  type AccountMatching,
  type OidcInput,
  type SsoSettingsView,
} from "../../api/sso";
import { OptionSelect, type SelectOption } from "../../components/runtime/OptionSelect";
import { CheckboxRow } from "../../components/ui/CheckboxRow";
import { CopyButton } from "../../components/ui/CopyButton";
import { GhostButton } from "../../components/ui/GhostButton";
import { Panel } from "../../components/ui/Panel";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { errorMessage } from "../account/errorMessage";
import { Feedback } from "../account/Feedback";
import { FormField } from "../account/FormField";

const CREATION_OPTIONS: SelectOption[] = [
  { id: "existing_only", label: "Only people who already have an account" },
  { id: "automatic", label: "Create an account for anyone the provider lets in" },
];

const MATCHING_OPTIONS: SelectOption[] = [
  { id: "email", label: "Verified email address" },
  { id: "username", label: "Username" },
  { id: "external_id", label: "Provisioning external ID" },
  { id: "none", label: "Don't match; users connect it in Account" },
];

const MATCHING_HINTS: Record<AccountMatching, string> = {
  email: "The address the provider marks as verified must equal the account's email.",
  username: "The provider's preferred_username must equal the panel username. Only use this when users can't choose their own name at the provider.",
  external_id: "The provider's subject must equal the external ID your billing system gave the account through the provisioning API.",
  none: "Each user signs in with their password once and connects the provider under Account.",
};

export function SsoSettings() {
  const settings = useSsoSettings();
  if (settings.isPending) return <div className="h-96 animate-shimmer rounded-panel bg-raised" />;
  if (settings.isError) return <p className="text-sm text-rose">{settings.error.message}</p>;
  return <SsoForm settings={settings.data} />;
}

function SsoForm({ settings }: { settings: SsoSettingsView }) {
  const stored = settings.provider;
  const locked = settings.source === "config";
  const save = useSaveSso();
  const remove = useRemoveSso();
  const test = useTestSso();
  const [enabled, setEnabled] = useState(stored?.enabled ?? true);
  const [name, setName] = useState(stored?.name ?? "");
  const [issuer, setIssuer] = useState(stored?.issuer ?? "");
  const [clientId, setClientId] = useState(stored?.client_id ?? "");
  const [clientSecret, setClientSecret] = useState("");
  const [scopes, setScopes] = useState(stored?.scopes ?? "email profile");
  const [creation, setCreation] = useState<AccountCreation>(stored?.account_creation ?? "existing_only");
  const [matching, setMatching] = useState<AccountMatching>(stored?.matching ?? "email");
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(settings.error);
  const busy = save.isPending || remove.isPending || test.isPending;

  const input = (): OidcInput => ({
    enabled,
    name: name.trim(),
    issuer: issuer.trim(),
    client_id: clientId.trim(),
    client_secret: clientSecret || undefined,
    scopes: scopes.trim(),
    account_creation: creation,
    matching,
  });

  const report = (err: unknown) => {
    setNotice(null);
    setError(errorMessage(err));
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!issuer.trim() || !clientId.trim()) {
      setError("Enter the issuer URL and the client ID.");
      return;
    }
    setError(null);
    save.mutate(input(), {
      onSuccess: () => {
        setClientSecret("");
        setNotice(enabled ? "Single sign-on saved. The sign-in page now offers it." : "Single sign-on saved and turned off.");
      },
      onError: report,
    });
  };

  const check = () => {
    setError(null);
    test.mutate(locked || !issuer.trim() ? undefined : input(), {
      onSuccess: (result) => setNotice(`Reached ${result.issuer}. Its sign-in page is ${result.authorization_endpoint}.`),
      onError: report,
    });
  };

  const removeProvider = () => {
    setError(null);
    remove.mutate(undefined, {
      onSuccess: () => setNotice("Single sign-on removed. Connected accounts stay connected in case you set it up again."),
      onError: report,
    });
  };

  return (
    <Panel title="Single sign-on (OpenID Connect)">
      <form onSubmit={submit} className="space-y-6">
        <p className="text-sm text-ink-2">
          Let people sign in with an OpenID Connect provider such as Authentik, Keycloak, Zitadel, Okta, Microsoft Entra ID
          or Google, or the account system of your billing panel. The provider handles their password and two-factor.
        </p>
        {locked && (
          <p className="rounded-control border border-amber/40 bg-amber/10 px-3 py-2 text-sm text-amber">
            Single sign-on is set by OBSIDIAN_OIDC_* or the config file, so it is read-only here.
          </p>
        )}
        <div className="space-y-2">
          <p className="text-sm font-medium text-ink-2">Redirect URI to register with the provider</p>
          {settings.callback_url ? (
            <div className="flex flex-wrap items-center gap-3">
              <code className="min-w-0 break-all rounded-control bg-input px-3 py-2 font-mono text-xs text-ink-1">
                {settings.callback_url}
              </code>
              <CopyButton value={settings.callback_url} />
            </div>
          ) : (
            <p className="text-sm text-amber">
              Single sign-on needs the panel's public URL. Set it under{" "}
              <Link to="/settings/general" className="text-accent hover:underline">
                General
              </Link>{" "}
              first.
            </p>
          )}
        </div>
        <CheckboxRow isSelected={enabled} onChange={setEnabled} isDisabled={locked}>
          Offer single sign-on on the sign-in page
        </CheckboxRow>
        <div className="grid grid-cols-1 gap-5 sm:grid-cols-2">
          <FormField
            label="Button name"
            value={name}
            onChange={setName}
            isDisabled={locked}
            placeholder="Single sign-on"
            description="Shown as “Sign in with …”."
            maxLength={40}
          />
          <FormField
            label="Issuer URL"
            value={issuer}
            onChange={setIssuer}
            isDisabled={locked}
            autoComplete="off"
            placeholder="https://id.example.com/realms/panel"
            isRequired
          />
          <FormField label="Client ID" value={clientId} onChange={setClientId} isDisabled={locked} autoComplete="off" isRequired />
          <FormField
            label="Client secret"
            type="password"
            value={clientSecret}
            onChange={setClientSecret}
            isDisabled={locked}
            autoComplete="new-password"
            placeholder={stored?.client_secret_set ? "Stored; leave blank to keep" : "None for a public client"}
          />
          <FormField
            label="Scopes"
            value={scopes}
            onChange={setScopes}
            isDisabled={locked}
            autoComplete="off"
            description="Besides openid. Separate with spaces."
          />
        </div>
        {issuer.trim().startsWith("http://") && (
          <p className="text-sm text-amber">The issuer uses plain HTTP, so sign-in codes and tokens travel unencrypted.</p>
        )}
        <div className="grid grid-cols-1 gap-5 sm:grid-cols-2">
          <div className="space-y-1">
            <OptionSelect
              label="Who can sign in"
              options={CREATION_OPTIONS}
              value={creation}
              isDisabled={locked}
              onChange={(next) => next && setCreation(next as AccountCreation)}
            />
            <p className="text-xs text-ink-4">
              {creation === "automatic"
                ? "New accounts get no password, the default server limit and no administrator rights."
                : "Sign-ins without a matching or connected account are refused."}
            </p>
          </div>
          <div className="space-y-1">
            <OptionSelect
              label="Match existing accounts by"
              options={MATCHING_OPTIONS}
              value={matching}
              isDisabled={locked}
              onChange={(next) => next && setMatching(next as AccountMatching)}
            />
            <p className="text-xs text-ink-4">{MATCHING_HINTS[matching]} Administrators always connect it in Account.</p>
          </div>
        </div>
        <Feedback error={error} saved={notice} />
        <div className="flex flex-wrap items-center gap-3">
          {!locked && (
            <PrimaryButton type="submit" isPending={save.isPending} isDisabled={busy}>
              Save single sign-on
            </PrimaryButton>
          )}
          <GhostButton onPress={check} isDisabled={busy || (!stored && !issuer.trim())} isPending={test.isPending}>
            Test provider
          </GhostButton>
          {settings.source === "panel" && (
            <GhostButton onPress={removeProvider} isDisabled={busy} isPending={remove.isPending} className="text-rose">
              Remove
            </GhostButton>
          )}
        </div>
      </form>
    </Panel>
  );
}
