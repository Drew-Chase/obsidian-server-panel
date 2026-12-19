import { useInstanceDisk } from "../../api/system";
import { formatBytes } from "../backups/format";

export function useDiskSizeLabel(id: number): string | undefined {
  const disk = useInstanceDisk(id);
  return disk ? formatBytes(disk.bytes) : undefined;
}

export function InstanceDiskSize({ id, className }: { id: number; className?: string }) {
  const label = useDiskSizeLabel(id);
  return label ? <span className={className}>{label}</span> : null;
}
