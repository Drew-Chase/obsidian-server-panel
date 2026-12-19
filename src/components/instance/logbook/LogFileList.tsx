import { cn } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import type { LogFile } from "../../../api/logs";
import { formatBytes, formatModified } from "../../files/fileUtils";

interface LogFileListProps {
  files: LogFile[];
  selected: string | null;
  onSelect: (path: string) => void;
}

export function LogFileList({ files, selected, onSelect }: LogFileListProps) {
  const crashes = files.filter((file) => file.kind === "crash");
  const logs = files.filter((file) => file.kind === "log");
  return (
    <nav aria-label="Log files" className="flex min-h-0 flex-col gap-4 overflow-y-auto pr-4 lg:max-h-full">
      <Group title="Crash reports" files={crashes} selected={selected} onSelect={onSelect} />
      <Group title="Logs" files={logs} selected={selected} onSelect={onSelect} />
    </nav>
  );
}

function Group({ title, files, selected, onSelect }: LogFileListProps & { title: string }) {
  if (files.length === 0) return null;
  return (
    <div className="space-y-1">
      <p className="px-2 font-mono text-[11px] tracking-wider text-ink-3 uppercase">{title}</p>
      <ul className="space-y-0.5">
        {files.map((file) => (
          <li key={file.path}>
            <button
              type="button"
              onClick={() => onSelect(file.path)}
              aria-current={file.path === selected ? "true" : undefined}
              className={cn(
                "flex w-full min-w-0 items-start gap-2 rounded-control px-2 py-1.5 text-left outline-none transition-colors hover:bg-raised/60 focus-visible:bg-raised",
                file.path === selected && "bg-accent-tint",
              )}
            >
              <Icon
                icon={file.kind === "crash" ? "lucide:bug" : file.compressed ? "lucide:file-archive" : "lucide:file-text"}
                width={15}
                height={15}
                className={cn("mt-0.5 shrink-0", file.kind === "crash" ? "text-rose" : "text-ink-3")}
              />
              <span className="min-w-0 flex-1">
                <span className={cn("block truncate text-sm", file.path === selected ? "text-ink-0" : "text-ink-1")}>{file.name}</span>
                <span className="block truncate font-mono text-[10px] text-ink-4">
                  {formatBytes(file.size)} · {formatModified(file.modified)}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
