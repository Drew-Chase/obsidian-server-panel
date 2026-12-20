import { isBedrock } from "../../../api/loaders";
import { FormField } from "../FormField";
import { useMemoryLimits, useNextPort } from "../../../api/system";
import { rangeError, useMyPorts } from "../../../api/ports";
import { PortUsage } from "../../ports/PortUsage";
import { MemoryRange } from "../../ui/MemoryRange";
import { JavaSelect } from "../../runtime/JavaSelect";
import { LoaderPicker } from "../../runtime/LoaderPicker";
import { LoaderVersionSelect } from "../../runtime/LoaderVersionSelect";
import { VersionSelect } from "../../runtime/VersionSelect";
import { versionLabel } from "../../runtime/loaderMeta";
import { SwitchGroup, SwitchRow } from "../../ui/SwitchRow";
import { FormSection } from "./FormSection";
import { StartupPresetSelect } from "../startup/StartupPresetSelect";
import { MemoryAdviceList } from "../startup/MemoryAdviceList";
import { quotesError } from "../settings/quotes";
import { isCustom, isMemoryRange, isPortValid, type CreateDraft } from "./draft";
import { useHostingInfo, useVisibility } from "../../../api/hosting";
import { useHealth } from "../../../api/session";
import { hostedAddress, publishedPorts } from "../../hosting/address";
import { SlugField, type SlugStatus } from "../../hosting/SlugField";
import { showsGamePort, showsSlug } from "../../hosting/visibility";

export interface SectionProps {
  draft: CreateDraft;
  patch: (next: Partial<CreateDraft>) => void;
}

const FILE_INPUT =
  "w-full rounded-control border border-dashed border-line-strong bg-input/50 p-2 text-sm text-ink-2 file:mr-3 file:rounded-[9px] file:border-0 file:bg-raised file:px-3 file:py-1.5 file:text-ink-1 hover:border-line-strong";

export function ServerTypeSection({ draft, patch }: SectionProps) {
  return (
    <FormSection index={1} title={<>Server type <span className="text-rose">*</span></>} description="The software your server runs. Mod loaders, plugin servers and proxies are installed for you.">
      <LoaderPicker value={draft.loader} onChange={(loader) => patch({ loader })} />
    </FormSection>
  );
}

export function VersionSection({ draft, patch }: SectionProps) {
  const bedrock = isBedrock(draft.loader);
  return (
    <FormSection
      index={2}
      title={bedrock ? "Version" : "Version & Java"}
      description={
        bedrock
          ? "Mojang lists only its newest Bedrock Dedicated Server. It runs natively, so it needs no Java."
          : `Type to search. Java is picked from the ${versionLabel(draft.loader).toLowerCase()} unless you choose one.`
      }
    >
      <div className="grid grid-cols-1 gap-5 md:grid-cols-2">
        {isCustom(draft) ? (
          <>
            <FormField
              label="Minecraft version"
              value={draft.mcVersion ?? ""}
              onChange={(mcVersion) => patch({ mcVersion: mcVersion || null })}
              placeholder="1.21.4"
              hint="Used to pick Java and filter content."
            />
            <label className="flex flex-col gap-1.5">
              <span className="text-sm font-medium text-ink-2">Server jar</span>
              <input
                type="file"
                accept=".jar,application/java-archive"
                className={FILE_INPUT}
                onChange={(event) => patch({ customJar: event.target.files?.[0] ?? null })}
              />
              <span className="text-xs text-ink-3">
                {draft.customJar ? `${draft.customJar.name} is uploaded as server.jar.` : "The .jar file to run."}
              </span>
            </label>
          </>
        ) : (
          <>
            <VersionSelect loader={draft.loader} value={draft.mcVersion} onChange={(mcVersion) => patch({ mcVersion })} />
            {!bedrock && (
              <LoaderVersionSelect
                loader={draft.loader}
                mcVersion={draft.mcVersion}
                value={draft.loaderVersion}
                onChange={(loaderVersion) => patch({ loaderVersion })}
              />
            )}
          </>
        )}
        {!bedrock && (
          <div className="md:col-span-2">
            <JavaSelect
              value={draft.java}
              onChange={(java) => patch({ java })}
              allowDownload
              mcVersion={draft.mcVersion}
              loader={draft.loader}
              description="Runtimes under “Download from Mojang” are installed with the server."
            />
          </div>
        )}
      </div>
    </FormSection>
  );
}

function portHint(draft: CreateDraft, suggested: number | undefined, published: number[] | null): string {
  if (!isPortValid(draft.port)) return "Enter a port between 1 and 65535.";
  if (published) {
    return published.length > 0
      ? `Bedrock players join over UDP on a port published to this account: ${published.join(", ")}.`
      : "No UDP port is published to this account, so Bedrock players could not reach this server.";
  }
  if (isBedrock(draft.loader)) {
    return draft.port === "" ? "Empty uses 19132, Bedrock's default, when it is free. Bedrock players join over UDP." : "Bedrock players join on this UDP port.";
  }
  return draft.port === "" && suggested ? `Empty uses port ${suggested}, the next free port.` : "Leave empty to use the next free port.";
}

