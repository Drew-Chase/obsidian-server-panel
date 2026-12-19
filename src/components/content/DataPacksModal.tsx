import { Modal, Switch, cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { DndContext, KeyboardSensor, PointerSensor, closestCenter, useSensor, useSensors, type DragEndEvent } from "@dnd-kit/core";
import { SortableContext, arrayMove, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { useApplyContentUpdate, useContentUpdates, type ContentUpdate } from "../../api/content";
import {
  type DataPack,
  useDataPacks,
  useRemoveDataPack,
  useReorderDataPacks,
  useToggleDataPack,
  useUploadDataPack,
  useWorlds,
} from "../../api/datapacks";
import { formatBytes } from "../files/fileUtils";
import { OptionSelect } from "../runtime/OptionSelect";
import { Chip } from "../ui/Chip";
import { EmptyState } from "../ui/EmptyState";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";
import { PLATFORM_NAMES } from "./meta";

interface DataPacksModalProps {
  instanceId: number;
  open: boolean;
  canInstall: boolean;
  canRemove: boolean;
  onClose: () => void;
}

export function DataPacksModal({ instanceId, open, canInstall, canRemove, onClose }: DataPacksModalProps) {
  return (
    <Modal.Backdrop isOpen={open} onOpenChange={(next) => !next && onClose()}>
      <Modal.Container size="lg">
        <Modal.Dialog className="bg-panel text-ink-1">
          {open && <DataPacksBody instanceId={instanceId} canInstall={canInstall} canRemove={canRemove} />}
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}

function DataPacksBody({ instanceId, canInstall, canRemove }: Omit<DataPacksModalProps, "open" | "onClose">) {
  const navigate = useNavigate();
  const worlds = useWorlds(instanceId);
  const [picked, setPicked] = useState<string | null>(null);
  const world = picked ?? worlds.data?.find((entry) => entry.current)?.name ?? null;
  const packs = useDataPacks(instanceId, world);
  const updates = useContentUpdates(instanceId);
  const applyUpdate = useApplyContentUpdate(instanceId);
  const target = world ?? "";
  const upload = useUploadDataPack(instanceId, target);
  const reorder = useReorderDataPacks(instanceId, target);
  const toggle = useToggleDataPack(instanceId, target);
  const remove = useRemoveDataPack(instanceId, target);
  const [confirming, setConfirming] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const sensors = useSensors(
    useSensor(PointerSensor),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );
  const list = packs.data;
  const enabled = list?.packs.filter((pack) => pack.enabled) ?? [];
  const disabled = list?.packs.filter((pack) => !pack.enabled) ?? [];
  const updateByContent = new Map((updates.data ?? []).map((entry) => [entry.mod_id, entry]));
  const busy = upload.isPending || reorder.isPending || toggle.isPending || remove.isPending || applyUpdate.isPending;
  const error = worlds.error ?? packs.error ?? upload.error ?? reorder.error ?? toggle.error ?? remove.error ?? applyUpdate.error;
  const canEdit = canInstall && !busy && list !== undefined && !list.locked;
  const canOrder = canEdit && list.ordered;
  const worldOptions = (worlds.data ?? []).map((entry) => ({
    id: entry.name,
    label: `${entry.name}${entry.current ? " (loaded by the server)" : ""} · ${entry.packs} ${entry.packs === 1 ? "pack" : "packs"}`,
  }));

  const onDragEnd = (event: DragEndEvent) => {
    if (!event.over || event.active.id === event.over.id) return;
    const names = enabled.map((pack) => pack.filename);
    const from = names.indexOf(String(event.active.id));
    const to = names.indexOf(String(event.over.id));
    if (from !== -1 && to !== -1) reorder.mutate(arrayMove(names, from, to));
  };

  const removePack = (pack: DataPack) => {
    if (confirming !== pack.filename) {
      setConfirming(pack.filename);
      return;
    }
    remove.mutate(pack.filename, { onSettled: () => setConfirming(null) });
  };

  const rowProps = (pack: DataPack) => ({
    pack,
    update: pack.content_id === null ? undefined : updateByContent.get(pack.content_id),
    canToggle: canEdit,
    canRemove: canRemove && !busy,
    canUpdate: canInstall && !busy,
    confirmingRemove: confirming === pack.filename,
    onToggle: (next: boolean) => toggle.mutate({ filename: pack.filename, enabled: next }),
    onRemove: () => removePack(pack),
    onUpdate: (update: ContentUpdate) => applyUpdate.mutate({ modId: update.mod_id, versionId: update.latest.id }),
  });

  return (
    <>
      <Modal.Header className="flex items-start gap-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-control bg-secondary-tint text-secondary">
          <Icon icon="lucide:package" width={18} height={18} />
        </span>
        <div className="min-w-0 space-y-1">
          <Modal.Heading className="text-lg font-semibold text-ink-0">Data packs</Modal.Heading>
          <p className="text-sm text-ink-3">Packs higher in the list override the ones below. Each world keeps its own packs and load order.</p>
        </div>
      </Modal.Header>
      <Modal.Body className="space-y-4">
        {worldOptions.length > 1 && (
          <OptionSelect label="World" options={worldOptions} value={world} onChange={(next) => setPicked(next)} />
        )}
        {list?.locked && (
          <Notice icon="lucide:lock">Stop the server to enable, disable or reorder packs. It rewrites the load order whenever it saves.</Notice>
        )}
        {list && !list.ordered && !list.locked && (
          <Notice icon="lucide:info">
            This world has no saved load order yet. Start the server once and Minecraft enables new packs on its own.
          </Notice>
        )}
        <div className="flex flex-wrap items-center gap-2">
          <PrimaryButton size="sm" isDisabled={!canInstall || busy || world === null} onPress={() => input.current?.click()}>
            <Icon icon="lucide:upload" width={15} height={15} />
            Upload .zip
          </PrimaryButton>
          <GhostButton
            size="sm"
            isDisabled={!canInstall}
            onPress={() => navigate(`/discover?${new URLSearchParams({ kind: "datapack", instance: String(instanceId) })}`)}
          >
            <Icon icon="lucide:compass" width={15} height={15} />
            Add from Discover
          </GhostButton>
          <input
            ref={input}
            type="file"
            accept=".zip,application/zip"
            hidden
            onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (file) upload.mutate(file);
            }}
          />
        </div>
        {error && <p className="text-sm text-rose">{error.message}</p>}
        {(worlds.isPending || packs.isPending) && <p className="text-sm text-ink-3">Loading data packs…</p>}
        {list && list.packs.length === 0 && (
          <EmptyState
            icon="lucide:package"
            title="No data packs"
            description="Add packs from Discover or upload a .zip file. They are placed in this world's datapacks folder."
          />
        )}
        {enabled.length > 0 && (
          <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd}>
            <SortableContext items={enabled.map((pack) => pack.filename)} strategy={verticalListSortingStrategy}>
              <div className="space-y-2.5">
                {enabled.map((pack, index) => (
                  <SortablePackRow key={pack.filename} index={index + 1} sortable={canOrder} {...rowProps(pack)} />
                ))}
              </div>
            </SortableContext>
          </DndContext>
        )}
        {disabled.length > 0 && (
          <div className="space-y-2.5">
            <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Disabled · {disabled.length}</p>
            {disabled.map((pack) => (
              <PackCard key={pack.filename} index={null} handle={null} {...rowProps(pack)} />
            ))}
          </div>
        )}
      </Modal.Body>
    </>
  );
}

