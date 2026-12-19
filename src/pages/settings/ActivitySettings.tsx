import { useState, type FormEvent } from "react";
import { useSettings, useUpdateSettings, type SettingsView } from "../../api/settings";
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

function RetentionForm({ settings }: { settings: SettingsView }) {
  const update = useUpdateSettings();
  const [days, setDays] = useState(String(settings.activity_retention_days));
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const locked = settings.activity_retention_source === "env";

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setSaved(false);
    setError(null);
    const value = Number(days);
    if (!(Number.isInteger(value) && value >= MIN_DAYS && value <= MAX_DAYS)) {
      setError(`Keep activity for a whole number of days between ${MIN_DAYS} and ${MAX_DAYS}.`);
      return;
    }
    update.mutate(
      { activity_retention_days: value },
      { onSuccess: () => setSaved(true), onError: (err) => setError(errorMessage(err)) },
    );
  };

  return (
    <Panel title="Activity retention">
      <form onSubmit={submit} className="space-y-6">
        <FormField
          label="Keep activity for (days)"
          inputMode="numeric"
          value={days}
          onChange={setDays}
          isDisabled={locked}
          description={
            locked
              ? "Set by the environment or config file, so it is read-only here."
              : "Older entries are removed every hour. 1 to 3650."
          }
        />
        <Feedback error={error} saved={saved ? "Retention saved." : null} />
        {!locked && (
          <PrimaryButton type="submit" isPending={update.isPending}>
            Save retention
          </PrimaryButton>
        )}
      </form>
    </Panel>
  );
}
