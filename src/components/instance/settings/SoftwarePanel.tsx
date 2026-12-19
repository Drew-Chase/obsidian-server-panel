import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { useNavigate } from "react-router";
import { useUpdateInstance, type InstanceView } from "../../../api/instances";
import { isBedrock, isProxy, useBuildChoiceRequired, type LoaderKind } from "../../../api/loaders";
import { LOADER_META } from "../../runtime/loaderMeta";
import { LoaderPicker } from "../../runtime/LoaderPicker";
import { LoaderVersionSelect } from "../../runtime/LoaderVersionSelect";
import { VersionSelect } from "../../runtime/VersionSelect";
import { mergeEdits } from "../../ui/mergeEdits";
import { CheckboxRow } from "../../ui/CheckboxRow";
import { GhostButton } from "../../ui/GhostButton";
import { Panel } from "../../ui/Panel";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { isActive } from "../status";

interface Software {
  loader: LoaderKind;
  mcVersion: string | null;
  loaderVersion: string | null;
}

function currentSoftware(view: InstanceView): Software {
  return { loader: view.loader, mcVersion: view.mc_version, loaderVersion: view.loader_version };
}

/** A proxy can only switch to another proxy, a Bedrock server stays Bedrock, and a Java server stays Java. */
function excludedLoaders(current: LoaderKind): LoaderKind[] {
  const proxy = isProxy(current);
  const bedrock = isBedrock(current);
  return (Object.keys(LOADER_META) as LoaderKind[]).filter(
    (kind) => kind === "custom" || isProxy(kind) !== proxy || isBedrock(kind) !== bedrock,
  );
}

function softwareKey(view: InstanceView): string {
  return JSON.stringify(currentSoftware(view));
}

export function SoftwarePanel({ view }: { view: InstanceView }) {
  const server = currentSoftware(view);
  const navigate = useNavigate();
  const update = useUpdateInstance(view.id);
  const [draft, setDraft] = useState<Software>(server);
  const [base, setBase] = useState<Software>(server);
  if (softwareKey(view) !== JSON.stringify(base)) {
    setBase(server);
    setDraft((current) => mergeEdits(base, current, server));
  }
  const [confirming, setConfirming] = useState(false);
  const [overrideImport, setOverrideImport] = useState(false);
  const busy = isActive(view.status) || view.status.installing || update.isPending;
  const changed = draft.loader !== view.loader || draft.mcVersion !== view.mc_version || draft.loaderVersion !== view.loader_version;
  const buildChoiceRequired = useBuildChoiceRequired(draft.loader, draft.mcVersion, draft.loaderVersion);
  const ready = draft.mcVersion !== null && draft.mcVersion.trim() !== "" && !buildChoiceRequired;
  const migrate = !view.imported && ready && draft.loader === view.loader && draft.mcVersion !== view.mc_version;
  const risks = [
    view.imported
      ? "This server was imported, and its own installer set up its software. Obsidian will replace that setup and stop using the imported installer and launch settings, also for later reinstalls."
      : null,
    draft.mcVersion !== view.mc_version && !isProxy(view.loader)
      ? "Worlds saved by a newer Minecraft version cannot be opened by an older one. Back up first."
      : null,
    isProxy(view.loader)
      ? "Plugins are kept, but ones that do not match the new proxy can stop it from starting."
      : isBedrock(view.loader)
        ? "server.properties, allowlist.json, permissions.json and the worlds are kept. Add-ons that do not match the new version can stop the server from starting."
        : "Mods and plugins are kept, but ones that do not match the new software can stop the server from starting.",
    isBedrock(view.loader)
      ? "The server program is replaced when the install finishes."
      : "The server jar and launch settings are replaced when the install finishes.",
  ].filter((risk): risk is string => risk !== null);

  const review = () => {
    setOverrideImport(false);
    setConfirming(true);
  };
  const chooseLoader = (loader: LoaderKind) => {
    setDraft({ loader, mcVersion: null, loaderVersion: null });
    setConfirming(false);
  };
  const chooseVersion = (mcVersion: string | null) => setDraft((current) => ({ ...current, mcVersion, loaderVersion: null }));
  const chooseBuild = (loaderVersion: string | null) => setDraft((current) => ({ ...current, loaderVersion }));

  const apply = () => {
    if (!ready || draft.mcVersion === null) return;
    update.mutate(
      { loader: draft.loader, mc_version: draft.mcVersion.trim(), loader_version: draft.loaderVersion, override_import: overrideImport },
      { onSuccess: () => setConfirming(false) },
    );
  };

  return (
    <Panel title="Server software">
      <div className="space-y-5">
        <LoaderPicker value={draft.loader} onChange={chooseLoader} isDisabled={busy} exclude={excludedLoaders(view.loader)} />
        <div className="grid grid-cols-1 gap-5 md:grid-cols-2">
          <VersionSelect loader={draft.loader} value={draft.mcVersion} onChange={chooseVersion} isDisabled={busy} />
          <LoaderVersionSelect
            loader={draft.loader}
            mcVersion={draft.mcVersion}
            value={draft.loaderVersion}
            onChange={chooseBuild}
            autoPick={draft.loader !== view.loader || draft.mcVersion !== view.mc_version}
            isDisabled={busy}
          />
        </div>
        {busy && <p className="text-xs text-ink-3">Stop the server and let any install finish before changing its software.</p>}
        {update.error && <p className="text-sm text-rose">{update.error.message}</p>}
        {confirming ? (
          <div className="space-y-4 rounded-control border border-amber/40 bg-input p-4">
            <p className="flex items-center gap-2 text-sm font-medium text-ink-0">
              <Icon icon="lucide:triangle-alert" width={16} height={16} className="text-amber" />
              Reinstall as {LOADER_META[draft.loader].label} {draft.mcVersion}?
            </p>
            <ul className="list-disc space-y-1.5 pl-5 text-xs text-ink-2">
              {risks.map((risk) => (
                <li key={risk}>{risk}</li>
              ))}
            </ul>
            {view.imported && (
              <CheckboxRow isSelected={overrideImport} onChange={setOverrideImport} isDisabled={busy}>
                Override the imported setup and install this software anyway. I accept that the server may stop working.
              </CheckboxRow>
            )}
            <div className="flex justify-end gap-2">
              <GhostButton onPress={() => setConfirming(false)}>Cancel</GhostButton>
              <PrimaryButton isPending={update.isPending} isDisabled={busy || (view.imported && !overrideImport)} onPress={apply}>
                {view.imported ? "Override and reinstall" : "Reinstall"}
              </PrimaryButton>
            </div>
          </div>
        ) : (
          <div className="flex justify-end gap-2">
            {changed && <GhostButton onPress={() => setDraft(currentSoftware(view))}>Discard</GhostButton>}
            <PrimaryButton
              isDisabled={!changed || !ready || busy}
              onPress={() =>
                migrate
                  ? navigate(`/instances/${view.id}/migrate?mc_version=${encodeURIComponent(draft.mcVersion ?? "")}`)
                  : review()
              }
            >
              {migrate ? "Continue to migration" : "Review changes"}
            </PrimaryButton>
          </div>
        )}
      </div>
    </Panel>
  );
}
