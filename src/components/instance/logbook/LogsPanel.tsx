import { SearchField } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useEffect, useMemo, useState } from "react";
import {
  useLogAnalysis,
  useLogFiles,
  useLogPage,
  useLogSearch,
  type LogFilter,
  type LogHit,
  type LogLevel,
} from "../../../api/logs";
import { ScopeToggle } from "../../files/FileSearchBar";
import { errorMessage } from "../../files/fileUtils";
import { EmptyState } from "../../ui/EmptyState";
import { GhostButton } from "../../ui/GhostButton";
import { SectionTabs } from "../../ui/SectionTabs";
import { useDebouncedValue } from "../../ui/useDebouncedValue";
import { LogFileList } from "./LogFileList";
import { LogHints } from "./LogHints";
import { LogSearchResults } from "./LogSearchResults";
import { LogViewer } from "./LogViewer";
import { ShareLogDialog } from "./ShareLogDialog";

type LevelChoice = "all" | Extract<LogLevel, "warn" | "error">;

const LEVEL_TABS: { id: LevelChoice; label: string }[] = [
  { id: "all", label: "All" },
  { id: "warn", label: "Warnings" },
  { id: "error", label: "Errors" },
];
const CONTEXT_LINES = 20;

export function LogsPanel({ instanceId }: { instanceId: number }) {
  const files = useLogFiles(instanceId);
  const [selected, setSelected] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [regex, setRegex] = useState(false);
  const [level, setLevel] = useState<LevelChoice>("all");
  const [everywhere, setEverywhere] = useState(false);
  const [offset, setOffset] = useState<number | null>(null);
  const [sharing, setSharing] = useState(false);
  const debounced = useDebouncedValue(text, 300);

  const list = useMemo(() => files.data ?? [], [files.data]);
  useEffect(() => {
    if (selected === null && list.length > 0) {
      setSelected((list.find((file) => file.name === "latest.log") ?? list[0]).path);
    }
  }, [list, selected]);

  const current = list.find((file) => file.path === selected);
  const isCrash = current?.kind === "crash";
  const filter: LogFilter = useMemo(
    () => ({ text: debounced.trim(), regex, level: isCrash || level === "all" ? null : level }),
    [debounced, regex, level, isCrash],
  );
  const searching = everywhere && filter.text !== "";
  const page = useLogPage(instanceId, selected, filter, offset);
  const analysis = useLogAnalysis(instanceId, selected);
  const search = useLogSearch(instanceId, searching ? filter.text : "", regex);

  const choose = (path: string) => {
    setSelected(path);
    setOffset(null);
  };
  const jump = (path: string, line: number) => {
    setSelected(path);
    setText("");
    setLevel("all");
    setEverywhere(false);
    setOffset(Math.max(0, line - 1 - CONTEXT_LINES));
  };
  const change = <T,>(set: (value: T) => void) => (value: T) => {
    set(value);
    setOffset(null);
  };
  const open = (hit: LogHit) => jump(hit.path, hit.line);

  if (files.isError) return <p className="text-sm text-rose">{errorMessage(files.error)}</p>;
  if (files.isSuccess && list.length === 0) {
    return (
      <EmptyState
        icon="lucide:file-text"
        title="No logs yet"
        description="Logs and crash reports appear here after the server has run."
      />
    );
  }

  return (
    <div className="grid min-h-0 flex-1 grid-cols-1 gap-4 lg:grid-cols-[15rem_minmax(0,1fr)]">
      <LogFileList files={list} selected={selected} onSelect={choose} />
      <div className="flex min-h-0 min-w-0 flex-col gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <SearchField
            aria-label="Search logs"
            value={text}
            onChange={change(setText)}
            className="min-w-56 flex-1"
          >
            <SearchField.Group>
              <SearchField.SearchIcon />
              <SearchField.Input placeholder={everywhere ? "Search every log and crash report" : "Search this file"} />
              <SearchField.ClearButton />
            </SearchField.Group>
          </SearchField>
          <ScopeToggle label="Regular expression" icon="lucide:regex" selected={regex} onChange={change(setRegex)} />
          <ScopeToggle label="Search all files" icon="lucide:files" selected={everywhere} onChange={setEverywhere} />
          {!isCrash && !everywhere && (
            <SectionTabs label="Level" tabs={LEVEL_TABS} value={level} onChange={change(setLevel)} />
          )}
          <GhostButton size="sm" isDisabled={!current} onPress={() => setSharing(true)}>
            <Icon icon="lucide:share-2" width={14} height={14} />
            Share
          </GhostButton>
        </div>
        {!searching && <LogHints analysis={analysis.data} />}
        {searching ? (
          <LogSearchResults
            text={filter.text}
            result={search.data}
            isFetching={search.isFetching}
            error={search.isError ? errorMessage(search.error) : null}
            onOpen={open}
          />
        ) : (
          <LogViewer
            page={page.data}
            error={page.isError ? errorMessage(page.error) : null}
            filtered={filter.text !== "" || filter.level !== null}
            onOffset={setOffset}
            onJump={(line) => selected && jump(selected, line)}
          />
        )}
      </div>
      {sharing && current && (
        <ShareLogDialog instanceId={instanceId} path={current.path} name={current.name} onClose={() => setSharing(false)} />
      )}
    </div>
  );
}

