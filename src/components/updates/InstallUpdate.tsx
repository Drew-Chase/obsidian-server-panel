import { useEffect, useState } from "react";
import { panelStart, useApplyUpdate, useCheckUpdates, waitForPanel } from "../../api/updates";
import { Feedback } from "../../pages/account/Feedback";
import { errorMessage } from "../../pages/account/errorMessage";
import { ConfirmDialog } from "../files/ConfirmDialog";
import { PrimaryButton } from "../ui/PrimaryButton";

const RESTART_TIMEOUT_MESSAGE = "The panel did not come back within 60 seconds. Refresh the page to check the version.";

/** Downloads the release, restarts the panel in place and reloads the page once it is back. */
export function InstallUpdate({ version }: { version: string | null }) {
  const apply = useApplyUpdate();
  const check = useCheckUpdates();
  const [confirming, setConfirming] = useState(false);
  const [restartFrom, setRestartFrom] = useState<string | null>(null);
  const [restartTimedOut, setRestartTimedOut] = useState(false);
  const restarting = restartFrom !== null && !restartTimedOut;

  useEffect(() => {
    if (restartFrom === null) return;
    let active = true;
    waitForPanel(restartFrom).then((back) => {
      if (!active) return;
      if (back) window.location.reload();
      else setRestartTimedOut(true);
    });
    return () => {
      active = false;
    };
  }, [restartFrom]);

  const install = async () => {
    const start = await panelStart();
    const result = await apply.mutateAsync();
    if (result.restarting) setRestartFrom(start);
    else check.mutate();
  };

  return (
    <div className="flex flex-col gap-3">
      <Feedback
        error={restartTimedOut ? RESTART_TIMEOUT_MESSAGE : check.error ? errorMessage(check.error) : null}
        saved={restarting ? "Update installed. Restarting the panel…" : null}
      />
      <div>
        <PrimaryButton isDisabled={restarting || apply.isPending} onPress={() => setConfirming(true)}>
          Install update
        </PrimaryButton>
      </div>
      {confirming && (
        <ConfirmDialog
          title={`Install ${version ? `v${version}` : "update"}?`}
          description="The panel restarts to finish the update. Running Minecraft servers keep running because they live in detached runners."
          confirmLabel="Install update"
          onConfirm={install}
          onClose={() => setConfirming(false)}
        />
      )}
    </div>
  );
}