function Notice({ icon, children }: { icon: string; children: string }) {
  return (
    <p className="flex items-start gap-2 rounded-control border border-line-strong bg-input px-3 py-2 text-sm text-amber">
      <Icon icon={icon} width={16} height={16} className="mt-px shrink-0" />
      {children}
    </p>
  );
}

type RowActions = Omit<PackCardProps, "index" | "handle" | "dragging" | "style" | "nodeRef">;

interface PackCardProps {
  pack: DataPack;
  index: number | null;
  handle: ReactNode;
  dragging?: boolean;
  style?: CSSProperties;
  nodeRef?: (node: HTMLElement | null) => void;
  update: ContentUpdate | undefined;
  canToggle: boolean;
  canRemove: boolean;
  canUpdate: boolean;
  confirmingRemove: boolean;
  onToggle: (enabled: boolean) => void;
  onRemove: () => void;
  onUpdate: (update: ContentUpdate) => void;
}

function SortablePackRow({ pack, index, sortable, ...actions }: Omit<RowActions, "handle"> & { index: number; sortable: boolean }) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
    id: pack.filename,
    disabled: !sortable,
  });
  const handle = (
    <button
      type="button"
      aria-label={`Move ${pack.name}`}
      disabled={!sortable}
      className="grid size-8 shrink-0 cursor-grab place-items-center rounded-control text-ink-3 transition-colors hover:bg-raised hover:text-ink-1 disabled:cursor-not-allowed disabled:opacity-40"
      {...attributes}
      {...listeners}
    >
      <Icon icon="lucide:grip-vertical" width={18} height={18} />
    </button>
  );
  return (
    <PackCard
      pack={pack}
      index={index}
      handle={handle}
      dragging={isDragging}
      nodeRef={setNodeRef}
      style={{ transform: CSS.Transform.toString(transform), transition }}
      {...actions}
    />
  );
}

