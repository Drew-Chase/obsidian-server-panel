import { useState, type FormEvent } from "react";
import {
  useOffsiteSettings,
  useRemoveOffsite,
  useSaveOffsite,
  useTestOffsite,
  type OffsiteCheck,
  type OffsiteInput,
  type OffsiteSettingsView,
  type OffsiteView,
} from "../../api/offsite";
import { CheckboxRow } from "../../components/ui/CheckboxRow";
import { GhostButton } from "../../components/ui/GhostButton";
import { Panel } from "../../components/ui/Panel";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { SwitchGroup, SwitchRow } from "../../components/ui/SwitchRow";
import { errorMessage } from "../account/errorMessage";
import { Feedback } from "../account/Feedback";
import { FormField } from "../account/FormField";

const RETENTION = [
  { key: "keep_hourly", label: "Hourly" },
  { key: "keep_daily", label: "Daily" },
  { key: "keep_weekly", label: "Weekly" },
  { key: "keep_monthly", label: "Monthly" },
] as const;

type Draft = Omit<OffsiteInput, "keep_hourly" | "keep_daily" | "keep_weekly" | "keep_monthly" | "bandwidth_mbps" | "endpoint"> & {
  endpoint: string;
  keep_hourly: string;
  keep_daily: string;
  keep_weekly: string;
  keep_monthly: string;
  bandwidth_mbps: string;
};

function toDraft(target: OffsiteView | null): Draft {
  return {
    endpoint: target?.endpoint ?? "",
    region: target?.region ?? "auto",
    bucket: target?.bucket ?? "",
    prefix: target?.prefix ?? "obsidian",
    access_key_id: target?.access_key_id ?? "",
    secret_access_key: "",
    path_style: target?.path_style ?? false,
    passphrase: "",
    keep_hourly: String(target?.keep_hourly ?? 0),
    keep_daily: String(target?.keep_daily ?? 7),
    keep_weekly: String(target?.keep_weekly ?? 4),
    keep_monthly: String(target?.keep_monthly ?? 3),
    bandwidth_mbps: String(target?.bandwidth_mbps ?? 0),
    auto_upload: target?.auto_upload ?? true,
  };
}

const count = (value: string) => Math.max(0, Math.floor(Number(value)) || 0);

function toInput(draft: Draft): OffsiteInput {
  return {
    ...draft,
    endpoint: draft.endpoint.trim() || null,
    keep_hourly: count(draft.keep_hourly),
    keep_daily: count(draft.keep_daily),
    keep_weekly: count(draft.keep_weekly),
    keep_monthly: count(draft.keep_monthly),
    bandwidth_mbps: count(draft.bandwidth_mbps),
  };
}

function describeCheck(check: OffsiteCheck): string {
  const found = check.existing
    ? "It already holds backups that this passphrase opens."
    : "It holds no backups yet; the first copy sets up encryption.";
  return `Connected in ${check.round_trip_ms} ms. ${found}`;
}

export function OffsiteSettings() {
  const settings = useOffsiteSettings();
  if (settings.isPending) return <div className="h-80 animate-shimmer rounded-panel bg-raised" />;
  if (settings.isError) return <p className="text-sm text-rose">{settings.error.message}</p>;
  return <OffsiteForm view={settings.data} />;
}

