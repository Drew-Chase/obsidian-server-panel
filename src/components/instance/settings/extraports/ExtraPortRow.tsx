import { Switch, cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { protocolLabel, useRemoveExtraPort, useUpdateExtraPort, type ExtraPort, type ExtraPortUpdate } from "../../../../api/extraPorts";
import { rangeError, type PortOverview } from "../../../../api/ports";
import { Chip } from "../../../ui/Chip";
import { GhostButton } from "../../../ui/GhostButton";
import { PrimaryButton } from "../../../ui/PrimaryButton";
import { StatusDot } from "../../../ui/StatusDot";
import { ExtraPortFields, draftPortError, type ExtraPortDraft } from "./ExtraPortFields";
import { useVisibility } from "../../../../api/hosting";

interface ExtraPortRowProps {
  instanceId: number;
  port: ExtraPort;
  canEdit: boolean;
  overview: PortOverview | undefined;
}

function changes(port: ExtraPort, draft: ExtraPortDraft): ExtraPortUpdate {
  const update: ExtraPortUpdate = {};
  const name = draft.name.trim();
  if (name !== port.name) update.name = name;
  if (draft.protocol !== port.protocol) update.protocol = draft.protocol;
  if (Number(draft.port) !== port.port) update.port = Number(draft.port);
  return update;
}

function Forwarding({ port }: { port: ExtraPort }) {
  if (!port.upnp) return <span className="text-ink-4">Not forwarded</span>;
  if (port.status.mapped && port.status.external_ip) {
    return (
      <span className="flex items-center gap-1.5 text-ink-2">
        <StatusDot tone="green" pulse />
        {port.status.external_ip}:{port.status.external_port}
      </span>
    );
  }
  if (port.status.error) return <span className="block truncate text-amber" title={port.status.error}>Retrying: {port.status.error}</span>;
  return <span className="text-ink-3">Forwarded while running</span>;
}

export function ExtraPortRow({ instanceId, port, canEdit, overview }: ExtraPortRowProps) {
  const update = useUpdateExtraPort(instanceId);
  const remove = useRemoveExtraPort(instanceId);
  const [editing, setEditing] = useState<ExtraPortDraft | null>(null);
  const [confirmingRemove, setConfirmingRemove] = useState(false);
  const { upnp } = useVisibility();
  const busy = update.isPending || remove.isPending;
  const error = update.error ?? remove.error;

  if (editing) {
    const patch = changes(port, editing);
    const portError = draftPortError(editing, false) ?? (patch.port === undefined ? null : rangeError(Number(editing.port), overview));
    const valid = editing.name.trim().length > 0 && !portError;
    const save = () => {
      if (Object.keys(patch).length === 0) return setEditing(null);
      update.mutate({ portId: port.id, update: patch }, { onSuccess: () => setEditing(null) });
    };
    return (
      <li className="space-y-3 py-3.5">
        <ExtraPortFields draft={editing} onChange={setEditing} portError={portError} isDisabled={busy} />
        <div className="flex items-center justify-end gap-2">
          {error && <p className="mr-auto text-sm text-rose">{error.message}</p>}
          <GhostButton size="sm" isDisabled={busy} onPress={() => setEditing(null)}>
            Cancel
          </GhostButton>
          <PrimaryButton size="sm" isPending={update.isPending} isDisabled={!valid} onPress={save}>
            Save
          </PrimaryButton>
        </div>
      </li>
    );
  }

  const onRemove = () => {
    if (!confirmingRemove) return setConfirmingRemove(true);
    remove.mutate(port.id, { onSettled: () => setConfirmingRemove(false) });
  };

  return (
    <li className="space-y-1.5 py-3.5">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <div className="flex min-w-0 flex-1 items-center gap-2.5">
          <span className="truncate text-sm font-medium text-ink-1">{port.name}</span>
          <Chip tone={port.protocol === "udp" ? "secondary" : "neutral"}>{protocolLabel(port.protocol)}</Chip>
          <span className="font-mono text-sm text-ink-1">{port.port}</span>
        </div>
        {upnp && (
          <span className="text-xs">
            <Forwarding port={port} />
          </span>
        )}
        {canEdit && (
          <div className="flex items-center gap-2">
            {upnp && (
              <Switch
                isSelected={port.upnp}
                isDisabled={busy}
                onChange={(forward) => update.mutate({ portId: port.id, update: { upnp: forward } })}
              >
                <Switch.Content aria-label={`Forward ${port.name} with UPnP`}>
                  <Switch.Control>
                    <Switch.Thumb />
                  </Switch.Control>
                </Switch.Content>
              </Switch>
            )}
            <GhostButton
              size="sm"
              isIconOnly
              aria-label={`Edit ${port.name}`}
              isDisabled={busy}
              onPress={() => setEditing({ name: port.name, protocol: port.protocol, port: String(port.port) })}
            >
              <Icon icon="lucide:pencil" width={15} height={15} />
            </GhostButton>
            <GhostButton size="sm" isDisabled={busy} onPress={onRemove} className={cn(confirmingRemove && "border-rose/50 text-rose")}>
              <Icon icon={confirmingRemove ? "lucide:triangle-alert" : "lucide:trash-2"} width={15} height={15} />
              {confirmingRemove ? "Confirm" : "Release"}
            </GhostButton>
          </div>
        )}
      </div>
      {port.conflict && <p className="text-xs text-amber">{port.conflict}</p>}
      {error && <p className="text-xs text-rose">{error.message}</p>}
    </li>
  );
}
