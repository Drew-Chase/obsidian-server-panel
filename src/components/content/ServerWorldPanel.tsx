import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { Link } from "react-router";
import { useCurrentWorld } from "../../api/content";
import { useDataPacks } from "../../api/datapacks";
import { useResourcePacks } from "../../api/resourcePacks";
import { GhostButton } from "../ui/GhostButton";
import { DataPacksModal } from "./DataPacksModal";
import { ResourcePacksModal } from "./ResourcePacksModal";

export function ServerWorldPanel({
  instanceId,
  canInstall,
  canRemove,
}: {
  instanceId: number;
  canInstall: boolean;
  canRemove: boolean;
}) {
  const world = useCurrentWorld(instanceId);
  const packs = useResourcePacks(instanceId);
  const dataPacks = useDataPacks(instanceId, world.data?.level_name ?? null);
  const [managing, setManaging] = useState(false);
  const [managingData, setManagingData] = useState(false);
  const loaded = dataPacks.data?.packs ?? [];
  const loadedEnabled = loaded.filter((pack) => pack.enabled).length;
  const list = packs.data?.packs ?? [];
  const top = list[0];

  return (
    <div className="grid grid-cols-1 divide-y divide-line overflow-hidden rounded-panel border border-line bg-panel lg:grid-cols-3 lg:divide-x lg:divide-y-0">
      <div className="flex items-center gap-3 px-4 py-3">
        <Icon icon="lucide:globe" width={18} height={18} className="text-ink-3" />
        <div className="min-w-0 flex-1">
          <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">World</p>
          <p className="truncate font-mono text-sm text-ink-1">{world.data?.level_name ?? "…"}</p>
        </div>
        <Link
          to={`/instances/${instanceId}/worlds`}
          className="inline-flex h-8 items-center rounded-control border border-line-strong px-3 text-sm font-medium text-ink-1 hover:bg-raised"
        >
          Manage
        </Link>
      </div>
      <div className="flex items-center gap-3 px-4 py-3">
        <Icon icon="lucide:package" width={18} height={18} className="text-ink-3" />
        <div className="min-w-0 flex-1">
          <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Data packs</p>
          <p className="truncate text-sm text-ink-1">
            {loaded.length > 0 ? (
              `${loadedEnabled} of ${loaded.length} enabled`
            ) : (
              <span className="text-ink-3">None</span>
            )}
          </p>
        </div>
        <GhostButton size="sm" onPress={() => setManagingData(true)}>
          Manage
        </GhostButton>
      </div>
      <div className="flex items-center gap-3 px-4 py-3">
        <Icon icon="lucide:palette" width={18} height={18} className="text-ink-3" />
        <div className="min-w-0 flex-1">
          <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">Server resource packs</p>
          <p className="truncate text-sm text-ink-1">
            {top ? (
              <>
                {list.length} {list.length === 1 ? "pack" : "packs"} · top: {top.name}
              </>
            ) : (
              <span className="text-ink-3">None</span>
            )}
          </p>
        </div>
        <GhostButton size="sm" onPress={() => setManaging(true)}>
          Manage
        </GhostButton>
      </div>
      <DataPacksModal
        instanceId={instanceId}
        open={managingData}
        canInstall={canInstall}
        canRemove={canRemove}
        onClose={() => setManagingData(false)}
      />
      <ResourcePacksModal
        instanceId={instanceId}
        open={managing}
        canInstall={canInstall}
        canRemove={canRemove}
        onClose={() => setManaging(false)}
      />
    </div>
  );
}
