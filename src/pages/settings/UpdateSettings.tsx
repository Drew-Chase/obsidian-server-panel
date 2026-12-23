import { Icon } from "@iconify-icon/react";
import { Link } from "react-router";
import { useSettings, useUpdateSettings } from "../../api/settings";
import { useCheckUpdates, useUpdateStatus, type UpdateMethod } from "../../api/updates";
import { InstallUpdate } from "../../components/updates/InstallUpdate";
import { Chip } from "../../components/ui/Chip";
import { GhostButton } from "../../components/ui/GhostButton";
import { Panel } from "../../components/ui/Panel";
import { SwitchGroup, SwitchRow } from "../../components/ui/SwitchRow";
import { Feedback } from "../account/Feedback";
import { errorMessage } from "../account/errorMessage";

const HOW: Record<UpdateMethod, string> = {
  install:
    "The new release is downloaded and the panel restarts in place. Running Minecraft servers keep running, and each one suggests a restart when its supervisor is too old for the new panel.",
  docker:
    "A Docker container never updates itself. Pull the new image and create the container again; the changelog lists the commands. Updating the container stops the servers it runs.",
  managed: "Your hosting provider updates this panel.",
  manual: "This build has no installer. Download the new release from GitHub and replace the binary.",
};

export function UpdateSettings() {
  const status = useUpdateStatus();
  const check = useCheckUpdates();
  const settings = useSettings();
  const save = useUpdateSettings();

  const info = status.data;
  const failure = check.error ?? status.error ?? save.error;
  const checkLocked = settings.data?.update_check_source === "env";

  return (
    <Panel
      title="Updates"
      actions={
        <div className="flex items-center gap-2">
          <Link
            to="/changelog"
            className="inline-flex h-8 items-center gap-1.5 rounded-control border border-line-strong px-3 text-sm font-medium text-ink-1 transition-colors hover:bg-raised"
          >
            <Icon icon="lucide:scroll-text" width={14} height={14} />
            Changelog
          </Link>
          <GhostButton size="sm" isPending={check.isPending} isDisabled={info?.check_enabled === false} onPress={() => check.mutate()}>
            <Icon icon="lucide:refresh-cw" width={14} height={14} />
            Check now
          </GhostButton>
        </div>
      }
    >
      {info && (
        <div className="mb-4">
          <StatusChip enabled={info.check_enabled} available={info.update_available} known={info.latest_version !== null} />
        </div>
      )}
      <dl className="grid grid-cols-[8rem_1fr] gap-x-4 gap-y-3 text-sm">
        <Row label="Current" value={info?.current_version ?? "…"} />
        <Row label="Latest" value={info ? (info.latest_version ?? "Unknown") : "…"} />
        <Row label="Checked" value={info ? (info.checked_at ? new Date(info.checked_at).toLocaleString() : "Never") : "…"} />
      </dl>
      {info && <p className="mt-4 text-xs leading-relaxed text-ink-3">{HOW[info.method]}</p>}
      <div className="mt-5 flex flex-col gap-4">
        <Feedback error={failure ? errorMessage(failure) : null} saved={null} />
        {info?.update_available && info.method === "install" && <InstallUpdate version={info.latest_version} />}
        {settings.data && (
          <SwitchGroup>
            <SwitchRow
              label="Check for updates"
              description={
                checkLocked
                  ? "Set by OBSIDIAN_UPDATE_CHECK."
                  : "Asks GitHub for new releases every six hours. Turn it off on a host with no outbound access."
              }
              isSelected={settings.data.update_check}
              isDisabled={checkLocked || save.isPending}
              onChange={(update_check) => save.mutate({ update_check }, { onSuccess: () => void status.refetch() })}
            />
          </SwitchGroup>
        )}
      </div>
    </Panel>
  );
}

function StatusChip({ enabled, available, known }: { enabled: boolean; available: boolean; known: boolean }) {
  if (!enabled) return <Chip>Checks are off</Chip>;
  if (available) {
    return (
      <Chip tone="accent" pulse>
        Update available
      </Chip>
    );
  }
  return known ? <Chip tone="green">Up to date</Chip> : <Chip tone="amber">Not checked</Chip>;
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt className="self-center font-mono text-[11px] tracking-wider text-ink-3 uppercase">{label}</dt>
      <dd className="min-w-0 truncate font-mono text-ink-1" title={value}>
        {value}
      </dd>
    </>
  );
}
