import { cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useVisibility } from "../../api/hosting";
import type { InstanceView } from "../../api/instances";
import { CopyButton } from "../ui/CopyButton";
import { StatusDot } from "../ui/StatusDot";
import { routeLabel, routeTone } from "./address";

interface JoinAddressChipProps {
  view: Pick<InstanceView, "join_address" | "route">;
  className?: string;
}

/** The address players join at, copied on click. Hosted panels add a dot for how the host agent routes it. */
export function JoinAddressChip({ view, className }: JoinAddressChipProps) {
  const address = view.join_address;
  if (!address) return null;
  const route = view.route;
  const title = route ? `${address} · ${routeLabel(route)}` : address;

  return (
    <span title={title} className="inline-flex min-w-0 max-w-full self-start" onClick={(event) => event.stopPropagation()}>
      <CopyButton
        value={address}
        aria-label={`Copy the join address ${address}`}
        className={cn(
          "h-auto min-h-0 min-w-0 max-w-full gap-1.5 rounded-full border border-line-strong bg-raised/60 px-2.5 py-1 font-mono text-[11px] font-medium text-ink-1 transition-colors hover:border-accent/50 hover:bg-raised",
          className,
        )}
      >
        {(copied) => (
          <>
            {route && <StatusDot tone={routeTone(route)} pulse={route === "routed"} />}
            {route && <span className="sr-only">{routeLabel(route)}.</span>}
            <span className="truncate">{address}</span>
            <Icon
              icon={copied ? "lucide:check" : "lucide:copy"}
              width={12}
              height={12}
              className={cn("shrink-0", copied ? "text-green" : "text-ink-3")}
            />
            {copied && <span className="sr-only">Copied</span>}
          </>
        )}
      </CopyButton>
    </span>
  );
}

interface ServerAddressProps {
  view: Pick<InstanceView, "join_address" | "route" | "port">;
  className?: string;
}

/** The join address chip, or the bare port for a server players reach some other way, such as through a proxy. */
export function ServerAddress({ view, className }: ServerAddressProps) {
  const { hosted } = useVisibility();
  if (view.join_address) return <JoinAddressChip view={view} />;
  if (hosted) return null;
  return <span className={cn("font-mono text-xs text-ink-3", className)}>:{view.port}</span>;
}
