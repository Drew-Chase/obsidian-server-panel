import { Icon } from "@iconify-icon/react";
import { Link } from "react-router";
import { useProxyInfo } from "../../../api/proxy";

export function LinkedProxyNotice({ instanceId }: { instanceId: number }) {
  const info = useProxyInfo(instanceId);
  const proxy = info.data?.linked_to;
  if (!proxy) return null;
  return (
    <p className="flex items-start gap-2 rounded-control border border-line bg-input/50 p-3 text-xs text-ink-2">
      <Icon icon="lucide:network" width={14} height={14} className="mt-0.5 shrink-0 text-accent" />
      <span>
        This server is linked to{" "}
        <Link to={`/instances/${proxy.proxy_id}/network`} className="text-accent hover:underline">
          {proxy.proxy_name}
        </Link>{" "}
        as “{proxy.name}”, so online-mode and server-ip are managed by the proxy link and kept as they are.
      </span>
    </p>
  );
}
