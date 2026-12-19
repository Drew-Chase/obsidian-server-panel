import { useState, type FormEvent } from "react";
import { useUpdateInstance, type InstanceView, type UpdateInstanceInput } from "../../../api/instances";
import { isBedrock } from "../../../api/loaders";
import { JavaSelect } from "../../runtime/JavaSelect";
import { Panel } from "../../ui/Panel";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { FormField } from "../FormField";
import { SwitchRow } from "../../ui/SwitchRow";
import { isMemoryRange, isPortValid } from "../create/draft";
import { useMemoryLimits } from "../../../api/system";
import { MemoryRange } from "../../ui/MemoryRange";
import { mergeEdits } from "../../ui/mergeEdits";
import { LaunchPreview } from "./LaunchPreview";
import { quotesError } from "./quotes";
import { StartupPresetSelect } from "../startup/StartupPresetSelect";
import { MemoryAdviceList } from "../startup/MemoryAdviceList";
import { rangeError, useInstancePorts } from "../../../api/ports";
import { PortUsage } from "../../ports/PortUsage";
import { useHostingInfo, useInstanceSlug, useVisibility } from "../../../api/hosting";
import { normalizeSlug, publishedPorts } from "../../hosting/address";
import { SlugField, useSlugStatus } from "../../hosting/SlugField";
import { showsGamePort, showsSlug } from "../../hosting/visibility";

interface Form {
  name: string;
  slug: string;
  port: string;
  jvmArgs: string;
  minecraftArgs: string;
  memoryMinMb: string;
  memoryMaxMb: string;
  javaRuntimeId: number | null;
  autoStart: boolean;
  crashRestart: boolean;
}

function initialForm(view: InstanceView): Form {
  return {
    name: view.name,
    slug: view.slug,
    port: String(view.port),
    jvmArgs: view.jvm_args,
    minecraftArgs: view.minecraft_args,
    memoryMinMb: String(view.memory_min_mb),
    memoryMaxMb: String(view.memory_max_mb),
    javaRuntimeId: view.java_runtime_id,
    autoStart: view.auto_start,
    crashRestart: view.crash_restart,
  };
}

function changes(view: InstanceView, form: Form): UpdateInstanceInput {
  const patch: UpdateInstanceInput = {};
  const name = form.name.trim();
  const port = Number(form.port);
  const memoryMin = Number(form.memoryMinMb);
  const memoryMax = Number(form.memoryMaxMb);
  if (name !== view.name) patch.name = name;
  const slug = normalizeSlug(form.slug);
  if (slug && slug !== view.slug) patch.slug = slug;
  if (port !== view.port) patch.port = port;
  if (form.jvmArgs !== view.jvm_args) patch.jvm_args = form.jvmArgs;
  if (form.minecraftArgs !== view.minecraft_args) patch.minecraft_args = form.minecraftArgs;
  if (memoryMin !== view.memory_min_mb) patch.memory_min_mb = memoryMin;
  if (memoryMax !== view.memory_max_mb) patch.memory_max_mb = memoryMax;
  if (form.javaRuntimeId !== view.java_runtime_id) patch.java_runtime_id = form.javaRuntimeId;
  if (form.autoStart !== view.auto_start) patch.auto_start = form.autoStart;
  if (form.crashRestart !== view.crash_restart) patch.crash_restart = form.crashRestart;
  return patch;
}

function memoryValid(form: Form): boolean {
  return isMemoryRange(Number(form.memoryMinMb), Number(form.memoryMaxMb));
}

function generalSettingsKey(view: InstanceView): string {
  return JSON.stringify(initialForm(view));
}

