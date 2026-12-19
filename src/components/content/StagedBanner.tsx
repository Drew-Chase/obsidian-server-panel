import { Icon } from "@iconify-icon/react";
import { PrimaryButton } from "../ui/PrimaryButton";

interface StagedBannerProps {
  count: number;
  serverActive: boolean;
  canApply: boolean;
  applying: boolean;
  onApply: () => void;
}

export function StagedBanner({ count, serverActive, canApply, applying, onApply }: StagedBannerProps) {
  if (count === 0) return null;
  const changes = count === 1 ? "1 change is" : `${count} changes are`;
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-secondary/40 bg-secondary-tint px-4 py-3">
      <p className="flex min-w-0 items-center gap-2 text-sm text-ink-1">
        <Icon icon="lucide:clock" width={16} height={16} className="shrink-0 text-secondary" />
        <span className="min-w-0">
          {changes} staged.{" "}
          {serverActive
            ? "The running server keeps its current files until it restarts."
            : "They apply the next time the server starts."}
        </span>
      </p>
      {canApply && !serverActive && (
        <PrimaryButton size="sm" isDisabled={applying} onPress={onApply}>
          {applying ? "Applying…" : "Apply now"}
        </PrimaryButton>
      )}
    </div>
  );
}
