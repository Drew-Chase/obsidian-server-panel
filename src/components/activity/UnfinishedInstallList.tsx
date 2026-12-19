import { Icon } from "@iconify-icon/react";
import { Link } from "react-router";
import { useUnfinishedInstalls, type UnfinishedInstall } from "../../api/modpackInstalls";
import { installStatus, stoppedAt } from "../modpack/describe";
import { InstallActions } from "../modpack/InstallActions";
import { Chip } from "../ui/Chip";

interface UnfinishedInstallListProps {
  onReview: (instanceId: number) => void;
  onNavigate: () => void;
}

export function UnfinishedInstallList({ onReview, onNavigate }: UnfinishedInstallListProps) {
  const installs = useUnfinishedInstalls();
  const list = installs.data ?? [];
  if (list.length === 0) return null;

  return (
    <section aria-label="Unfinished modpack installs" className="border-b border-line">
      <h3 className="px-4 pt-3 font-mono text-[10px] tracking-wider text-ink-3 uppercase">Unfinished installs</h3>
      <ul>
        {list.map((install) => (
          <li key={install.instance_id} className="border-b border-line p-4 last:border-b-0">
            <InstallCard install={install} onReview={() => onReview(install.instance_id)} onNavigate={onNavigate} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function InstallCard({ install, onReview, onNavigate }: { install: UnfinishedInstall; onReview: () => void; onNavigate: () => void }) {
  const status = installStatus(install);
  const detail =
    install.step === "done"
      ? "Finished with files missing."
      : `Stopped ${stoppedAt(install.step)}${install.error ? `: ${install.error}` : "."}`;

  return (
    <article className="flex gap-3">
      <span className="grid size-8 shrink-0 place-items-center rounded-control bg-amber/12 text-amber">
        <Icon icon="lucide:package-x" width={16} height={16} />
      </span>
      <div className="min-w-0 flex-1 space-y-2">
        <header className="flex items-start justify-between gap-2">
          <div className="min-w-0 space-y-1.5">
            <h4 className="truncate text-sm font-semibold text-ink-0">{install.instance_name}</h4>
            <Chip tone={status.tone} pulse={install.running}>
              {status.label}
            </Chip>
          </div>
          <Link
            to={`/instances/${install.instance_id}`}
            onClick={onNavigate}
            className="shrink-0 rounded-control px-2 py-1 text-xs font-medium text-accent hover:bg-accent-tint"
          >
            Open
          </Link>
        </header>
        {!install.running && <p className="text-xs break-words text-ink-2">{detail}</p>}
        {!install.running && <InstallActions install={install} onReview={onReview} />}
      </div>
    </article>
  );
}
