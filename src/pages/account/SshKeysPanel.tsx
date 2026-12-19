import { Button } from "@heroui/react";
import { formatDistanceToNow } from "date-fns";
import { useState, type FormEvent } from "react";
import { useAddSshKey, useDeleteSshKey, useSshKeys } from "../../api/auth";
import { CopyButton } from "../../components/ui/CopyButton";
import { EmptyState } from "../../components/ui/EmptyState";
import { PrimaryButton } from "../../components/ui/PrimaryButton";
import { FormField as MultilineField } from "../../components/instance/FormField";
import { FormField } from "./FormField";
import { errorMessage } from "./errorMessage";
import { Feedback } from "./Feedback";

function relative(iso: string | null): string {
  return iso ? formatDistanceToNow(new Date(iso), { addSuffix: true }) : "never";
}

export function SshKeysPanel() {
  const keys = useSshKeys();
  const remove = useDeleteSshKey();

  return (
    <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
      <AddKey />
      <div>
        {keys.isPending && <div className="h-16 animate-shimmer rounded-control bg-raised" />}
        {keys.isError && <p className="text-sm text-rose">{keys.error.message}</p>}
        {keys.data?.length === 0 && (
          <EmptyState
            icon="lucide:key-square"
            title="No SSH keys"
            description="Add a public key to sign in over SFTP without a password or token."
            className="py-10"
          />
        )}
        <ul className="divide-y divide-line">
          {keys.data?.map((key) => (
            <li key={key.id} className="flex items-center justify-between gap-4 py-3">
              <div className="min-w-0 space-y-0.5">
                <p className="truncate text-sm font-medium text-ink-1">{key.name}</p>
                <p className="truncate font-mono text-[11px] text-ink-3" title={key.fingerprint}>
                  {key.fingerprint}
                </p>
                <p className="font-mono text-[11px] text-ink-3 uppercase">
                  {key.algorithm.replace(/^ssh-|^ecdsa-sha2-/, "")} · added {relative(key.created_at)} · used{" "}
                  {relative(key.last_used_at)}
                </p>
              </div>
              <div className="flex shrink-0 items-center gap-2">
                <CopyButton value={key.fingerprint} label="Fingerprint" />
                <Button
                  size="sm"
                  variant="ghost"
                  isPending={remove.isPending && remove.variables === key.id}
                  onPress={() => remove.mutate(key.id)}
                  className="rounded-control text-rose"
                >
                  Remove
                </Button>
              </div>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

function AddKey() {
  const add = useAddSshKey();
  const [name, setName] = useState("");
  const [publicKey, setPublicKey] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    setSaved(null);
    add.mutate(
      { name: name.trim(), public_key: publicKey.trim() },
      {
        onSuccess: (key) => {
          setName("");
          setPublicKey("");
          setSaved(`Added ${key.name}.`);
        },
        onError: (err) => setError(errorMessage(err)),
      },
    );
  };

  return (
    <form onSubmit={submit} className="space-y-4">
      <MultilineField
        label="Public key"
        value={publicKey}
        onChange={setPublicKey}
        multiline
        rows={4}
        placeholder="ssh-ed25519 AAAA… you@laptop"
        hint="The contents of a .pub file, for example ~/.ssh/id_ed25519.pub. Ed25519, ECDSA and RSA keys of 2048 bits or more work."
      />
      <FormField label="Name" value={name} onChange={setName} placeholder="Laptop" description="Optional. The comment in the key is used when empty." maxLength={64} />
      <Feedback error={error} saved={saved} />
      <PrimaryButton type="submit" isPending={add.isPending} isDisabled={!publicKey.trim()}>
        Add key
      </PrimaryButton>
    </form>
  );
}
