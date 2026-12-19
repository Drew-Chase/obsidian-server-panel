import { FormField } from "../../pages/account/FormField";
import type { ResourceLimitsDraft } from "./limits";

interface ResourceLimitFieldsProps {
  draft: ResourceLimitsDraft;
  onChange: (draft: ResourceLimitsDraft) => void;
  isDisabled?: boolean;
  memoryDescription: string;
  diskDescription: string;
}

export function ResourceLimitFields({ draft, onChange, isDisabled, memoryDescription, diskDescription }: ResourceLimitFieldsProps) {
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <FormField
        label="Memory limit (MB)"
        inputMode="numeric"
        value={draft.memoryMb}
        onChange={(memoryMb) => onChange({ ...draft, memoryMb })}
        placeholder="Unlimited"
        isDisabled={isDisabled}
        description={memoryDescription}
      />
      <FormField
        label="Disk limit (GB)"
        inputMode="numeric"
        value={draft.diskGb}
        onChange={(diskGb) => onChange({ ...draft, diskGb })}
        placeholder="Unlimited"
        isDisabled={isDisabled}
        description={diskDescription}
      />
    </div>
  );
}
