import { Input, Label, TextField } from "@heroui/react";
import { useState, type FormEvent } from "react";
import { useCreateApiToken, type NewApiToken } from "../../../api/auth";
import { useInstances } from "../../../api/instances";
import { usePermissionCatalog } from "../../../api/members";
import { FormField as MultilineField } from "../../../components/instance/FormField";
import { PermissionMatrix } from "../../../components/members/PermissionMatrix";
import { OptionSelect, type SelectOption } from "../../../components/runtime/OptionSelect";
import { CheckboxRow } from "../../../components/ui/CheckboxRow";
import { PrimaryButton } from "../../../components/ui/PrimaryButton";
import { SwitchGroup, SwitchRow } from "../../../components/ui/SwitchRow";
import { Feedback } from "../Feedback";
import { FormField } from "../FormField";
import { errorMessage } from "../errorMessage";
import { CUSTOM_EXPIRY, EMPTY_DRAFT, NEVER_EXPIRES, draftProblem, toRequest, type TokenDraft } from "./tokenDraft";

const EXPIRY_OPTIONS: SelectOption[] = [
  { id: "30", label: "30 days" },
  { id: "90", label: "90 days" },
  { id: "365", label: "1 year" },
  { id: CUSTOM_EXPIRY, label: "On a date" },
  { id: NEVER_EXPIRES, label: "Never expires" },
];

export function CreateTokenForm({ onCreated }: { onCreated: (token: NewApiToken) => void }) {
  const create = useCreateApiToken();
  const [draft, setDraft] = useState<TokenDraft>(EMPTY_DRAFT);
  const [error, setError] = useState<string | null>(null);
  const edit = (patch: Partial<TokenDraft>) => setDraft((current) => ({ ...current, ...patch }));
  const problem = draftProblem(draft);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (problem) return;
    setError(null);
    create.mutate(toRequest(draft), {
      onSuccess: (token) => {
        setDraft(EMPTY_DRAFT);
        onCreated(token);
      },
      onError: (err) => setError(errorMessage(err)),
    });
  };

  return (
    <form onSubmit={submit} className="space-y-4">
      <FormField label="Token name" value={draft.name} onChange={(name) => edit({ name })} placeholder="backup-script" maxLength={64} isRequired />
      <div className="flex flex-wrap items-end gap-4">
        <OptionSelect
          label="Expires"
          options={EXPIRY_OPTIONS}
          value={draft.expiry}
          onChange={(expiry) => expiry && edit({ expiry })}
          className="min-w-44 flex-1"
        />
        {draft.expiry === CUSTOM_EXPIRY && (
          <TextField value={draft.customDate} onChange={(customDate: string) => edit({ customDate })} className="flex min-w-44 flex-1 flex-col gap-1.5">
            <Label className="text-sm font-medium text-ink-2">Expiry date</Label>
            <Input type="date" className="rounded-control border border-line bg-input text-ink-0 focus:border-accent" />
          </TextField>
        )}
      </div>
      <SwitchGroup>
        <SwitchRow
          label="Only some servers"
          description="The token can't reach other servers, manage your account or create servers."
          isSelected={draft.limitServers}
          onChange={(limitServers) => edit({ limitServers })}
        />
        {draft.limitServers && <ServerPicker value={draft.instanceIds} onChange={(instanceIds) => edit({ instanceIds })} />}
        <SwitchRow
          label="Only some permissions"
          description="Never more than you hold yourself. The token also can't manage your account or create servers."
          isSelected={draft.limitPermissions}
          onChange={(limitPermissions) => edit({ limitPermissions })}
        />
        {draft.limitPermissions && <PermissionPicker value={draft.permissions} onChange={(permissions) => edit({ permissions })} />}
      </SwitchGroup>
      <MultilineField
        label="Allowed addresses"
        value={draft.allowedIps}
        onChange={(allowedIps) => edit({ allowedIps })}
        multiline
        rows={2}
        placeholder={"203.0.113.0/24\n2001:db8::1"}
        hint="IP addresses or CIDR ranges, one per line. Leave empty to allow any address."
      />
      <Feedback error={error} saved={null} />
      <PrimaryButton type="submit" isPending={create.isPending} isDisabled={Boolean(problem)}>
        Create token
      </PrimaryButton>
      {problem && draft.name.trim() && <p className="text-xs text-ink-3">{problem}</p>}
    </form>
  );
}

function ServerPicker({ value, onChange }: { value: number[]; onChange: (next: number[]) => void }) {
  const instances = useInstances();
  const selected = new Set(value);
  const toggle = (id: number, on: boolean) => onChange(on ? [...value, id] : value.filter((existing) => existing !== id));

  if (instances.isPending) return <div className="my-3 h-10 animate-shimmer rounded-control bg-raised" />;
  if (instances.isError) return <p className="py-3 text-sm text-rose">{instances.error.message}</p>;
  if (instances.data.length === 0) return <p className="py-3 text-sm text-ink-3">You have no servers to pick from yet.</p>;
  return (
    <ul className="max-h-48 divide-y divide-line overflow-y-auto pr-4">
      {instances.data.map((instance) => (
        <li key={instance.id} className="py-2.5">
          <CheckboxRow isSelected={selected.has(instance.id)} onChange={(on) => toggle(instance.id, on)}>
            {instance.name}
          </CheckboxRow>
        </li>
      ))}
    </ul>
  );
}

function PermissionPicker({ value, onChange }: { value: string[]; onChange: (next: string[]) => void }) {
  const catalog = usePermissionCatalog();
  if (catalog.isPending) return <div className="my-3 h-24 animate-shimmer rounded-control bg-raised" />;
  if (catalog.isError) return <p className="py-3 text-sm text-rose">{catalog.error.message}</p>;
  return (
    <div className="py-3">
      <PermissionMatrix catalog={catalog.data.permissions} value={value} onChange={onChange} />
    </div>
  );
}
