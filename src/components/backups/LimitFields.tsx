import { FormField } from "../../pages/account/FormField";
import type { LimitsDraft } from "./limits";

interface LimitFieldsProps {
  draft: LimitsDraft;
  onChange: (draft: LimitsDraft) => void;
  isDisabled?: boolean;
  countDescription?: string;
  sizeDescription?: string;
}

export function LimitFields({ draft, onChange, isDisabled, countDescription, sizeDescription }: LimitFieldsProps) {
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <FormField
        label="Most backups"
        inputMode="numeric"
        value={draft.count}
        onChange={(count) => onChange({ ...draft, count })}
        placeholder="Unlimited"
        isDisabled={isDisabled}
        description={countDescription}
      />
      <FormField
        label="Most storage (GB)"
        inputMode="numeric"
        value={draft.gigabytes}
        onChange={(gigabytes) => onChange({ ...draft, gigabytes })}
        placeholder="Unlimited"
        isDisabled={isDisabled}
        description={sizeDescription}
      />
    </div>
  );
}
