export interface Health {
  status: string;
  version: string;
  setup_required: boolean;
  build: string;
  smtp_enabled: boolean;
  /** The page origin passkeys work on; `null` while the public URL is not HTTPS on a domain name. */
  passkey_origin: string | null;
  running_instances: number;
  sftp_port: number | null;
  sftp_running: boolean;
  updater_enabled: boolean;
  started_at: string;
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
