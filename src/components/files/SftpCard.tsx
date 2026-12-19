import { Icon } from "@iconify-icon/react";
import { Link } from "react-router";
import { useSshKeys } from "../../api/auth";
import { useSftpConnection } from "../../api/sftp";
import { useCurrentUser, useHealth } from "../../api/session";
import { CopyButton } from "../ui/CopyButton";
import { Panel } from "../ui/Panel";
import { folderName, sftpCommand, sftpUrl } from "./sftpCommand";

interface SftpCardProps {
  instanceId: number;
  instanceName: string;
}

export function SftpCard({ instanceId, instanceName }: SftpCardProps) {
  const { data: user } = useCurrentUser();
  const { data: health } = useHealth();
  const { data: connection } = useSftpConnection();
  const { data: keys } = useSshKeys();
  const folder = folderName(instanceName, instanceId);

  if (health && health.sftp_port === null) return null;

  const host = connection?.host ?? window.location.hostname;
  const port = health?.sftp_port ?? connection?.port ?? null;
  const ready = Boolean(user && port);

  return (
    <Panel title="SFTP access">
      <dl className="grid grid-cols-[6rem_1fr] gap-x-4 gap-y-3 text-sm">
        <Row label="Host" value={host} />
        <Row label="Port" value={port ? String(port) : "…"} />
        {health && !health.sftp_running && <Row label="Status" value="Not running, retrying" />}
        <Row label="Username" value={user?.username ?? "…"} />
        <Row label="Folder" value={folder} />
        {connection?.host_key_fingerprint && <Row label="Host key" value={connection.host_key_fingerprint} />}
      </dl>
      {ready && user && port && (
        <div className="mt-4 space-y-3">
          <Snippet label="Command" value={sftpCommand(user.username, host, port, folder)} />
          <Snippet label="URL" value={sftpUrl(user.username, host, port, folder)} />
        </div>
      )}
      <p className="mt-4 text-xs leading-relaxed text-ink-3">
        Sign in with an SSH key, your panel password or an API token. Each instance you can access appears as a top-level folder.
        {user?.totp_enabled && " Password login is disabled while two-factor authentication is on, so use an SSH key or an API token."}
        {!user?.totp_enabled &&
          health?.smtp_enabled &&
          " From a new address, sign in to the panel there first or use an SSH key or an API token."}
      </p>
      <Link
        to="/settings/account"
        className="mt-3 inline-flex items-center gap-1.5 text-xs font-medium text-accent hover:underline"
      >
        <Icon icon="lucide:key-square" width={14} height={14} />
        {keys?.length ? `Manage your ${keys.length} SSH ${keys.length === 1 ? "key" : "keys"}` : "Add an SSH key"}
      </Link>
    </Panel>
  );
}

function Snippet({ label, value }: { label: string; value: string }) {
  return (
    <div className="space-y-1.5">
      <p className="font-mono text-[11px] tracking-wider text-ink-3 uppercase">{label}</p>
      <div className="flex items-center gap-2">
        <code className="min-w-0 flex-1 truncate rounded-control bg-input px-3 py-2 font-mono text-xs text-ink-1" title={value}>
          {value}
        </code>
        <CopyButton value={value} />
      </div>
    </div>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt className="font-mono text-[11px] tracking-wider text-ink-3 uppercase self-center">{label}</dt>
      <dd className="min-w-0 truncate font-mono text-ink-1" title={value}>
        {value}
      </dd>
    </>
  );
}
