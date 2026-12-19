import { hasPermission, useInstance } from "../../../api/instances";
import { isBedrock, isProxy } from "../../../api/loaders";
import { useMaps } from "../../../api/maps";
import { useInstanceId } from "../../../components/instance/useInstanceId";
import { BannerPanel } from "../../../components/instance/settings/BannerPanel";
import { DangerZone } from "../../../components/instance/settings/DangerZone";
import { GeneralSettings } from "../../../components/instance/settings/GeneralSettings";
import { GeyserPanel } from "../../../components/instance/settings/GeyserPanel";
import { IsolationNotice } from "../../../components/instance/settings/IsolationNotice";
import { IconPanel } from "../../../components/instance/settings/IconPanel";
import { MapSettingsCard } from "../../../components/instance/settings/MapSettingsCard";
import { ExtraPortsPanel } from "../../../components/instance/settings/extraports/ExtraPortsPanel";
import { RconPanel } from "../../../components/instance/settings/RconPanel";
import { SoftwarePanel } from "../../../components/instance/settings/SoftwarePanel";
import { SleepPanel } from "../../../components/instance/settings/SleepPanel";
import { UpnpPanel } from "../../../components/instance/settings/UpnpPanel";
import { WorldMapSettingsCard } from "../../../components/instance/settings/WorldMapSettingsCard";
import { WebhooksPanel } from "../../../components/instance/settings/webhooks/WebhooksPanel";
import { ServerLimitsPanel } from "../../../components/instance/settings/ServerLimitsPanel";
import { useVisibility } from "../../../api/hosting";
import { MembersSection } from "./MembersTab";

export function SettingsTab() {
  const id = useInstanceId();
  const instance = useInstance(id);
  const maps = useMaps(id);
  const { upnp } = useVisibility();

  if (instance.isError) return <p className="px-4 sm:px-8 text-sm text-rose">{instance.error.message}</p>;
  if (!instance.data) return <p className="px-4 sm:px-8 text-sm text-ink-3">Loading settings…</p>;
  const view = instance.data;
  const proxy = isProxy(view.loader);
  const bedrock = isBedrock(view.loader);
  const java = !proxy && !bedrock;

  return (
    <div className="space-y-5 px-4 sm:px-8 pb-8">
      <IsolationNotice />
      <GeneralSettings view={view} />
      {upnp && <UpnpPanel view={view} />}
      {!bedrock && <SleepPanel view={view} />}
      {!bedrock && <GeyserPanel view={view} />}
      <ExtraPortsPanel view={view} />
      {java && <RconPanel view={view} />}
      <WebhooksPanel instanceId={id} />
      {java && <WorldMapSettingsCard instanceId={id} rconEnabled={view.rcon_enabled} />}
      {(java ? (maps.data ?? []) : []).map((map) => (
        <MapSettingsCard
          key={`${map.kind}-${map.settings.enabled}-${map.settings.port}-${map.settings.bind ?? ""}`}
          instanceId={id}
          map={map}
        />
      ))}
      <div className="grid grid-cols-1 gap-5 xl:grid-cols-2">
        <SoftwarePanel view={view} />
        {hasPermission(view, "members.manage") && <MembersSection instanceId={id} />}
        <IconPanel view={view} />
        <BannerPanel view={view} />
        <ServerLimitsPanel view={view} />
        <DangerZone view={view} />
      </div>
    </div>
  );
}
