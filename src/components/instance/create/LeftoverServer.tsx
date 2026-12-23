import { useNavigate } from "react-router";
import { useDeleteInstance } from "../../../api/instances";
import { GhostButton } from "../../ui/GhostButton";

/** Shown when a server was created before its import or install failed, so it is never left behind unnoticed. */
export function LeftoverServer({ instanceId, onDone }: { instanceId: number; onDone: () => void }) {
  const navigate = useNavigate();
  const remove = useDeleteInstance(instanceId);
  return (
    <div className="space-y-3 rounded-control border border-line bg-input px-3 py-2.5 text-sm text-ink-2">
      <p>The server was created before this stopped, and its files are still there. Open it to see what went wrong, or remove it.</p>
      <div className="flex flex-wrap gap-2">
        <GhostButton
          onPress={() => {
            onDone();
            navigate(`/instances/${instanceId}`);
          }}
        >
          Open server
        </GhostButton>
        <GhostButton isPending={remove.isPending} onPress={() => remove.mutate("delete", { onSuccess: onDone })}>
          {remove.isPending ? "Removing…" : "Remove server"}
        </GhostButton>
      </div>
      {remove.error && <p className="text-rose">{remove.error.message}</p>}
    </div>
  );
}
