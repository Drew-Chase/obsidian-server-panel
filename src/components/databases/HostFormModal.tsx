import { Modal } from "@heroui/react";
import { useState, type FormEvent } from "react";
import { useAddDatabaseHost, useUpdateDatabaseHost, type DatabaseHost, type HostInput } from "../../api/databases";
import { FormField } from "../../pages/account/FormField";
import { errorMessage } from "../../pages/account/errorMessage";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";

const DEFAULT_PORT = "3306";

interface HostFormModalProps {
  host: DatabaseHost | null;
  onClose: () => void;
}

export function HostFormModal({ host, onClose }: HostFormModalProps) {
  const add = useAddDatabaseHost();
  const update = useUpdateDatabaseHost();
  const [name, setName] = useState(host?.name ?? "");
  const [address, setAddress] = useState(host?.host ?? "");
  const [port, setPort] = useState(String(host?.port ?? DEFAULT_PORT));
  const [username, setUsername] = useState(host?.username ?? "");
  const [password, setPassword] = useState("");
  const [publicHost, setPublicHost] = useState(host?.public_host ?? "");
  const [maxDatabases, setMaxDatabases] = useState(host?.max_databases === null || !host ? "" : String(host.max_databases));
  const [error, setError] = useState<string | null>(null);
  const busy = add.isPending || update.isPending;

  const save = () => {
    const portNumber = Number(port || DEFAULT_PORT);
    const max = maxDatabases.trim() === "" ? undefined : Number(maxDatabases);
    if (!Number.isInteger(portNumber) || portNumber < 1 || portNumber > 65535) {
      setError("The port must be a number between 1 and 65535.");
      return;
    }
    if (max !== undefined && !(Number.isInteger(max) && max >= 0)) {
      setError("The database limit must be a whole number, or blank for no limit.");
      return;
    }
    if (!host && !password) {
      setError("Enter the password of the admin account.");
      return;
    }
    setError(null);
    const input: HostInput = {
      name: name.trim(),
      host: address.trim(),
      port: portNumber,
      username: username.trim(),
      password: password || undefined,
      public_host: publicHost.trim() || undefined,
      max_databases: max,
    };
    const done = { onSuccess: onClose, onError: (failure: Error) => setError(errorMessage(failure)) };
    if (host) update.mutate({ id: host.id, input }, done);
    else add.mutate(input, done);
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="lg">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex flex-col items-start gap-1">
            <Modal.Heading className="text-lg font-semibold text-ink-0">
              {host ? `Edit ${host.name}` : "Add database host"}
            </Modal.Heading>
            <p className="text-sm text-ink-3">
              A MySQL or MariaDB server. The account needs to create databases and users and grant privileges. The panel signs
              in before saving, and stores the password encrypted.
            </p>
          </Modal.Header>
          <Modal.Body>
            <form
              className="grid grid-cols-1 gap-5 sm:grid-cols-2"
              onSubmit={(event: FormEvent) => {
                event.preventDefault();
                save();
              }}
            >
              <FormField label="Name" value={name} onChange={setName} isRequired autoFocus maxLength={64} />
              <FormField
                label="Database limit"
                inputMode="numeric"
                value={maxDatabases}
                onChange={setMaxDatabases}
                description="Across all servers. Blank for no limit."
              />
              <FormField label="Address" value={address} onChange={setAddress} isRequired autoComplete="off" placeholder="127.0.0.1" />
              <FormField label="Port" inputMode="numeric" value={port} onChange={setPort} maxLength={5} />
              <FormField label="Admin username" value={username} onChange={setUsername} isRequired autoComplete="off" />
              <FormField
                label="Admin password"
                type="password"
                value={password}
                onChange={setPassword}
                autoComplete="new-password"
                placeholder={host ? "Stored; leave blank to keep" : undefined}
              />
              <FormField
                label="Public address"
                value={publicHost}
                onChange={setPublicHost}
                autoComplete="off"
                className="sm:col-span-2"
                description="What users and their servers connect to, when it differs from the address above."
              />
              <button type="submit" hidden />
            </form>
            {error && (
              <p role="alert" className="mt-4 text-sm text-rose">
                {error}
              </p>
            )}
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            <GhostButton onPress={onClose}>Cancel</GhostButton>
            <PrimaryButton isPending={busy} isDisabled={busy} onPress={save}>
              {host ? "Save host" : "Add host"}
            </PrimaryButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
