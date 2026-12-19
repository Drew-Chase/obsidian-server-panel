import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { useNavigate } from "react-router";
import type { InstanceView } from "../../api/instances";
import { hasPermission } from "../../api/instances";
import { useUnfinishedInstall } from "../../api/modpackInstalls";
import { stoppedAt } from "../modpack/describe";
import { InstallActions } from "../modpack/InstallActions";
import { UnfinishedInstallDialog } from "../modpack/UnfinishedInstallDialog";

export function ModpackInstallNotice({ view }: { view: InstanceView }) {
  const canInstall = hasPermission(view, "content.install");
  return canInstall ? <Notice view={view} /> : null;
}

function Notice({ view }: { view: InstanceView }) {
  const install = useUnfinishedInstall(view.id);
  const navigate = useNavigate();
  const [reviewing, setReviewing] = useState(false);
  if (!install) return null;

  const stopped = install.step !== "done";
  const title = install.running
    ? "Modpack install running"
    : stopped
      ? "Modpack install stopped"
      : `${install.files.length} modpack ${install.files.length === 1 ? "file is" : "files are"} missing`;
  const detail = install.running
    ? "Files are still being written to this server. Follow its progress in Tasks."
    : stopped
      ? `The install stopped ${stoppedAt(install.step)}${install.error ? `: ${install.error}` : "."}`
      : "The server was created, but these files could not be downloaded. Retry them, or download them by hand and upload them.";

  return (
    <section role="status" className="mx-4 sm:mx-8 mt-6 flex gap-3 rounded-panel border border-amber/40 bg-amber/10 px-4 py-3">
      <Icon
        icon={install.running ? "lucide:loader-circle" : "lucide:package-x"}
        width={18}
        height={18}
        className={install.running ? "mt-0.5 shrink-0 animate-spin text-amber" : "mt-0.5 shrink-0 text-amber"}
      />
      <div className="min-w-0 flex-1 space-y-2">
        <div className="space-y-1">
          <p className="font-mono text-[11px] tracking-wider text-amber uppercase">{title}</p>
          <p className="text-sm break-words text-ink-1">{detail}</p>
        </div>
        {!install.running && (
          <InstallActions install={install} onReview={() => setReviewing(true)} onRemoved={() => navigate("/")} />
        )}
      </div>
      <UnfinishedInstallDialog
        instanceId={reviewing ? view.id : null}
        onClose={() => setReviewing(false)}
        onRemoved={() => navigate("/")}
      />
    </section>
  );
}
