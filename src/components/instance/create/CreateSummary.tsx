import { Icon } from "@iconify-icon/react";
import { isBedrock, useBuildChoiceRequired } from "../../../api/loaders";
import { useAvailableJava, useJavaRequirement, useJavaRuntimes } from "../../../api/java";
import { useNextPort } from "../../../api/system";
import { CheckboxRow } from "../../ui/CheckboxRow";
import { LOADER_META } from "../../runtime/loaderMeta";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { missingField, type CreateDraft } from "./draft";

interface CreateSummaryProps {
  draft: CreateDraft;
  onEula: (accepted: boolean) => void;
  onCreate: () => void;
  isPending: boolean;
  error?: string;
}

function useJavaLabel(draft: CreateDraft): string {
  const requirement = useJavaRequirement(draft.mcVersion, draft.loader);
  const installed = useJavaRuntimes();
  const available = useAvailableJava();
  const { java } = draft;
  if (isBedrock(draft.loader)) return "Not needed";
  if (java.kind === "auto") {
    return requirement.data ? `Java ${requirement.data.major_version} (automatic)` : "Automatic";
  }
  if (java.kind === "runtime") {
    const runtime = installed.data?.find((entry) => entry.id === java.id);
    return runtime ? `Java ${runtime.version}` : "Installed runtime";
  }
  if (java.kind === "download") {
    const runtime = available.data?.find((entry) => entry.component === java.component);
    return runtime ? `Java ${runtime.version} · download` : "Download";
  }
  return "Automatic";
}

function formatMemory(mb: number): string {
  return mb >= 1024 && mb % 1024 === 0 ? `${mb / 1024} GB` : `${mb} MB`;
}

export function CreateSummary({ draft, onEula, onCreate, isPending, error }: CreateSummaryProps) {
  const java = useJavaLabel(draft);
  const nextPort = useNextPort(true).data?.port;
  const meta = draft.loader ? LOADER_META[draft.loader] : null;
  const buildChoiceRequired = useBuildChoiceRequired(draft.loader, draft.mcVersion, draft.loaderVersion);
  const missing = missingField(draft) ?? (buildChoiceRequired ? "Choose a loader build. None is stable for this version." : null);
  const bedrock = isBedrock(draft.loader);
  const rows: [string, string][] = bedrock
    ? [
        ["Bedrock", draft.mcVersion ?? "—"],
        ["Java", java],
        ["Port", `${draft.port || "19132"} UDP`],
      ]
    : [
        ["Minecraft", draft.mcVersion ?? "—"],
        ["Loader", draft.loaderVersion ?? (draft.loader === "vanilla" ? "None" : "Latest stable")],
        ["Java", java],
        ["Memory", `${formatMemory(draft.memoryMinMb)} – ${formatMemory(draft.memoryMaxMb)}`],
        ["Port", draft.port || (nextPort ? String(nextPort) : "…")],
      ];

  return (
    <aside className="relative space-y-5 overflow-hidden rounded-card border border-line bg-panel p-6 shadow-[0_24px_60px_-24px_rgba(0,0,0,0.8)] glass-hairline xl:sticky xl:top-6">
      <div className="relative flex items-center gap-3">
        <span className="grid size-12 place-items-center rounded-control bg-secondary-tint text-secondary">
          <Icon icon={meta?.icon ?? "lucide:server"} width={22} height={22} />
        </span>
        <div className="min-w-0">
          <p className="truncate text-lg font-semibold text-ink-0">{draft.name.trim() || "Untitled server"}</p>
          <p className="font-mono text-[11px] tracking-widest text-ink-3 uppercase">{meta?.label ?? "No type"}</p>
        </div>
      </div>

      <dl className="relative divide-y divide-line rounded-control border border-line bg-input/40">
        {rows.map(([label, value]) => (
          <div key={label} className="flex items-center justify-between gap-4 px-4 py-2.5 text-sm">
            <dt className="text-ink-3">{label}</dt>
            <dd className="truncate font-mono text-xs text-ink-1">{value}</dd>
          </div>
        ))}
      </dl>

      <div className="relative">
        <CheckboxRow isSelected={draft.acceptEula} onChange={onEula}>
          I accept the{" "}
          <a href="https://aka.ms/MinecraftEULA" target="_blank" rel="noreferrer" className="text-accent hover:underline">
            Minecraft EULA
          </a>
          {bedrock && (
            <>
              {" "}and the{" "}
              <a href="https://go.microsoft.com/fwlink/?LinkId=521839" target="_blank" rel="noreferrer" className="text-accent hover:underline">
                Microsoft Privacy Statement
              </a>
            </>
          )}
          , which every server must agree to. <span className="text-rose">*</span>
        </CheckboxRow>
      </div>

      <div className="relative space-y-2">
        <PrimaryButton className="h-11 w-full" isDisabled={missing !== null} isPending={isPending} onPress={onCreate}>
          Create server
        </PrimaryButton>
        <p className={error ? "text-sm text-rose" : "text-center text-xs text-ink-3"}>
          {error ?? missing ?? "Ready to install."}
        </p>
      </div>
    </aside>
  );
}
