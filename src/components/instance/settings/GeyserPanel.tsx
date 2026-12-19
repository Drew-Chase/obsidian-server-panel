import { useState } from "react";
import { Link } from "react-router";
import { useGeyserStatus, useRemoveGeyser, useSetupGeyser, type GeyserStatus } from "../../../api/geyser";
import { hasPermission, type InstanceView } from "../../../api/instances";
import { isProxy } from "../../../api/loaders";
import { LOADER_META } from "../../runtime/loaderMeta";
import { CheckboxRow } from "../../ui/CheckboxRow";
import { Chip } from "../../ui/Chip";
import { GhostButton } from "../../ui/GhostButton";
import { Panel } from "../../ui/Panel";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { FormField } from "../FormField";
import { isPortValid } from "../create/draft";
import { useHostingInfo } from "../../../api/hosting";
import { publishedPorts } from "../../hosting/address";

const SUPPORTED = "Paper, Purpur, Spigot, CraftBukkit, Fabric, NeoForge, Velocity, Waterfall and BungeeCord";

export function GeyserPanel({ view }: { view: InstanceView }) {
  const status = useGeyserStatus(view.id);
  return (
    <Panel title="Bedrock players">
      {status.error && <p className="text-sm text-rose">{status.error.message}</p>}
      {!status.data && !status.error && <div className="h-24 animate-pulse rounded-control bg-input/60" />}
      {status.data && <GeyserBody view={view} status={status.data} />}
    </Panel>
  );
}

function GeyserBody({ view, status }: { view: InstanceView; status: GeyserStatus }) {
  if (!status.flavor) {
    return (
      <p className="text-sm text-ink-3">
        Geyser lets Bedrock players join Java servers, but it has no build for {LOADER_META[view.loader].label}. It runs on {SUPPORTED}.
      </p>
    );
  }
  return (
    <div className="space-y-4">
      <p className="text-sm text-ink-2">
        Geyser lets players on phones, consoles and Windows join this {isProxy(view.loader) ? "proxy" : "server"} with Minecraft: Bedrock
        Edition. Floodgate lets them in without a Java Edition account.
      </p>
      {status.linked_proxy !== null && (
        <p className="rounded-control border border-line bg-input/60 p-3 text-sm text-ink-2">
          This server sits behind a{" "}
          <Link to={`/instances/${status.linked_proxy}/settings`} className="text-accent hover:underline">
            proxy
          </Link>
          , so set up Geyser there. With Floodgate on both, the panel copies the proxy's Floodgate key here before every start.
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Chip tone={status.geyser_installed ? "green" : "neutral"}>{status.geyser_installed ? "Geyser installed" : "No Geyser"}</Chip>
        <Chip tone={status.floodgate_installed ? "green" : "neutral"}>
          {status.floodgate_installed ? "Floodgate installed" : "No Floodgate"}
        </Chip>
        {status.port && <Chip tone={status.port.conflict ? "amber" : "secondary"}>UDP {status.port.port}</Chip>}
      </div>
      {status.port?.conflict && <p className="text-sm text-amber">{status.port.conflict}</p>}
      {hasPermission(view, "content.install") ? (
        <SetupForm view={view} status={status} />
      ) : (
        <p className="text-sm text-ink-3">Setting up Geyser installs content, which needs the content.install permission.</p>
      )}
    </div>
  );
}

function SetupForm({ view, status }: { view: InstanceView; status: GeyserStatus }) {
  const setup = useSetupGeyser(view.id);
  const remove = useRemoveGeyser(view.id);
  const [port, setPort] = useState(status.port ? String(status.port.port) : "");
  const [floodgate, setFloodgate] = useState(true);
  const portOk = isPortValid(port);
  const busy = setup.isPending || remove.isPending;
  const complete = status.port !== null && status.geyser_installed && (status.floodgate_installed || !floodgate);
  const portChanged = status.port !== null && port !== "" && Number(port) !== status.port.port;
  const error = setup.error ?? remove.error;
  const hosting = useHostingInfo();
  const published = hosting ? publishedPorts(hosting.published_ports, "udp") : null;
  const hint = published
    ? `Bedrock players join at ${hosting?.account_host} on this port, which must be one published to this account: ${published.join(", ") || "none"}.`
    : port === ""
      ? "Empty takes 19132, Bedrock's default, or the first free port."
      : "Bedrock players add the server with this port.";

  return (
    <div className="space-y-4">
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        <FormField
          label="Bedrock port (UDP)"
          type="number"
          value={port}
          onChange={setPort}
          placeholder={String(published?.[0] ?? 19132)}
          isDisabled={busy}
          error={portOk ? null : "Enter a port between 1 and 65535."}
          hint={hint}
        />
      </div>
      {!status.floodgate_installed && (
        <CheckboxRow isSelected={floodgate} onChange={setFloodgate} isDisabled={busy}>
          Install Floodgate, so Bedrock players need no Java Edition account
        </CheckboxRow>
      )}
      <p className="text-xs text-ink-3">
        Geyser and Floodgate come from Modrinth with the mods they need, and the port is handed to Geyser at every start. Restart the
        server to apply. Bedrock players join with the address and port, because SRV records do not cover Bedrock.
        {isProxy(view.loader) && floodgate && " Install Floodgate on every linked server too, and the panel shares the proxy's key with them."}
      </p>
      <div className="flex flex-wrap items-center justify-between gap-3">
        {error ? <p className="text-sm text-rose">{error.message}</p> : <span />}
        <div className="flex flex-wrap gap-2">
          {status.port && (
            <GhostButton isDisabled={busy} onPress={() => remove.mutate()}>
              Release port
            </GhostButton>
          )}
          <PrimaryButton
            isPending={setup.isPending}
            isDisabled={busy || !portOk || (complete && !portChanged)}
            onPress={() => setup.mutate({ port: port === "" ? undefined : Number(port), floodgate: floodgate && !status.floodgate_installed })}
          >
            {status.port ? (portChanged ? "Move port" : "Finish setup") : "Set up Geyser"}
          </PrimaryButton>
        </div>
      </div>
    </div>
  );
}
