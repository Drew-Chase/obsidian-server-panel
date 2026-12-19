import { Icon } from "@iconify-icon/react";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useDeleteInstance } from "../../api/instances";
import { isStopped, unfinishedInstallsKey, useForgetInstall, useResumeInstall, type UnfinishedInstall } from "../../api/modpackInstalls";
import { useCurrentUser } from "../../api/session";
import { GhostButton } from "../ui/GhostButton";
import { PrimaryButton } from "../ui/PrimaryButton";

interface InstallActionsProps {
  install: UnfinishedInstall;
  /** Shown when files are missing, to list them. */
  onReview?: () => void;
  /** Offer to stop tracking the install and keep the server as it is. */
  showKeep?: boolean;
  onRemoved?: () => void;
  size?: "sm" | "md";
}

export function InstallActions({ install, onReview, showKeep, onRemoved, size = "sm" }: InstallActionsProps) {
  const queryClient = useQueryClient();
  const me = useCurrentUser();
  const resume = useResumeInstall();
  const forget = useForgetInstall();
  const remove = useDeleteInstance(install.instance_id);
  const [confirming, setConfirming] = useState(false);
  const canRemove = me.data !== undefined && (me.data.is_admin || me.data.id === install.owner_id);
  const stopped = isStopped(install);
  const busy = install.running || resume.isPending || remove.isPending || forget.isPending;
  const error = resume.error ?? remove.error ?? forget.error;

  const removeServer = () =>
    remove.mutate("keep", {
      onSuccess: () => {
        void queryClient.invalidateQueries({ queryKey: unfinishedInstallsKey });
        onRemoved?.();
      },
    });

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        {stopped && install.resumable && (
          <PrimaryButton
            size={size}
            isDisabled={busy}
            isPending={resume.isPending}
            onPress={() => resume.mutate({ instanceId: install.instance_id })}
          >
            <Icon icon="lucide:play" width={14} height={14} />
            Resume
          </PrimaryButton>
        )}
        {onReview && install.files.length > 0 && (
          <GhostButton size={size} onPress={onReview}>
            <Icon icon="lucide:list-checks" width={14} height={14} />
            {install.files.length} missing {install.files.length === 1 ? "file" : "files"}
          </GhostButton>
        )}
        {showKeep && (
          <GhostButton size={size} isDisabled={busy} onPress={() => forget.mutate(install.instance_id)}>
            Keep as is
          </GhostButton>
        )}
        {canRemove && !confirming && (
          <GhostButton size={size} isDisabled={busy} className="border-rose/40 text-rose" onPress={() => setConfirming(true)}>
            Remove server
          </GhostButton>
        )}
        {canRemove && confirming && (
          <>
            <GhostButton
              size={size}
              isDisabled={busy}
              className="border-rose/60 bg-rose/10 text-rose"
              onPress={removeServer}
            >
              {remove.isPending ? "Removing…" : "Delete server and files"}
            </GhostButton>
            <GhostButton size={size} isDisabled={remove.isPending} onPress={() => setConfirming(false)}>
              Cancel
            </GhostButton>
          </>
        )}
      </div>
      {error && <p className="text-xs text-rose">{error.message}</p>}
    </div>
  );
}
