import { Switch, cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import copyToClipboard from "copy-to-clipboard";
import type { ContentUpdate, InstalledContent } from "../../api/content";
import { contentIconUrl } from "../../api/content";
import { ContextMenu, MenuButton, type MenuAction } from "../ui/ContextMenu";
import { Chip } from "../ui/Chip";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";
import { stopRowClick } from "../ui/openUnlessInteractive";
import { useContextMenu } from "../ui/useContextMenu";
import { PLATFORM_NAMES, plainFilename } from "./meta";
import { ProjectIcon } from "./ProjectIcon";
import type { RelationsTab } from "./RelationsModal";

interface InstalledRowProps {
  item: InstalledContent;
  update: ContentUpdate | undefined;
  busy: boolean;
  confirmingRemove: boolean;
  onToggle: (enabled: boolean) => void;
  onApplyUpdate: (update: ContentUpdate) => void;
  onRemove: () => void;
  onRelations: (tab: RelationsTab) => void;
  onAssociate: () => void;
  onSwitchVersion: () => void;
  onUndo: () => void;
  onTogglePin: () => void;
}

function undoLabel(item: InstalledContent): string | null {
  if (item.staged) return item.staged.revert ? "Cancel staged undo" : "Cancel staged update";
  if (item.previous) return `Undo update (back to ${plainFilename(item.previous.filename)})`;
  return null;
}

export function InstalledRow({
  item,
  update,
  busy,
  confirmingRemove,
  onToggle,
  onApplyUpdate,
  onRemove,
  onRelations,
  onAssociate,
  onSwitchVersion,
  onUndo,
  onTogglePin,
}: InstalledRowProps) {
  const filename = plainFilename(item.filename);
  const title = item.name ?? filename;
  const menu = useContextMenu();
  const undo = undoLabel(item);
  const linked = item.platform !== null && item.project_id !== null;

  const actions: MenuAction[] = [
    {
      key: "toggle",
      label: item.enabled ? "Disable" : "Enable",
      icon: item.enabled ? "lucide:pause" : "lucide:play",
      run: () => onToggle(!item.enabled),
    },
    ...(update
      ? [
          {
            key: "update",
            label: `Update to ${update.latest.version_number}`,
            icon: "lucide:arrow-up-circle",
            run: () => onApplyUpdate(update),
          },
        ]
      : []),
    ...(undo ? [{ key: "undo", label: undo, icon: "lucide:undo-2", run: onUndo }] : []),
    ...(linked
      ? [
          { key: "versions", label: "Switch version…", icon: "lucide:history", run: onSwitchVersion },
          {
            key: "pin",
            label: item.pinned ? "Unpin version" : "Pin this version",
            icon: item.pinned ? "lucide:pin-off" : "lucide:pin",
            run: onTogglePin,
          },
        ]
      : []),
    { key: "dependencies", label: "Show dependencies", icon: "lucide:list-tree", run: () => onRelations("dependencies") },
    { key: "dependents", label: "Show dependents", icon: "lucide:network", run: () => onRelations("dependents") },
    { key: "associate", label: "Associate with…", icon: "lucide:link", run: onAssociate },
    { key: "copy", label: "Copy filename", icon: "lucide:copy", run: () => void copyToClipboard(filename, { fallbackToPrompt: true }) },
    {
      key: "remove",
      label: confirmingRemove ? "Confirm remove" : "Remove",
      icon: "lucide:trash-2",
      danger: true,
      run: onRemove,
    },
  ];

  return (
    <div
      onClick={(event) => menu.openAt(event.clientX, event.clientY)}
      onContextMenu={(event) => {
        event.preventDefault();
        menu.openAt(event.clientX, event.clientY);
      }}
      className="flex min-w-0 cursor-pointer flex-wrap items-center gap-3 rounded-panel border border-line bg-panel p-3.5 transition hover:border-line-strong hover:bg-raised sm:gap-4"
    >
      <ProjectIcon src={contentIconUrl(item.instance_id, item.id)} alt="" className="size-12" />
      <div className="min-w-0 flex-1 basis-56 space-y-1">
        <p className={cn("truncate font-medium text-ink-0", !item.enabled && "text-ink-3 line-through")}>{title}</p>
        {item.name && <p className="truncate font-mono text-[11px] text-ink-3">{filename}</p>}
        <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
          <Chip>{item.kind === "plugin" ? "Plugin" : item.kind === "datapack" ? "Data pack" : "Mod"}</Chip>
          {item.platform !== null ? (
            <Chip tone="secondary">{PLATFORM_NAMES[item.platform]}</Chip>
          ) : (
            <Chip tone="amber">Not linked</Chip>
          )}
          {item.pinned && (
            <Chip tone="accent">
              <Icon icon="lucide:pin" width={11} height={11} />
              Pinned
            </Chip>
          )}
          {item.staged && (
            <Chip tone="secondary" pulse>
              {item.staged.revert ? "Undo" : "Update"} at restart · {plainFilename(item.staged.filename)}
            </Chip>
          )}
          {update && (
            <Chip tone="amber" pulse>
              Update · {update.latest.version_number}
              {update.latest.channel !== "release" && ` · ${update.latest.channel}`}
            </Chip>
          )}
        </div>
      </div>
      <div className="flex max-w-full flex-wrap items-center gap-2 sm:gap-3" onClick={stopRowClick}>
        {update && (
          <PrimaryButton size="sm" isDisabled={busy} onPress={() => onApplyUpdate(update)}>
            Update
          </PrimaryButton>
        )}
        {item.staged && (
          <GhostButton size="sm" isDisabled={busy} onPress={onUndo}>
            <Icon icon="lucide:undo-2" width={15} height={15} />
            Cancel
          </GhostButton>
        )}
        <Switch isSelected={item.enabled} isDisabled={busy} onChange={onToggle}>
          <Switch.Content aria-label={item.enabled ? "Disable" : "Enable"}>
            <Switch.Control>
              <Switch.Thumb />
            </Switch.Control>
          </Switch.Content>
        </Switch>
        <GhostButton
          size="sm"
          isDisabled={busy}
          onPress={onRemove}
          className={cn(confirmingRemove && "border-rose/50 text-rose")}
        >
          <Icon icon={confirmingRemove ? "lucide:triangle-alert" : "lucide:trash-2"} width={15} height={15} />
          {confirmingRemove ? "Confirm" : "Remove"}
        </GhostButton>
        <MenuButton label={`${title} actions`} onOpen={menu.openAt} />
      </div>
      {menu.menu && (
        <span onClick={stopRowClick}>
          <ContextMenu
            x={menu.menu.x}
            y={menu.menu.y}
            label={`${title} actions`}
            actions={actions}
            onClose={menu.close}
          />
        </span>
      )}
    </div>
  );
}
