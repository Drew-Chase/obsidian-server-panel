import { Modal } from "@heroui/react";
import { useState, type FormEvent } from "react";
import { useCreateDatabase, type HostOption } from "../../api/databases";
import { FormField } from "../../pages/account/FormField";
import { errorMessage } from "../../pages/account/errorMessage";
import { OptionSelect } from "../runtime/OptionSelect";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";

const NAME_PATTERN = /^[A-Za-z0-9_]{1,40}$/;

interface CreateDatabaseModalProps {
  instanceId: number;
  hosts: HostOption[];
  onClose: () => void;
}

export function CreateDatabaseModal({ instanceId, hosts, onClose }: CreateDatabaseModalProps) {
  const create = useCreateDatabase(instanceId);
  const open = hosts.filter((host) => host.available);
  const [hostId, setHostId] = useState<string | null>(open[0] ? String(open[0].id) : null);
  const [name, setName] = useState("");
  const [remote, setRemote] = useState("%");
  const [error, setError] = useState<string | null>(null);
  const preview = `s${instanceId}_${name.trim().toLowerCase() || "name"}`;

  const submit = () => {
    if (!hostId) {
      setError("Pick a host.");
      return;
    }
    if (!NAME_PATTERN.test(name.trim())) {
      setError("Use 1 to 40 letters, digits or underscores.");
      return;
    }
    setError(null);
    create.mutate(
      { host_id: Number(hostId), name: name.trim(), remote: remote.trim() || undefined },
      { onSuccess: onClose, onError: (failure) => setError(errorMessage(failure)) },
    );
  };

  return (
    <Modal.Backdrop isOpen onOpenChange={(isOpen) => !isOpen && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header className="flex flex-col items-start gap-1">
            <Modal.Heading className="text-lg font-semibold text-ink-0">New database</Modal.Heading>
            <p className="text-sm text-ink-3">A database and an account with full access to it. The password is generated.</p>
          </Modal.Header>
          <Modal.Body>
            <form
              className="space-y-5"
              onSubmit={(event: FormEvent) => {
                event.preventDefault();
                submit();
              }}
            >
              <OptionSelect
                label="Host"
                options={open.map((host) => ({ id: String(host.id), label: `${host.name} (${host.address}:${host.port})` }))}
                value={hostId}
                onChange={setHostId}
                placeholder="Pick a host"
              />
              <FormField
                label="Name"
                value={name}
                onChange={setName}
                autoFocus
                maxLength={40}
                placeholder="luckperms"
                description={`Created as ${preview}`}
              />
              <FormField
                label="Connections from"
                value={remote}
                onChange={setRemote}
                autoComplete="off"
                description="% allows any address. Use your server's address to allow only it."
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
            <PrimaryButton isPending={create.isPending} isDisabled={create.isPending || !hostId} onPress={submit}>
              Create database
            </PrimaryButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
