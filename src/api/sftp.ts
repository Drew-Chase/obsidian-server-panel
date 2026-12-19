import { useQuery } from "@tanstack/react-query";
import { api } from "./client";

export interface SftpConnection {
  /** The port clients connect to, which on a hosted panel is the account's published SFTP port. */
  port: number | null;
  running: boolean;
  /** `{account}.{domain}` on a hosted panel, else the public URL's host. */
  host: string | null;
  host_key_fingerprint: string | null;
}

export function useSftpConnection() {
  return useQuery({ queryKey: ["sftp", "connection"], queryFn: () => api.get<SftpConnection>("/sftp") });
}
