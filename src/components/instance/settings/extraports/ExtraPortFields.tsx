import { ToggleButton, ToggleButtonGroup } from "@heroui/react";
import { isPortValid } from "../../create/draft";
import { FormField } from "../../FormField";
import type { PortProtocol } from "../../../../api/extraPorts";

export interface ExtraPortDraft {
  name: string;
  protocol: PortProtocol;
  port: string;
}

interface ExtraPortFieldsProps {
  draft: ExtraPortDraft;
  onChange: (draft: ExtraPortDraft) => void;
  portError?: string | null;
  portOptional?: boolean;
  isDisabled?: boolean;
}

export function draftPortError(draft: ExtraPortDraft, optional: boolean): string | null {
  if (draft.port.trim() === "") return optional ? null : "Enter a port between 1 and 65535.";
  return isPortValid(draft.port) ? null : "Enter a port between 1 and 65535.";
}

export function ExtraPortFields({ draft, onChange, portError, portOptional, isDisabled }: ExtraPortFieldsProps) {
  const set = <K extends keyof ExtraPortDraft>(key: K, value: ExtraPortDraft[K]) => onChange({ ...draft, [key]: value });
  return (
    <div className="grid grid-cols-1 gap-4 sm:grid-cols-[minmax(0,1fr)_auto_10rem] sm:items-start">
      <FormField label="Name" value={draft.name} placeholder="Voice chat" onChange={(value) => set("name", value)} isDisabled={isDisabled} />
      <div className="flex flex-col gap-1.5">
        <span className="text-sm font-medium text-ink-2">Protocol</span>
        <ToggleButtonGroup
          aria-label="Protocol"
          selectionMode="single"
          disallowEmptySelection
          isDisabled={isDisabled}
          selectedKeys={new Set([draft.protocol])}
          onSelectionChange={(keys) => {
            const next = [...keys][0];
            if (next === "tcp" || next === "udp") set("protocol", next);
          }}
          className="h-10 gap-0.5 rounded-control border border-line bg-input p-1"
        >
          {(["tcp", "udp"] as const).map((protocol) => (
            <ToggleButton
              key={protocol}
              id={protocol}
              variant="ghost"
              className="h-8 min-w-0 rounded-[9px] bg-transparent px-3 font-mono text-xs text-ink-3 transition-colors hover:bg-raised hover:text-ink-1 data-[selected=true]:bg-raised data-[selected=true]:text-ink-0"
            >
              {protocol.toUpperCase()}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
      </div>
      <FormField
        label="Port"
        type="number"
        value={draft.port}
        placeholder={portOptional ? "Next free" : undefined}
        onChange={(value) => set("port", value)}
        error={portError}
        isDisabled={isDisabled}
      />
    </div>
  );
}