function PackCard({
  pack,
  index,
  handle,
  dragging,
  style,
  nodeRef,
  update,
  canToggle,
  canRemove,
  canUpdate,
  confirmingRemove,
  onToggle,
  onRemove,
  onUpdate,
}: PackCardProps) {
  const source = pack.source ? PLATFORM_NAMES[pack.source.platform] : null;

  return (
    <div
      ref={nodeRef}
      style={style}
      className={cn(
        "flex items-center gap-3 rounded-control border bg-input/60 p-3",
        dragging ? "border-accent" : "border-line",
        !pack.enabled && "opacity-70",
      )}
    >
      {index !== null && (
        <>
          {handle}
          <span className="w-5 font-mono text-xs text-ink-3">{index}</span>
        </>
      )}
      <div className="min-w-0 flex-1 space-y-1.5">
        <p className={cn("truncate font-medium text-ink-0", !pack.enabled && "text-ink-3")}>{pack.name}</p>
        {pack.description && <p className="line-clamp-2 text-xs text-ink-3">{pack.description}</p>}
        <div className="flex flex-wrap gap-1.5">
          {source ? <Chip tone="secondary">{source}</Chip> : <Chip>Uploaded</Chip>}
          {pack.folder && <Chip>Folder</Chip>}
          {pack.pack_format !== null && <Chip>Format {pack.pack_format}</Chip>}
          <Chip>{formatBytes(pack.size)}</Chip>
          {update && (
            <Chip tone="amber" pulse>
              Update · {update.latest.version_number}
            </Chip>
          )}
        </div>
      </div>
      {update && (
        <PrimaryButton size="sm" isDisabled={!canUpdate} onPress={() => onUpdate(update)}>
          Update
        </PrimaryButton>
      )}
      <Switch isSelected={pack.enabled} isDisabled={!canToggle} onChange={onToggle}>
        <Switch.Content aria-label={pack.enabled ? `Disable ${pack.name}` : `Enable ${pack.name}`}>
          <Switch.Control>
            <Switch.Thumb />
          </Switch.Control>
        </Switch.Content>
      </Switch>
      {canRemove && (
        <GhostButton size="sm" onPress={onRemove} className={cn(confirmingRemove && "border-rose/50 text-rose")}>
          <Icon icon={confirmingRemove ? "lucide:triangle-alert" : "lucide:trash-2"} width={15} height={15} />
          {confirmingRemove ? "Confirm" : "Remove"}
        </GhostButton>
      )}
    </div>
  );
}
