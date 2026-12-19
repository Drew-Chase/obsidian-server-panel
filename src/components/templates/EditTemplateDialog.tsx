import { Modal } from "@heroui/react";
import { useState } from "react";
import { useUpdateTemplate, type ServerTemplate } from "../../api/templates";
import { FormField } from "../instance/FormField";
import { CheckboxRow } from "../ui/CheckboxRow";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";

export function EditTemplateDialog({ template, onClose }: { template: ServerTemplate; onClose: () => void }) {
  const update = useUpdateTemplate();
  const [name, setName] = useState(template.name);
  const [description, setDescription] = useState(template.description);
  const [shared, setShared] = useState(template.shared);

  const save = () =>
    update.mutate(
      { id: template.id, patch: { name: name.trim(), description: description.trim(), shared } },
      { onSuccess: onClose },
    );

  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => !open && onClose()}>
      <Modal.Container size="md">
        <Modal.Dialog className="bg-panel text-ink-1">
          <Modal.Header>
            <Modal.Heading className="text-lg font-semibold text-ink-0">Edit template</Modal.Heading>
          </Modal.Header>
          <Modal.Body className="space-y-4">
            <FormField label="Name" value={name} onChange={setName} required />
            <FormField label="Description" value={description} onChange={setDescription} multiline rows={3} />
            <CheckboxRow isSelected={shared} onChange={setShared}>
              Share with everyone on this panel
            </CheckboxRow>
            {update.error && <p className="text-sm text-rose">{update.error.message}</p>}
          </Modal.Body>
          <Modal.Footer className="flex justify-end gap-2">
            <GhostButton onPress={onClose}>Cancel</GhostButton>
            <PrimaryButton isDisabled={name.trim() === "" || update.isPending} isPending={update.isPending} onPress={save}>
              Save
            </PrimaryButton>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  );
}
