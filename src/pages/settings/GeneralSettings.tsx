import { useState, type FormEvent } from "react";
import { useSettings, useUpdateSettings, type SettingsView } from "../../api/settings";
import { Panel } from "../../components/ui/Panel";
import { SearchSelect } from "../../components/ui/SearchSelect";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { FormField } from "../account/FormField";
import { Feedback } from "../account/Feedback";
import { SwitchRow } from "../../components/ui/SwitchRow";
import { errorMessage } from "../account/errorMessage";
import { timezoneOptions } from "./timezones";
import { useVisibility } from "../../api/hosting";

export function GeneralSettings() {
  const settings = useSettings();
  if (settings.isPending) return <div className="h-64 animate-shimmer rounded-panel bg-raised" />;
  if (settings.isError) return <p className="text-sm text-rose">{settings.error.message}</p>;
  return <GeneralForm settings={settings.data} />;
}

function GeneralForm({ settings }: { settings: SettingsView }) {
  const update = useUpdateSettings();
  const shown = useVisibility();
  const [timezone, setTimezone] = useState(settings.timezone);
  const [upnp, setUpnp] = useState(settings.upnp_default);
  const [publicUrl, setPublicUrl] = useState(settings.public_url ?? "");
  const [stopTimeout, setStopTimeout] = useState(String(settings.stop_timeout_secs));
  const [metrics, setMetrics] = useState(settings.metrics_enabled);
  const [diskWarn, setDiskWarn] = useState(String(settings.disk_warn_gb));
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const urlLocked = settings.public_url_source === "config" || !shown.publicUrl;
  const upnpLocked = settings.upnp_default_source === "env" || !shown.upnp;
  const stopLocked = settings.stop_timeout_source === "env";
  const metricsLocked = settings.metrics_enabled_source === "env";
  const diskLocked = settings.disk_warn_source === "env";
  const options = timezoneOptions(settings.timezone);
  const stopSecs = Number(stopTimeout);
  const exceedsGrace =
    settings.max_stop_timeout_secs !== null && Number.isFinite(stopSecs) && stopSecs > settings.max_stop_timeout_secs;

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setSaved(false);
    setError(null);
    if (!stopLocked && !(Number.isInteger(stopSecs) && stopSecs >= 5 && stopSecs <= 600)) {
      setError("Graceful stop timeout must be a whole number of seconds between 5 and 600.");
      return;
    }
    const diskGb = Number(diskWarn);
    if (!diskLocked && !(Number.isInteger(diskGb) && diskGb >= 0 && diskGb <= 100_000)) {
      setError("The disk space warning must be a whole number of gigabytes, or 0 to turn it off.");
      return;
    }
    update.mutate(
      {
        timezone,
        ...(upnpLocked ? {} : { upnp_default: upnp }),
        ...(urlLocked ? {} : { public_url: publicUrl.trim() }),
        ...(stopLocked ? {} : { stop_timeout_secs: stopSecs }),
        ...(metricsLocked ? {} : { metrics_enabled: metrics }),
        ...(diskLocked ? {} : { disk_warn_gb: diskGb }),
      },
      {
        onSuccess: () => setSaved(true),
        onError: (err) => setError(errorMessage(err)),
      },
    );
  };

  return (
    <Panel title="Panel defaults">
      <form onSubmit={submit} className="space-y-6">
        <SearchSelect
          label="Timezone"
          options={options}
          value={timezone}
          onChange={(next) => next && setTimezone(next)}
          placeholder="Search timezones"
          emptyText="No timezone matches"
          description="Schedules run in this timezone, and servers write their console and log times in it. A running server picks up a change at its next start."
        />
        {shown.publicUrl && (
          <FormField
            label="Public URL"
            type="url"
            inputMode="url"
            value={publicUrl}
            onChange={setPublicUrl}
            isDisabled={urlLocked}
            placeholder="https://panel.example.com"
            description={
              urlLocked
                ? "Set by the environment or config file, so it is read-only here."
                : "Used in invite and password reset links. Passkeys need it to be HTTPS on a domain name. Leave blank to clear."
            }
          />
        )}
        {shown.upnp && (
          <SwitchRow
            label="Forward server ports with UPnP by default"
            description={
              upnpLocked
                ? "Set by the environment or config file, so it is read-only here."
                : "New instances start with UPnP port forwarding switched on."
            }
            isSelected={upnp}
            onChange={setUpnp}
            isDisabled={upnpLocked}
          />
        )}
        <FormField
          label="Graceful stop timeout (seconds)"
          inputMode="numeric"
          value={stopTimeout}
          onChange={setStopTimeout}
          isDisabled={stopLocked}
          description={
            stopLocked
              ? "Set by the environment or config file, so it is read-only here."
              : "How long a stopping server gets to save before it is killed. 5 to 600."
          }
        />
        {exceedsGrace && (
          <p className="text-sm text-amber">
            The host stops this panel after {settings.stop_grace_secs} seconds, which is too short for a {stopSecs}-second stop
            timeout. A server could be killed while it saves. Lower the timeout to {settings.max_stop_timeout_secs} seconds
            or raise the Docker <code>stop_grace_period</code> (<code>--stop-timeout</code> with docker run) to at least{" "}
            {stopSecs + (settings.stop_grace_secs ?? 0) - (settings.max_stop_timeout_secs ?? 0)} seconds.
          </p>
        )}
        <SwitchRow
          label="Serve Prometheus metrics"
          description={
            metricsLocked
              ? "Set by the environment or config file, so it is read-only here."
              : "Answers scrapes at /api/v1/metrics. Use an API token as the bearer credential; it sees the servers its owner can read the console of."
          }
          isSelected={metrics}
          onChange={setMetrics}
          isDisabled={metricsLocked}
        />
        <FormField
          label="Low disk space warning (GB)"
          inputMode="numeric"
          value={diskWarn}
          onChange={setDiskWarn}
          isDisabled={diskLocked}
          description={
            diskLocked
              ? "Set by the environment or config file, so it is read-only here."
              : "Administrators are notified when a disk the panel uses has less than this much free. 0 turns the warning off."
          }
        />
        <Feedback error={error} saved={saved ? "Settings saved." : null} />
        <PrimaryButton type="submit" isPending={update.isPending}>
          Save settings
        </PrimaryButton>
      </form>
    </Panel>
  );
}