function OffsiteForm({ view }: { view: OffsiteSettingsView }) {
  const locked = view.source === "config";
  const save = useSaveOffsite();
  const remove = useRemoveOffsite();
  const test = useTestOffsite();
  const [draft, setDraft] = useState(() => toDraft(view.target));
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const busy = save.isPending || remove.isPending || test.isPending;
  const set = <K extends keyof Draft>(key: K) => (value: Draft[K]) => setDraft((current) => ({ ...current, [key]: value }));

  const report = (err: unknown) => {
    setNotice(null);
    setError(errorMessage(err));
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    save.mutate(toInput(draft), {
      onSuccess: (saved) => {
        setDraft(toDraft(saved.target));
        setNotice("Off-site storage saved. Use Test connection to check it now.");
      },
      onError: report,
    });
  };

  const runTest = () => {
    setError(null);
    test.mutate(locked ? undefined : toInput(draft), {
      onSuccess: (check) => setNotice(describeCheck(check)),
      onError: report,
    });
  };

  const removeTarget = () => {
    setError(null);
    remove.mutate(undefined, {
      onSuccess: () => {
        setDraft(toDraft(null));
        setNotice("Off-site storage removed. Copies already in the bucket were left there.");
      },
      onError: report,
    });
  };

  return (
    <Panel title="Off-site backups">
      <form onSubmit={submit} className="space-y-6">
        <p className="text-sm text-ink-2">
          Copies backups to S3-compatible storage such as AWS S3, Cloudflare R2, Backblaze B2, Wasabi or MinIO, so a
          failed disk does not take them with it. Everything is encrypted on this machine before it leaves.
        </p>
        {locked && (
          <p className="rounded-control border border-amber/40 bg-amber/10 px-3 py-2 text-sm text-amber">
            Set by OBSIDIAN_S3_* environment variables or the config file, so it is read-only here.
          </p>
        )}
        <TargetStatus view={view} />
        <div className="grid grid-cols-1 gap-5 sm:grid-cols-2">
          <FormField
            label="Endpoint"
            value={draft.endpoint}
            onChange={set("endpoint")}
            isDisabled={locked}
            placeholder="https://<account>.r2.cloudflarestorage.com"
            description="Leave blank for AWS S3."
            autoComplete="off"
          />
          <FormField label="Region" value={draft.region} onChange={set("region")} isDisabled={locked} description="auto for Cloudflare R2." />
          <FormField label="Bucket" value={draft.bucket} onChange={set("bucket")} isDisabled={locked} isRequired autoComplete="off" />
          <FormField label="Folder in the bucket" value={draft.prefix} onChange={set("prefix")} isDisabled={locked} autoComplete="off" />
          <FormField
            label="Access key ID"
            value={draft.access_key_id}
            onChange={set("access_key_id")}
            isDisabled={locked}
            isRequired
            autoComplete="off"
          />
          <FormField
            label="Secret access key"
            type="password"
            value={draft.secret_access_key}
            onChange={set("secret_access_key")}
            isDisabled={locked}
            autoComplete="new-password"
            placeholder={view.target?.secret_set ? "Stored; leave blank to keep" : undefined}
          />
        </div>
        <CheckboxRow isSelected={draft.path_style} onChange={set("path_style")} isDisabled={locked}>
          Path-style addressing (MinIO and most self-hosted servers need it)
        </CheckboxRow>
        <FormField
          label="Encryption passphrase"
          type="password"
          value={draft.passphrase}
          onChange={set("passphrase")}
          isDisabled={locked}
          autoComplete="new-password"
          placeholder={view.target?.passphrase_set ? "Stored; leave blank to keep" : "At least 12 characters"}
          description="Write it down somewhere safe. Without it, nobody can restore the off-site backups, not even a reinstalled panel."
        />
        <div className="space-y-2">
          <p className="text-sm font-medium text-ink-2">Keep off-site</p>
          <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
            {RETENTION.map(({ key, label }) => (
              <FormField key={key} label={label} inputMode="numeric" value={draft[key]} onChange={set(key)} isDisabled={locked} />
            ))}
          </div>
          <p className="text-xs text-ink-3">
            The newest copy per hour, day, week and month, across all of a server's backups. All zero keeps every copy.
            Locked backups are always kept.
          </p>
        </div>
        <FormField
          label="Bandwidth limit (Mbit/s)"
          inputMode="numeric"
          value={draft.bandwidth_mbps}
          onChange={set("bandwidth_mbps")}
          isDisabled={locked}
          description="Caps uploads and downloads together. 0 means no limit."
        />
        <SwitchGroup>
          <SwitchRow
            label="Copy new backups automatically"
            description="Manual and scheduled backups are copied off-site as soon as they finish. Admins are told when a copy fails."
            isSelected={draft.auto_upload}
            onChange={set("auto_upload")}
            isDisabled={locked}
          />
        </SwitchGroup>
        <Feedback error={error} saved={notice} />
        <div className="flex flex-wrap items-center gap-3">
          {!locked && (
            <PrimaryButton type="submit" isPending={save.isPending} isDisabled={busy}>
              Save off-site storage
            </PrimaryButton>
          )}
          <GhostButton onPress={runTest} isDisabled={busy || (locked && !view.target)} isPending={test.isPending}>
            Test connection
          </GhostButton>
          {view.source === "panel" && (
            <GhostButton onPress={removeTarget} isDisabled={busy} isPending={remove.isPending} className="text-rose">
              Remove
            </GhostButton>
          )}
        </div>
      </form>
    </Panel>
  );
}

function TargetStatus({ view }: { view: OffsiteSettingsView }) {
  if (!view.target) return null;
  const { state } = view;
  if (state.error) return <p className="font-mono text-xs text-rose">NOT AVAILABLE · {state.error}</p>;
  if (state.connected) return <p className="font-mono text-xs text-green">CONNECTED</p>;
  return <p className="font-mono text-xs text-ink-3">NOT USED SINCE THE PANEL STARTED</p>;
}
