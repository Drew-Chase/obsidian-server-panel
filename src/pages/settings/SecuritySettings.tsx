import { Radio, RadioGroup, cn } from "@heroui/react";
import { useQueryClient } from "@tanstack/react-query";
import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { Link } from "react-router";
import { useSettings, useUpdateSettings, type SettingsView } from "../../api/settings";
import { currentUserKey, useCurrentUser } from "../../api/session";
import type { TwoFactorPolicy } from "../../api/types";
import { Panel } from "../../components/ui/Panel";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { errorMessage } from "../account/errorMessage";
import { Feedback } from "../account/Feedback";

const POLICIES: { value: TwoFactorPolicy; icon: string; label: string; blurb: string }[] = [
  {
    value: "optional",
    icon: "lucide:shield",
    label: "Optional",
    blurb: "Each user decides. Trusted addresses skip the code.",
  },
  {
    value: "required",
    icon: "lucide:shield-check",
    label: "Required for everyone",
    blurb: "Users without an authenticator app must set one up at their next sign-in before they can do anything else.",
  },
  {
    value: "every_login",
    icon: "lucide:shield-alert",
    label: "Required at every sign-in",
    blurb: "Everyone sets up an authenticator app and enters a code every time, even from a trusted address.",
  },
];

export function SecuritySettings() {
  const settings = useSettings();
  if (settings.isPending) return <div className="h-64 animate-shimmer rounded-panel bg-raised" />;
  if (settings.isError) return <p className="text-sm text-rose">{settings.error.message}</p>;
  return <SecurityForm settings={settings.data} />;
}

function SecurityForm({ settings }: { settings: SettingsView }) {
  const update = useUpdateSettings();
  const queryClient = useQueryClient();
  const me = useCurrentUser();
  const [policy, setPolicy] = useState(settings.two_factor_policy);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const locked = settings.two_factor_policy_source === "env";
  const ownTotp = me.data?.totp_enabled === true;
  const changed = policy !== settings.two_factor_policy;

  const save = () => {
    setSaved(false);
    setError(null);
    update.mutate(
      { two_factor_policy: policy },
      {
        onSuccess: () => {
          setSaved(true);
          void queryClient.invalidateQueries({ queryKey: currentUserKey });
        },
        onError: (err) => setError(errorMessage(err)),
      },
    );
  };

  return (
    <Panel title="Two-factor authentication">
      <div className="space-y-5">
        <p className="text-sm text-ink-2">
          {locked
            ? "Set by OBSIDIAN_TWO_FACTOR in the environment or config file, so it is read-only here."
            : "Choose who must use an authenticator app. SFTP then needs an API token for those accounts."}
        </p>
        <RadioGroup
          aria-label="Two-factor requirement"
          value={policy}
          onChange={(next) => {
            setSaved(false);
            setPolicy(next as TwoFactorPolicy);
          }}
          isDisabled={locked}
          className="grid grid-cols-1 gap-2"
        >
          {POLICIES.map((option) => {
            const active = option.value === policy;
            const blocked = option.value !== "optional" && !ownTotp && settings.two_factor_policy !== option.value;
            return (
              <Radio
                key={option.value}
                value={option.value}
                isDisabled={blocked}
                className={cn(
                  "group relative w-full !mt-0 !flex-row !items-center gap-3 cursor-pointer rounded-control border p-3 transition duration-150 data-[disabled=true]:cursor-not-allowed data-[disabled=true]:opacity-60",
                  active ? "border-accent/60 bg-raised" : "border-line bg-input/50 hover:border-line-strong hover:bg-raised",
                )}
              >
                <Radio.Content className="flex min-w-0 flex-1 items-center gap-3">
                  <span
                    className={cn(
                      "grid size-9 shrink-0 place-items-center rounded-[10px] transition-colors",
                      active ? "bg-accent-tint text-accent" : "bg-raised text-ink-2",
                    )}
                  >
                    <Icon icon={option.icon} width={18} height={18} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm font-semibold text-ink-0">{option.label}</span>
                    <span className="block text-xs text-ink-3">{option.blurb}</span>
                  </span>
                </Radio.Content>
                <Radio.Control className="size-4 shrink-0 border-ink-4">
                  <Radio.Indicator />
                </Radio.Control>
              </Radio>
            );
          })}
        </RadioGroup>
        {!ownTotp && !locked && (
          <p className="text-sm text-amber">
            Turn on two-factor for your own account in{" "}
            <Link to="/settings/account" className="text-accent hover:underline">
              Account
            </Link>{" "}
            before you require it for everyone.
          </p>
        )}
        <Feedback error={error} saved={saved ? "Two-factor requirement saved." : null} />
        {!locked && (
          <PrimaryButton onPress={save} isPending={update.isPending} isDisabled={!changed}>
            Save requirement
          </PrimaryButton>
        )}
      </div>
    </Panel>
  );
}
