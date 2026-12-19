import { Icon } from "@iconify-icon/react";
import type { ReactNode } from "react";
import { useIsolation, type IsolationView } from "../../../api/system";

const UNCONFINED = "so this server can read and write anywhere the panel's account can, including other servers' folders.";

function missingExtras(isolation: IsolationView): string[] {
  const missing: string[] = [];
  if (!isolation.signals) missing.push("signalling processes outside its sandbox (Linux 6.12)");
  if (!isolation.unix_sockets) missing.push("reaching other servers' supervisors (Linux 7.1)");
  return missing;
}

function Banner({ title, tone, children }: { title: string; tone: "warning" | "info"; children: ReactNode }) {
  const warning = tone === "warning";
  return (
    <section
      role="status"
      className={`flex gap-3 rounded-panel border px-4 py-3 ${warning ? "border-amber/40 bg-amber/10" : "border-line bg-raised/40"}`}
    >
      <Icon
        icon={warning ? "lucide:shield-alert" : "lucide:shield-check"}
        width={18}
        height={18}
        className={`mt-0.5 shrink-0 ${warning ? "text-amber" : "text-ink-3"}`}
      />
      <div className="min-w-0 flex-1 space-y-1">
        <p className={`font-mono text-[11px] tracking-wider uppercase ${warning ? "text-amber" : "text-ink-3"}`}>{title}</p>
        <p className="text-sm text-ink-1">{children}</p>
      </div>
    </section>
  );
}

export function IsolationNotice() {
  const { data: isolation } = useIsolation();
  if (!isolation?.platform_supported) return null;

  if (!isolation.enabled) {
    return (
      <Banner title="Server isolation is off" tone="warning">
        The panel runs with <code className="font-mono text-xs">OBSIDIAN_SANDBOX=off</code>, {UNCONFINED} Remove the setting and restart the
        panel to confine servers to their own folder.
      </Banner>
    );
  }
  if (!isolation.filesystem) {
    return (
      <Banner title="Server isolation unavailable" tone="warning">
        This host's kernel has no usable Landlock (Linux 5.19 or later with Landlock turned on), {UNCONFINED}
      </Banner>
    );
  }
  if (!isolation.tcp_bind) {
    return (
      <Banner title="Partial isolation" tone="warning">
        This server can only write to its own folder, but this kernel (Landlock ABI {isolation.landlock_abi}) cannot limit which ports it
        listens on. Linux 6.7 or later adds that.
      </Banner>
    );
  }
  const missing = missingExtras(isolation);
  if (missing.length === 0) return null;
  return (
    <Banner title="Isolated" tone="info">
      This server can only write to its own folder and listen on its own ports. A newer kernel would also stop it from {missing.join(" and from ")}.
    </Banner>
  );
}
