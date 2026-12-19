import { Icon } from "@iconify-icon/react";
import { useRef, useState, type ChangeEvent } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router";
import {
  useApplyContentUpdate,
  useContentUpdates,
  useFindContentMatches,
  useInstalledContent,
  useRemoveContent,
  useToggleContent,
  useUpdateAllContent,
  useUploadContent,
} from "../../../api/content";
import type { ContentKind, InstalledContent } from "../../../api/content";
import {
  useApplyStagedContent,
  useContentSettings,
  usePinContent,
  useSaveContentSettings,
  useUndoContentUpdate,
} from "../../../api/contentUpdates";
import { hasPermission, useInstance } from "../../../api/instances";
import { isProxy } from "../../../api/loaders";
import { InstalledRow } from "../../../components/content/InstalledRow";
import { InstalledToolbar } from "../../../components/content/InstalledToolbar";
import { RelationsModal, type RelationsTarget } from "../../../components/content/RelationsModal";
import { StagedBanner } from "../../../components/content/StagedBanner";
import { SwitchVersionModal } from "../../../components/content/SwitchVersionModal";
import { ServerWorldPanel } from "../../../components/content/ServerWorldPanel";
import { kindForLoader, plainFilename } from "../../../components/content/meta";
import { EmptyState } from "../../../components/ui/EmptyState";
import { GhostButton } from "../../../components/ui/GhostButton";
import { PrimaryButton } from "../../../components/ui/PrimaryButton";
import { ProgressBar } from "../../../components/ui/ProgressBar";

const NON_CONTENT_LOADERS = new Set(["vanilla", "custom"]);
const ACTIVE_STATES = new Set(["starting", "running", "stopping"]);

const GROUPS: { label: string; kinds: ContentKind[] }[] = [
  { label: "Mods & plugins", kinds: ["mod", "plugin"] },
];

function groupItems(items: InstalledContent[]) {
  return GROUPS.map((group) => ({ ...group, items: items.filter((item) => group.kinds.includes(item.kind)) })).filter(
    (group) => group.items.length > 0,
  );
}

function filesLabel(count: number) {
  return `${count} unlinked ${count === 1 ? "file" : "files"}`;
}

function matchesQuery(item: InstalledContent, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (needle === "") return true;
  return (item.name ?? "").toLowerCase().includes(needle) || plainFilename(item.filename).toLowerCase().includes(needle);
}

