import { useQuery } from "@tanstack/react-query";
import { api } from "./client";

export interface SftpConnection {
  port: number | null;
  running: boolean;
  host: string | null;
  host_key_fingerprint: string | null;
}

export function useSftpConnection() {
  return useQuery({ queryKey: ["sftp", "connection"], queryFn: () => api.get<SftpConnection>("/sftp") });
}
