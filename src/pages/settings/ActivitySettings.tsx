import { useState, type FormEvent } from "react";
import { useSettings, useUpdateSettings, type SettingsUpdateInput, type SettingsView } from "../../api/settings";
import { ActivityLog } from "../../components/activitylog/ActivityLog";
import { Panel } from "../../components/ui/Panel";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { Feedback } from "../account/Feedback";
import { FormField } from "../account/FormField";
import { errorMessage } from "../account/errorMessage";

const MIN_DAYS = 1;
const MAX_DAYS = 3650;

export function ActivitySettings() {
  const settings = useSettings();

  return (
    <div className="space-y-6">
      <Panel title="Server activity">
        <ActivityLog scope={{ kind: "panel" }} />
      </Panel>
      {settings.isPending && <div className="h-40 animate-shimmer rounded-panel bg-raised" />}
      {settings.isError && <p className="text-sm text-rose">{settings.error.message}</p>}
      {settings.data && <RetentionForm settings={settings.data} />}
    </div>
  );
}

type Source = "env" | "panel" | null;

interface RetentionField {
  key: "activity" | "security" | "notifications" | "runs";
  label: string;
  hint: string;
  days: number;
  source: Source;
}

function fieldsOf(settings: SettingsView): RetentionField[] {
  const { retention } = settings;
  return [
    {
      key: "activity",
      label: "Server activity (days)",
      hint: "Who did what on each server.",
      days: settings.activity_retention_days,
      source: settings.activity_retention_source,
    },
    {
      key: "security",
      label: "Security events (days)",
      hint: "Sign-ins, new addresses and two-factor changes.",
      days: retention.security_events_days,
      source: retention.security_events_source,
    },
    {
      key: "notifications",
      label: "Read notifications (days)",
      hint: "Unread notifications are kept for at least a year.",
      days: retention.notifications_days,
      source: retention.notifications_source,
    },
    {
      key: "runs",
      label: "Schedule run history (days)",
      hint: "A schedule's 20 newest runs are always kept.",
      days: retention.schedule_runs_days,
      source: retention.schedule_runs_source,
    },
  ];
}

function RetentionForm({ settings }: { settings: SettingsView }) {
  const update = useUpdateSettings();
  const fields = fieldsOf(settings);
  const [values, setValues] = useState(() => Object.fromEntries(fields.map((field) => [field.key, String(field.days)])));
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const editable = fields.filter((field) => field.source !== "env");

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setSaved(false);
    setError(null);
    const parsed = Object.fromEntries(editable.map((field) => [field.key, Number(values[field.key])]));
    if (!Object.values(parsed).every((value) => Number.isInteger(value) && value >= MIN_DAYS && value <= MAX_DAYS)) {
      setError(`Keep each record type for a whole number of days between ${MIN_DAYS} and ${MAX_DAYS}.`);
      return;
    }
    const body: SettingsUpdateInput = {
      retention: {
        ...(parsed.security !== undefined && { security_events_days: parsed.security }),
        ...(parsed.notifications !== undefined && { notifications_days: parsed.notifications }),
        ...(parsed.runs !== undefined && { schedule_runs_days: parsed.runs }),
      },
      ...(parsed.activity !== undefined && { activity_retention_days: parsed.activity }),
    };
    update.mutate(body, { onSuccess: () => setSaved(true), onError: (err) => setError(errorMessage(err)) });
  };

  return (
    <Panel title="Data retention">
      <form onSubmit={submit} className="space-y-6">
        <p className="text-sm text-ink-3">
          The panel keeps its database in memory, so old records are removed every hour. Expired sessions, tokens,
          invites and one-time codes are cleared automatically.
        </p>
        {fields.map((field) => (
          <FormField
            key={field.key}
            label={field.label}
            inputMode="numeric"
            value={values[field.key]}
            onChange={(value) => setValues((current) => ({ ...current, [field.key]: value }))}
            isDisabled={field.source === "env"}
            description={
              field.source === "env"
                ? "Set by the environment or config file, so it is read-only here."
                : `${field.hint} ${MIN_DAYS} to ${MAX_DAYS}.`
            }
          />
        ))}
        <Feedback error={error} saved={saved ? "Retention saved." : null} />
        {editable.length > 0 && (
          <PrimaryButton type="submit" isPending={update.isPending}>
            Save retention
          </PrimaryButton>
        )}
      </form>
    </Panel>
  );
}
