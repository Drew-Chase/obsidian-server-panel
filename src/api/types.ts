export interface Health {
  status: string;
  version: string;
  setup_required: boolean;
  build: string;
  smtp_enabled: boolean;
  /** The page origin passkeys work on; `null` while the public URL is not HTTPS on a domain name. */
  passkey_origin: string | null;
  /** The single sign-on button label; `null` while single sign-on is off or the panel has no public URL. */
  sso_name: string | null;
  running_instances: number;
  sftp_port: number | null;
  sftp_running: boolean;
  updater_enabled: boolean;
  /** The panel runs in a hosting account, behind the host agent. */
  hosted: boolean;
  hosting: HostingInfo | null;
  /** Whether new servers forward their port with UPnP unless the creator chooses. */
  upnp_default: boolean;
  started_at: string;
}

export type PublishedProtocol = "tcp" | "udp" | "both";

export interface PublishedPort {
  port: number;
  protocol: PublishedProtocol;
  purpose: "sftp" | "extra" | "unknown";
}

/** Settings the hosting provider owns, which the UI hides or shows read-only. */
export type ManagedSetting =
  | "upnp"
  | "public_url"
  | "backups_dir"
  | "port_ranges"
  | "service_tokens"
  | "suspension"
  | "data_paths"
  | "smtp"
  | "database_host"
  | "memory_limit"
  | "disk_quota";

export interface HostingInfo {
  domain: string;
  account: string;
  /** `{account}.{domain}`: the panel, SFTP and every published port. */
  account_host: string;
  managed: ManagedSetting[];
  published_ports: PublishedPort[];
}

export type TwoFactorPolicy = "optional" | "required" | "every_login";

export interface CurrentUser {
  id: number;
  username: string;
  email: string | null;
  email_verified: boolean;
  /** An address waiting for its emailed code; `email` changes once it is confirmed. */
  pending_email: string | null;
  is_admin: boolean;
  totp_enabled: boolean;
  totp_every_login: boolean;
  two_factor_policy: TwoFactorPolicy;
  /** Set while the account is suspended: its servers stay stopped and it can only look. */
  suspended_at: string | null;
  suspension_reason: string | null;
  /** False for an account created by single sign-on until its user sets a password. */
  has_password: boolean;
}

export interface WsServerMessage {
  topic: string;
  /** The server dropped events for this connection, so cached state may be stale. */
  resync?: "everything" | "console";
  payload?: unknown;
  data?: unknown;
}

export interface WsClientMessage {
  op: "subscribe" | "unsubscribe";
  topic: string;
}

export interface Notification {
  id: number;
  kind: string;
  title: string;
  body: string | null;
  read: boolean;
  created_at: string;
}