export function DetailsSection({ draft, patch, slug }: SectionProps & { slug: SlugStatus }) {
  const view = useVisibility();
  const hosting = useHostingInfo();
  const withPort = showsGamePort(view, draft.loader);
  const nextPort = useNextPort(withPort);
  const ports = useMyPorts();
  const suggested = nextPort.data?.port;
  const outside = !withPort || draft.port === "" ? null : rangeError(Number(draft.port), ports.data);
  const bedrock = isBedrock(draft.loader);
  const published = hosting && bedrock ? publishedPorts(hosting.published_ports, "udp") : null;
  const bedrockAddress =
    hosting && bedrock && draft.port !== "" ? hostedAddress(hosting, { slug: slug.slug, bedrock, port: Number(draft.port) }) : null;
  return (
    <FormSection index={3} title="Details">
      <div className="grid grid-cols-1 gap-5 md:grid-cols-3">
        <FormField
          label="Name"
          required
          value={draft.name}
          onChange={(name) => patch({ name })}
          placeholder="Survival SMP"
          className="md:col-span-3"
        />
        {hosting && showsSlug(view, draft.loader) && (
          <div className="md:col-span-3">
            <SlugField
              value={draft.slug}
              onChange={(value) => patch({ slug: value })}
              status={slug}
              accountHost={hosting.account_host}
              placeholder={slug.slug}
              extraHint="Leave it blank to make one from the name. Use lower-case letters, digits and hyphens."
            />
          </div>
        )}
        {withPort && (
          <FormField
            label="Port"
            type="number"
            value={draft.port}
            onChange={(port) => patch({ port })}
            placeholder={bedrock ? String(published?.[0] ?? 19132) : suggested ? String(suggested) : "Loading…"}
            error={outside}
            hint={bedrockAddress ? `Players join at ${bedrockAddress}.` : portHint(draft, suggested, published)}
          />
        )}
        {withPort && ports.data?.range && (
          <PortUsage overview={ports.data} onPick={(port) => patch({ port: String(port) })} className="md:col-span-2" />
        )}
        {!bedrock && <JavaFields draft={draft} patch={patch} />}
      </div>
    </FormSection>
  );
}

function JavaFields({ draft, patch }: SectionProps) {
  const memoryOk = isMemoryRange(draft.memoryMinMb, draft.memoryMaxMb);
  const memory = useMemoryLimits();
  return (
    <>
      <div className="space-y-2 md:col-span-3">
        <p className="text-sm font-medium text-ink-2">
          Memory <span className="text-rose">*</span>
        </p>
        {memory.data ? (
          <MemoryRange
            limits={memory.data}
            min={draft.memoryMinMb}
            max={draft.memoryMaxMb}
            onChange={(memoryMinMb, memoryMaxMb) => patch({ memoryMinMb, memoryMaxMb })}
          />
        ) : (
          <div className="h-16 animate-pulse rounded-control bg-input/60" />
        )}
        {!memoryOk && <p className="text-xs text-rose">The minimum must be at least 1 MB and not above the maximum.</p>}
        <MemoryAdviceList memoryMaxMb={draft.memoryMaxMb} />
      </div>
      <div className="space-y-5 md:col-span-3">
        <StartupPresetSelect
          source={{
            runtimeId: draft.java.kind === "runtime" ? draft.java.id : null,
            component: draft.java.kind === "download" ? draft.java.component : null,
            mcVersion: draft.mcVersion,
            loader: draft.loader,
          }}
          memoryMaxMb={draft.memoryMaxMb}
          jvmArgs={draft.jvmArgs}
          onApply={(jvmArgs, pinMemory) => patch(pinMemory ? { jvmArgs, memoryMinMb: draft.memoryMaxMb } : { jvmArgs })}
        />
        <FormField
          label="JVM arguments"
          multiline
          rows={3}
          value={draft.jvmArgs}
          onChange={(jvmArgs) => patch({ jvmArgs })}
          error={quotesError(draft.jvmArgs)}
          hint="Optional. Extra flags passed to Java before the server jar. Quote values that contain spaces."
        />
      </div>
    </>
  );
}

export function OptionsSection({ draft, patch }: SectionProps) {
  const { upnp } = useVisibility();
  const upnpDefault = useHealth().data?.upnp_default ?? false;
  return (
    <FormSection index={4} title="Options">
      <SwitchGroup>
        {upnp && (
          <SwitchRow
            label="Forward the port with UPnP"
            description="Opens the port on your router while the server runs."
            isSelected={draft.upnpEnabled ?? upnpDefault}
            onChange={(upnpEnabled) => patch({ upnpEnabled })}
          />
        )}
        <SwitchRow
          label="Start with the panel"
          description="Starts automatically when the panel boots, for example after a reboot."
          isSelected={draft.autoStart}
          onChange={(autoStart) => patch({ autoStart })}
        />
      </SwitchGroup>
    </FormSection>
  );
}
