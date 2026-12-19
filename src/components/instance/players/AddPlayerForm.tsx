import { useState, type FormEvent } from "react";
import { usePlayerLookup, type PlayerAction, type UuidSource } from "../../../api/instances";
import { FormField } from "../FormField";
import { GhostButton } from "../../ui/GhostButton";

const QUICK_ACTIONS: { action: PlayerAction; label: string }[] = [
  { action: "whitelist", label: "Whitelist" },
  { action: "op", label: "Op" },
];

const SOURCE_LABEL: Record<UuidSource, string> = {
  usercache: "from the server's user cache",
  mojang: "from Mojang",
  offline: "derived for this offline-mode server",
};

interface AddPlayerFormProps {
  instanceId: number;
  disabled: boolean;
  onAction: (name: string, action: PlayerAction) => void;
  onBan: (name: string) => void;
  /** Bedrock players are gamertags: no Mojang lookup and no bans. */
  bedrock?: boolean;
}

export function AddPlayerForm({ instanceId, disabled, onAction, onBan, bedrock = false }: AddPlayerFormProps) {
  const [name, setName] = useState("");
  const lookup = usePlayerLookup(instanceId);
  const trimmed = name.trim();

  const change = (value: string) => {
    setName(value);
    lookup.reset();
  };

  const run = (action: PlayerAction) => {
    if (!trimmed) return;
    onAction(trimmed, action);
    change("");
  };

  const ban = () => {
    if (!trimmed) return;
    onBan(trimmed);
    change("");
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    run("whitelist");
  };

  return (
    <form className="flex flex-col gap-3" onSubmit={submit}>
      <div className="flex flex-wrap items-end gap-3">
        <FormField
          label={bedrock ? "Gamertag or Xbox user id" : "Player name"}
          value={name}
          onChange={change}
          placeholder={bedrock ? "Gamertag" : "Player name"}
          className="min-w-56 flex-1"
        />
        <div className="flex flex-wrap gap-2">
          {!bedrock && (
            <GhostButton isDisabled={disabled || lookup.isPending || !trimmed} onPress={() => lookup.mutate(trimmed)}>
              Look up
            </GhostButton>
          )}
          {QUICK_ACTIONS.map(({ action, label }) => (
            <GhostButton key={action} isDisabled={disabled || !trimmed} onPress={() => run(action)}>
              {bedrock && action === "whitelist" ? "Allow" : label}
            </GhostButton>
          ))}
          {!bedrock && (
            <GhostButton isDisabled={disabled || !trimmed} onPress={ban} className="text-rose">
              Ban
            </GhostButton>
          )}
        </div>
      </div>
      {lookup.data && (
        <p className="break-all text-xs text-ink-2">
          <span className="font-semibold text-ink-0">{lookup.data.name}</span>{" "}
          <span className="font-mono text-ink-3">{lookup.data.uuid}</span> · {SOURCE_LABEL[lookup.data.source]}
        </p>
      )}
      {lookup.error && <p className="text-xs text-rose">{lookup.error.message}</p>}
    </form>
  );
}
