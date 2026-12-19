import { Icon } from "@iconify-icon/react";
import type { ReactNode } from "react";
import type { NatKind, UpnpInfo, UpnpNetwork } from "../../../api/instances";

const NAT_WARNING: Record<Exclude<NatKind, "single" | "unknown">, (address: string) => string> = {
  double: (address) =>
    `Your router reports ${address} as its internet address, which is a private one. Another router sits in front of it, so forwarding here will not reach the internet. Forward the port on that router as well, put this host in its DMZ, or ask your provider for a bridged connection.`,
  carrier_grade: (address) =>
    `Your router reports ${address}, an address your provider shares between customers (CGNAT). Port forwarding cannot work behind it. Ask your provider for a public address, or use a VPS or a tunnel.`,
};

export function Notice({ children }: { children: ReactNode }) {
  return (
    <p className="flex items-start gap-2 rounded-control border border-line-strong bg-input px-3 py-2 text-sm text-amber">
      <Icon icon="lucide:triangle-alert" width={16} height={16} className="mt-px shrink-0" />
      <span>{children}</span>
    </p>
  );
}

export function NetworkNotice({ network, upnpEnabled }: { network: UpnpNetwork | undefined; upnpEnabled: boolean }) {
  if (!network) return null;
  if (network.nat === "double" || network.nat === "carrier_grade") {
    return <Notice>{NAT_WARNING[network.nat](network.external_ip ?? "an internal address")}</Notice>;
  }
  if (!network.router_found && upnpEnabled) {
    return (
      <Notice>
        No UPnP router answered. UPnP must be switched on in the router, and the panel must be on the same network. The panel searches again on its own, so a router that comes back is found without a restart.
      </Notice>
    );
  }
  return null;
}

export function MappingNotice({ info }: { info: UpnpInfo | undefined }) {
  if (!info) return null;
  if (info.error) {
    return <Notice>The mapping is not active: {info.error}. The panel keeps retrying and searches for the router again each time.</Notice>;
  }
  if (info.permanent_lease) {
    return (
      <p className="text-xs text-ink-3">
        Your router only accepts permanent mappings, so this one stays on the router until the server stops or the setting is switched off.
      </p>
    );
  }
  return null;
}
