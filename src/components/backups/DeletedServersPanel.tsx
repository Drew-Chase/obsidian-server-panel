import { useDeletedServers } from "../../api/backups";
import { Panel } from "../ui/Panel";
import { DeletedServerList } from "./DeletedServerList";
import { deletedUsage, formatBytes } from "./format";

export function DeletedServersPanel() {
  const deleted = useDeletedServers();
  const archived = deleted.data ?? [];
  return (
    <Panel
      title="Backups of deleted servers"
      actions={
        archived.length > 0 && (
          <span className="font-mono text-xs uppercase text-ink-3">{formatBytes(deletedUsage(archived))} on disk</span>
        )
      }
    >
      {deleted.isPending ? (
        <div className="h-16 animate-shimmer rounded-control bg-raised" />
      ) : deleted.isError ? (
        <p className="text-sm text-rose">{deleted.error.message}</p>
      ) : archived.length === 0 ? (
        <p className="text-sm text-ink-3">
          No deleted server left backups behind. When a server is deleted with its backups kept, they appear here.
        </p>
      ) : (
        <>
          <p className="text-xs leading-relaxed text-ink-3">
            Restore a snapshot to a new server, download it as a zip, or delete the backups to free the space.
          </p>
          <DeletedServerList archived={archived} />
        </>
      )}
    </Panel>
  );
}
