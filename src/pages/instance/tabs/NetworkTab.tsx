import { useInstance } from "../../../api/instances";
import { useProxyInfo } from "../../../api/proxy";
import { ProxyLinksPanel } from "../../../components/instance/proxy/ProxyLinksPanel";
import { useInstanceId } from "../../../components/instance/useInstanceId";

export function NetworkTab() {
  const id = useInstanceId();
  const instance = useInstance(id);
  const info = useProxyInfo(id);

  const error = instance.error ?? info.error;
  if (error) return <p className="px-4 sm:px-8 text-sm text-rose">{error.message}</p>;
  if (!instance.data || !info.data?.network) return <p className="px-4 sm:px-8 text-sm text-ink-3">Loading linked servers…</p>;

  return (
    <div className="space-y-5 px-4 sm:px-8 pb-8">
      <ProxyLinksPanel key={JSON.stringify(info.data.network.servers)} proxy={instance.data} network={info.data.network} />
    </div>
  );
}