export function InstalledContentPanel() {
  const { id = "" } = useParams();
  const instanceId = Number(id);
  const navigate = useNavigate();
  const instance = useInstance(instanceId);
  const installed = useInstalledContent(instanceId);
  const updates = useContentUpdates(instanceId);
  const toggle = useToggleContent(instanceId);
  const applyUpdate = useApplyContentUpdate(instanceId);
  const updateAll = useUpdateAllContent(instanceId);
  const upload = useUploadContent(instanceId);
  const remove = useRemoveContent(instanceId);
  const matches = useFindContentMatches(instanceId);
  const settings = useContentSettings(instanceId);
  const saveSettings = useSaveContentSettings(instanceId);
  const undo = useUndoContentUpdate(instanceId);
  const pin = usePinContent(instanceId);
  const applyStaged = useApplyStagedContent(instanceId);
  const [pendingRemove, setPendingRemove] = useState<number | null>(null);
  const [relations, setRelations] = useState<RelationsTarget | null>(null);
  const [switching, setSwitching] = useState<InstalledContent | null>(null);
  const [searchParams] = useSearchParams();
  const associated = searchParams.get("associated");
  const [uploadProgress, setUploadProgress] = useState<number | null>(null);
  const [query, setQuery] = useState("");
  const [disabledOn, setDisabledOn] = useState(false);
  const [updatesOn, setUpdatesOn] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);

  const items = (installed.data ?? []).filter((item) => item.kind !== "datapack");
  const listed = new Set(items.map((item) => item.id));
  const updateList = (updates.data ?? []).filter((entry) => listed.has(entry.mod_id));
  const updateByMod = new Map(updateList.map((entry) => [entry.mod_id, entry]));
  const enabledCount = items.filter((item) => item.enabled).length;
  const disabledCount = items.length - enabledCount;
  const updateCount = updateList.length;
  const unlinkedCount = items.filter((item) => item.platform === null).length;
  const onlyDisabled = disabledOn && disabledCount > 0;
  const onlyUpdates = updatesOn && updateCount > 0;
  const filtering = query.trim() !== "" || onlyDisabled || onlyUpdates;
  const shown = items.filter(
    (item) => (!onlyDisabled || !item.enabled) && (!onlyUpdates || updateByMod.has(item.id)) && matchesQuery(item, query),
  );
  const stagedCount = items.filter((item) => item.staged !== null).length;
  const serverActive = instance.data ? ACTIVE_STATES.has(instance.data.status.state) : false;
  const canInstall = instance.data ? hasPermission(instance.data, "content.install") : false;
  const busy =
    toggle.isPending ||
    applyUpdate.isPending ||
    updateAll.isPending ||
    remove.isPending ||
    matches.isPending ||
    undo.isPending ||
    pin.isPending ||
    applyStaged.isPending;
  const error =
    matches.error ??
    toggle.error ??
    applyUpdate.error ??
    updateAll.error ??
    remove.error ??
    undo.error ??
    pin.error ??
    applyStaged.error ??
    saveSettings.error ??
    upload.error ??
    installed.error;
  const stagedFailures = applyStaged.data?.failed ?? [];

  const browse = () => {
    const params = new URLSearchParams({ kind: kindForLoader(instance.data?.loader ?? "vanilla"), instance: id });
    const loader = instance.data?.loader;
    if (loader && !NON_CONTENT_LOADERS.has(loader)) params.set("loader", loader);
    if (instance.data && !isProxy(instance.data.loader)) params.set("mc_version", instance.data.mc_version);
    navigate(`/discover?${params}`);
  };

  const associate = (item: InstalledContent) =>
    navigate(`/discover?${new URLSearchParams({ kind: item.kind, instance: id, associate: String(item.id) })}`);

  const onFile = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    setUploadProgress(0);
    upload.mutate({ file, onProgress: setUploadProgress }, { onSettled: () => setUploadProgress(null) });
  };

  const removeItem = (modId: number) => {
    if (pendingRemove !== modId) {
      setPendingRemove(modId);
      return;
    }
    remove.mutate(modId, { onSettled: () => setPendingRemove(null) });
  };

  const clearFilters = () => {
    setQuery("");
    setDisabledOn(false);
    setUpdatesOn(false);
  };

  return (
    <div className="space-y-6 px-4 sm:px-8 pb-8">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">
          {items.length} installed · {enabledCount} enabled
          {updateCount > 0 && ` · ${updateCount} updates`}
          {filtering && ` · ${shown.length} shown`}
        </p>
        <div className="flex flex-wrap gap-2">
          <GhostButton onPress={() => void updates.refetch()} isDisabled={updates.isFetching}>
            <Icon icon="lucide:refresh-cw" width={15} height={15} />
            Check updates
          </GhostButton>
          {canInstall && unlinkedCount > 0 && (
            <GhostButton onPress={() => matches.mutate()} isDisabled={busy}>
              <Icon icon="lucide:link" width={15} height={15} />
              {matches.isPending ? "Matching…" : "Find matches"}
            </GhostButton>
          )}
          <GhostButton onPress={browse}>
            <Icon icon="lucide:search" width={15} height={15} />
            Browse
          </GhostButton>
          <GhostButton isDisabled={upload.isPending} onPress={() => fileInput.current?.click()}>
            <Icon icon="lucide:upload" width={15} height={15} />
            Upload jar
          </GhostButton>
          <input ref={fileInput} type="file" accept=".jar,application/java-archive" className="hidden" onChange={onFile} />
        </div>
      </div>

      {instance.data && !isProxy(instance.data.loader) && (
        <ServerWorldPanel instanceId={instanceId} canInstall={canInstall} canRemove={hasPermission(instance.data, "content.remove")} />
      )}

      {uploadProgress !== null && (
        <div className="space-y-2">
          <p className="font-mono text-xs text-ink-3">Uploading…</p>
          <ProgressBar value={uploadProgress * 100} />
        </div>
      )}
      {error && <p className="text-sm text-rose">{error.message}</p>}
      <StagedBanner
        count={stagedCount}
        serverActive={serverActive}
        canApply={canInstall}
        applying={applyStaged.isPending}
        onApply={() => applyStaged.mutate()}
      />
      {stagedFailures.map((failure) => (
        <p key={failure.filename} className="text-sm text-rose">
          {failure.filename}: {failure.error}
        </p>
      ))}
      {matches.data && (
        <p className={`flex items-center gap-2 text-sm ${matches.data.linked > 0 ? "text-green" : "text-ink-3"}`}>
          <Icon icon={matches.data.linked > 0 ? "lucide:circle-check" : "lucide:search-x"} width={16} height={16} />
          {matches.data.linked > 0
            ? `Linked ${matches.data.linked} of ${filesLabel(matches.data.checked)} to Modrinth or CurseForge.`
            : `No Modrinth or CurseForge match for ${filesLabel(matches.data.checked)}.`}
        </p>
      )}
      {associated && (
        <p className="flex items-center gap-2 text-sm text-green">
          <Icon icon="lucide:circle-check" width={16} height={16} />
          Linked {associated} to its project. Updates now check that project.
        </p>
      )}

      {items.length > 0 && (
        <InstalledToolbar
          query={query}
          onQueryChange={setQuery}
          disabledCount={disabledCount}
          disabledOn={disabledOn}
          onDisabledChange={setDisabledOn}
          updateCount={updateCount}
          updatesOn={updatesOn}
          onUpdatesChange={setUpdatesOn}
          busy={busy}
          onUpdateAll={() => updateAll.mutate()}
          channel={settings.data?.channel ?? null}
          onChannelChange={canInstall ? (channel) => saveSettings.mutate({ channel }) : null}
        />
      )}

      {installed.isPending ? (
        <p className="font-mono text-xs text-ink-3">Loading content…</p>
      ) : items.length === 0 ? (
        <EmptyState
          icon="lucide:puzzle"
          title="No content installed"
          description="Mods and plugins installed on this instance appear here. Data packs are managed per world above."
          action={
            <PrimaryButton onPress={browse}>
              <Icon icon="lucide:search" width={15} height={15} />
              Browse content
            </PrimaryButton>
          }
        />
      ) : shown.length === 0 ? (
        <EmptyState
          icon="lucide:search-x"
          title="Nothing matches"
          description="Try another search or clear the filters."
          action={<GhostButton onPress={clearFilters}>Clear filters</GhostButton>}
        />
      ) : (
        <div className="space-y-6">
          {groupItems(shown).map((group) => (
            <section key={group.label} className="space-y-2.5">
              <h3 className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">
                {group.label} · {group.items.length}
              </h3>
              {group.items.map((item) => (
                <InstalledRow
                  key={item.id}
                  item={item}
                  update={updateByMod.get(item.id)}
                  busy={busy}
                  confirmingRemove={pendingRemove === item.id}
                  onToggle={(enabled) => toggle.mutate({ modId: item.id, enabled })}
                  onApplyUpdate={(entry) => applyUpdate.mutate({ modId: entry.mod_id, versionId: entry.latest.id })}
                  onRemove={() => removeItem(item.id)}
                  onRelations={(tab) => setRelations({ item, tab })}
                  onAssociate={() => associate(item)}
                  onSwitchVersion={() => setSwitching(item)}
                  onUndo={() => undo.mutate(item.id)}
                  onTogglePin={() => pin.mutate({ modId: item.id, pinned: !item.pinned })}
                />
              ))}
            </section>
          ))}
        </div>
      )}
      <RelationsModal instanceId={instanceId} target={relations} onClose={() => setRelations(null)} />
      <SwitchVersionModal instance={instance.data ?? null} item={switching} onClose={() => setSwitching(null)} />
    </div>
  );
}
