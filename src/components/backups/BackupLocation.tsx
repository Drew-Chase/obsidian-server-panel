import { Link } from "react-router";
import { useCurrentUser } from "../../api/session";
import { useSettings } from "../../api/settings";
import { useVisibility } from "../../api/hosting";

export function BackupLocation() {
  const user = useCurrentUser();
  const { backupsDir } = useVisibility();
  const settings = useSettings(user.data?.is_admin === true && backupsDir);
  if (!backupsDir || !settings.data) return null;
  return (
    <p className="mb-4 flex flex-wrap items-center gap-x-2 font-mono text-xs text-ink-3">
      <span>SAVED IN</span>
      <code className="break-all text-ink-2">{settings.data.backups_dir}</code>
      {settings.data.backups_dir_source !== "env" && (
        <Link to="/settings/backups" className="text-accent hover:underline">
          CHANGE FOLDER
        </Link>
      )}
    </p>
  );
}
