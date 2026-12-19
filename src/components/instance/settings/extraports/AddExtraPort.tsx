import { Button } from "@heroui/react";
import { useState, type FormEvent } from "react";
import { EXTRA_PORT_PRESETS, useAddExtraPort, type ExtraPortPreset } from "../../../../api/extraPorts";
import { rangeError, type PortOverview } from "../../../../api/ports";
import { CheckboxRow } from "../../../ui/CheckboxRow";
import { PrimaryButton } from "../../../ui/PrimaryButton";
import { ExtraPortFields, draftPortError, type ExtraPortDraft } from "./ExtraPortFields";

interface AddExtraPortProps {
  instanceId: number;
  upnpDefault: boolean;
  showUpnp: boolean;
  overview: PortOverview | undefined;
  takenNames: string[];
}

const EMPTY: ExtraPortDraft = { name: "", protocol: "udp", port: "" };

export function AddExtraPort({ instanceId, upnpDefault, showUpnp, overview, takenNames }: AddExtraPortProps) {
  const [draft, setDraft] = useState(EMPTY);
  const [upnp, setUpnp] = useState(upnpDefault);
  const add = useAddExtraPort(instanceId);
  const name = draft.name.trim();
  const portError = draftPortError(draft, true) ?? (draft.port.trim() === "" ? null : rangeError(Number(draft.port), overview));
  const nameTaken = takenNames.some((taken) => taken.toLowerCase() === name.toLowerCase());
  const valid = name.length > 0 && !nameTaken && !portError;

  const applyPreset = (preset: ExtraPortPreset) => {
    const held = overview?.used.some((used) => used.port === preset.port && used.protocol === preset.protocol);
    const fits = !held && rangeError(preset.port, overview) === null;
    setDraft({ name: preset.name, protocol: preset.protocol, port: fits ? String(preset.port) : "" });
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!valid) return;
    const port = draft.port.trim() === "" ? undefined : Number(draft.port);
    add.mutate(
      { name, protocol: draft.protocol, port, upnp: showUpnp && upnp },
      {
        onSuccess: () => setDraft(EMPTY),
      },
    );
  };

  return (
    <form onSubmit={submit} className="space-y-4 rounded-control border border-line bg-input/40 p-4">
      <div className="flex flex-wrap items-center gap-1.5">
        <span className="mr-1 font-mono text-[11px] tracking-wider text-ink-3 uppercase">Common</span>
        {EXTRA_PORT_PRESETS.filter((preset) => !takenNames.some((taken) => taken.toLowerCase() === preset.name.toLowerCase())).map(
          (preset) => (
            <Button
              key={preset.name}
              size="sm"
              variant="ghost"
              onPress={() => applyPreset(preset)}
              className="h-7 rounded-control border border-line-strong px-2 text-xs text-ink-1"
            >
              {preset.name}
              <span className="font-mono text-[10px] text-ink-3 uppercase">{preset.protocol}</span>
            </Button>
          ),
        )}
      </div>
      <ExtraPortFields
        draft={draft}
        onChange={setDraft}
        portOptional
        portError={portError}
        isDisabled={add.isPending}
      />
      {nameTaken && <p className="text-xs text-rose">This server already has a port with that name.</p>}
      {showUpnp && (
        <CheckboxRow isSelected={upnp} onChange={setUpnp} isDisabled={add.isPending}>
          Forward it with UPnP while the server runs
        </CheckboxRow>
      )}
      <div className="flex items-center justify-between gap-3">
        {add.error ? <p className="text-sm text-rose">{add.error.message}</p> : <p className="text-xs text-ink-3">Leave the port empty to get the next free one.</p>}
        <PrimaryButton type="submit" isPending={add.isPending} isDisabled={!valid}>
          Reserve port
        </PrimaryButton>
      </div>
    </form>
  );
}