export function GeneralSettings({ view }: { view: InstanceView }) {
  const server = initialForm(view);
  const [form, setForm] = useState(server);
  const [base, setBase] = useState(server);
  const update = useUpdateInstance(view.id);
  if (generalSettingsKey(view) !== JSON.stringify(base)) {
    setBase(server);
    setForm((current) => mergeEdits(base, current, server));
  }
  const patch = changes(view, form);
  const dirty = Object.keys(patch).length > 0;
  const memoryOk = memoryValid(form);
  const portOk = form.port !== "" && isPortValid(form.port);
  const ports = useInstancePorts(view.id);
  const outside = portOk ? rangeError(Number(form.port), ports.data) : null;
  const jvmArgsError = quotesError(form.jvmArgs);
  const minecraftArgsError = quotesError(form.minecraftArgs);
  const argsError = jvmArgsError ?? minecraftArgsError;
  const set = <K extends keyof Form>(key: K, value: Form[K]) => setForm((current) => ({ ...current, [key]: value }));
  const memory = useMemoryLimits();
  const memoryMin = Number(form.memoryMinMb);
  const memoryMax = Number(form.memoryMaxMb);
  const bedrock = isBedrock(view.loader);
  const visibility = useVisibility();
  const hosting = useHostingInfo();
  const withSlug = hosting !== null && showsSlug(visibility, view.loader);
  const withPort = showsGamePort(visibility, view.loader);
  const slug = useSlugStatus(form.slug, form.name, { instanceId: view.id, current: view.slug, enabled: withSlug });
  const aliases = useInstanceSlug(view.id, withSlug).data;
  const slugOk = !withSlug || (slug.error === null && !slug.checking);
  const published = hosting && bedrock ? publishedPorts(hosting.published_ports, "udp") : null;
  const valid =
    form.name.trim().length > 0 && portOk && !(outside && patch.port !== undefined) && memoryOk && !argsError && slugOk;

  const applyPreset = (args: string, pinMemory: boolean) =>
    setForm((current) => ({
      ...current,
      jvmArgs: args,
      memoryMinMb: pinMemory ? current.memoryMaxMb : current.memoryMinMb,
    }));

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (dirty && valid) update.mutate(patch);
  };

  return (
    <Panel title="General">
      <form onSubmit={submit} className="space-y-5">
        <FormField label="Name" value={form.name} onChange={(value) => set("name", value)} />
        {hosting && withSlug && (
          <SlugField
            value={form.slug}
            onChange={(value) => set("slug", value)}
            status={slug}
            accountHost={hosting.account_host}
            isDisabled={update.isPending}
            extraHint={aliasHint(aliases?.aliases ?? [], aliases?.alias_days ?? 7, hosting.account_host)}
          />
        )}
        <div className="grid grid-cols-1 gap-5 md:grid-cols-2">
          {withPort && (
            <FormField
              label="Port"
              type="number"
              value={form.port}
              onChange={(value) => set("port", value)}
              error={outside}
              hint={portHint(portOk, bedrock, published)}
            />
          )}
          {!bedrock && (
            <JavaSelect
              value={form.javaRuntimeId === null ? { kind: "auto" } : { kind: "runtime", id: form.javaRuntimeId }}
              onChange={(choice) => choice.kind === "runtime" && set("javaRuntimeId", choice.id)}
              allowAuto={form.javaRuntimeId === null}
              mcVersion={view.mc_version}
              loader={view.loader}
              isDisabled={update.isPending}
            />
          )}
          {withPort && ports.data?.range && (
            <PortUsage overview={ports.data} onPick={(port) => set("port", String(port))} showUsed className="md:col-span-2" />
          )}
          {!bedrock && (
            <div className="space-y-2 md:col-span-2">
              <p className="text-sm font-medium text-ink-2">Memory</p>
              {memory.data ? (
                <MemoryRange
                  limits={memory.data}
                  min={memoryMin}
                  max={memoryMax}
                  isDisabled={update.isPending}
                  onChange={(min, max) => setForm((current) => ({ ...current, memoryMinMb: String(min), memoryMaxMb: String(max) }))}
                />
              ) : (
                <div className="h-16 animate-pulse rounded-control bg-input/60" />
              )}
              {!memoryOk && <p className="text-xs text-rose">Min must be positive and not above max.</p>}
              <MemoryAdviceList memoryMaxMb={memoryMax} instanceId={view.id} />
            </div>
          )}
        </div>
        {!bedrock && (
          <>
            <StartupPresetSelect
              source={{ runtimeId: form.javaRuntimeId, component: null, mcVersion: view.mc_version, loader: view.loader }}
              memoryMaxMb={memoryMax}
              jvmArgs={form.jvmArgs}
              isDisabled={update.isPending}
              onApply={applyPreset}
            />
            <FormField
              label="JVM arguments"
              multiline
              rows={3}
              value={form.jvmArgs}
              onChange={(value) => set("jvmArgs", value)}
              error={jvmArgsError}
              hint="Extra flags passed to Java before the server jar. Quote values that contain spaces; a backslash escapes the next character."
            />
            <FormField
              label="Minecraft arguments"
              multiline
              rows={2}
              value={form.minecraftArgs}
              onChange={(value) => set("minecraftArgs", value)}
              error={minecraftArgsError}
              hint="Arguments passed to the server after the jar. Defaults to --nogui."
            />
          </>
        )}
        <LaunchPreview
          id={view.id}
          isValid={!argsError && memoryOk}
          input={{ jvm_args: form.jvmArgs, minecraft_args: form.minecraftArgs, memory_min_mb: memoryMin, memory_max_mb: memoryMax }}
        />
        <SwitchRow
          label="Start automatically"
          description="Start this server when the panel boots."
          isSelected={form.autoStart}
          onChange={(value) => set("autoStart", value)}
        />
        <SwitchRow
          label="Restart after a crash"
          description="Start the server again if it crashes. It stays stopped after 3 restarts within 10 minutes, and you get a notification."
          isSelected={form.crashRestart}
          onChange={(value) => set("crashRestart", value)}
        />
        <div className="flex items-center justify-between gap-3">
          {update.error ? <p className="text-sm text-rose">{update.error.message}</p> : <span />}
          <PrimaryButton type="submit" isPending={update.isPending} isDisabled={!dirty || !valid}>
            Save settings
          </PrimaryButton>
        </div>
      </form>
    </Panel>
  );
}

function portHint(portOk: boolean, bedrock: boolean, published: number[] | null): string {
  if (!portOk) return "Enter a port between 1 and 65535.";
  if (published) return `Bedrock players join on this UDP port, which must be published to this account: ${published.join(", ") || "none"}.`;
  if (bedrock) return "Bedrock players join on this UDP port. Applies the next time the server starts.";
  return "Applies the next time the server starts.";
}

function aliasHint(aliases: string[], days: number, accountHost: string): string {
  const renamed = `A new address takes effect at once, and the old one keeps working for ${days} days.`;
  if (aliases.length === 0) return renamed;
  return `${renamed} Still answering: ${aliases.map((alias) => `${alias}.${accountHost}`).join(", ")}.`;
}
