import { useCallback, useMemo, useState, type ReactNode } from "react";
import { useSearchParams } from "react-router";
import { downloadUrl, selectionUrl, useDirectory, useFileSearch, type FileEntry, type FileMatch } from "../../../api/files";
import { useInstance } from "../../../api/instances";
import { Breadcrumbs } from "../../../components/files/Breadcrumbs";
import { ContextMenu } from "../../../components/ui/ContextMenu";
import { FileDialogs, type FileDialog } from "../../../components/files/FileDialogs";
import { FileDropZone } from "../../../components/files/FileDropZone";
import { FileEditor } from "../../../components/files/FileEditor";
import { FileSearchBar } from "../../../components/files/FileSearchBar";
import { FileSearchResults } from "../../../components/files/FileSearchResults";
import { FileTable } from "../../../components/files/FileTable";
import { FileToolbar } from "../../../components/files/FileToolbar";
import { SftpCard } from "../../../components/files/SftpCard";
import { UploadPanel } from "../../../components/files/UploadPanel";
import { actionsFor, type FileActionHandlers } from "../../../components/files/fileActions";
import { errorMessage, normalizeDir, parentPath, triggerDownload } from "../../../components/files/fileUtils";
import { useArchiveRefresh } from "../../../components/files/useArchiveRefresh";
import { useFileOps } from "../../../components/files/useFileOps";
import { useSelection } from "../../../components/files/useSelection";
import { uploadQueue } from "../../../components/files/useUploads";
import type { UploadEntry } from "../../../components/files/uploadEntries";
import { EmptyState } from "../../../components/ui/EmptyState";
import { GhostButton } from "../../../components/ui/GhostButton";
import { useDebouncedValue } from "../../../components/ui/useDebouncedValue";
import { useInstanceId } from "../../../components/instance/useInstanceId";

interface ContextTarget {
  x: number;
  y: number;
  entries: FileEntry[];
}

interface TextSearch {
  dir: string;
  text: string;
}

interface SearchScope {
  subfolders: boolean;
  contents: boolean;
}

const NO_ENTRIES: FileEntry[] = [];
const NO_SEARCH: TextSearch = { dir: "", text: "" };
const NO_SCOPE: SearchScope = { subfolders: false, contents: false };
const SEARCH_DEBOUNCE_MS = 300;

export function FilesTab() {
  const id = useInstanceId();
  const instance = useInstance(id);
  const [params, setParams] = useSearchParams();
  const dir = normalizeDir(params.get("path") ?? "");
  const listing = useDirectory(id, dir);
  const entries = listing.data ?? NO_ENTRIES;
  const [editing, setEditing] = useState<string | null>(null);
  const [editLine, setEditLine] = useState<number | null>(null);
  const [search, setSearch] = useState<TextSearch>(NO_SEARCH);
  const [scope, setScope] = useState<SearchScope>(NO_SCOPE);
  const text = search.dir === dir ? search.text : "";
  const query = text.trim();
  const debouncedQuery = useDebouncedValue(query, SEARCH_DEBOUNCE_MS);
  const remote = scope.subfolders || scope.contents;
  const showingResults = editing === null && remote && query !== "";
  const filtering = editing === null && !remote && query !== "";
  const remoteSearch = useFileSearch(
    id,
    { path: dir, q: debouncedQuery, ...scope },
    showingResults && debouncedQuery !== "",
  );
  const listed = useMemo(() => {
    if (!filtering) return entries;
    const needle = query.toLowerCase();
    return entries.filter((entry) => entry.name.toLowerCase().includes(needle));
  }, [filtering, entries, query]);
  const order = useMemo(() => listed.map((entry) => entry.path), [listed]);
  const { selected, pick, focusOnly } = useSelection(order);
  const selectedEntries = useMemo(
    () => (showingResults ? NO_ENTRIES : listed.filter((entry) => selected.has(entry.path))),
    [showingResults, listed, selected],
  );
  const ops = useFileOps(id);
  useArchiveRefresh(id);

  const [dialog, setDialog] = useState<FileDialog | null>(null);
  const [target, setTarget] = useState<ContextTarget | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const navigate = useCallback(
    (path: string) => {
      setSearch(NO_SEARCH);
      setParams((previous) => {
        const next = new URLSearchParams(previous);
        if (path) next.set("path", path);
        else next.delete("path");
        return next;
      });
    },
    [setParams],
  );
  const closeMenu = useCallback(() => setTarget(null), []);
  const closeDialog = useCallback(() => setDialog(null), []);
  const openFile = useCallback((path: string, line: number | null = null) => {
    setEditing(path);
    setEditLine(line);
  }, []);
  const openMatch = useCallback(
    (match: FileMatch) => (match.is_dir ? navigate(match.path) : openFile(match.path, match.line)),
    [navigate, openFile],
  );

  const upload = useCallback(
    (uploads: UploadEntry[]) => {
      const existing = new Set(entries.map((entry) => entry.name));
      const topLevel = new Set(uploads.map((entry) => entry.relativePath.split("/")[0]));
      const clashes = [...topLevel].filter((name) => existing.has(name));
      const enqueue = () => uploadQueue.enqueue(id, dir, uploads);
      if (clashes.length > 0) setDialog({ kind: "overwrite", names: clashes, confirm: enqueue });
      else enqueue();
    },
    [entries, id, dir],
  );

  const attempt = useCallback(async (task: () => Promise<unknown>) => {
    setError(null);
    setNotice(null);
    try {
      await task();
    } catch (failure) {
      setError(errorMessage(failure));
    }
  }, []);

  const handlers = useMemo<FileActionHandlers>(
    () => ({
      open: (entry) => (entry.is_dir ? navigate(entry.path) : openFile(entry.path)),
      edit: (entry) => openFile(entry.path),
      download: (picked) =>
        triggerDownload(
          picked.length === 1
            ? downloadUrl(id, picked[0].path)
            : selectionUrl(id, dir, picked.map((entry) => entry.path)),
        ),
      rename: (entry) => setDialog({ kind: "rename", entry }),
      move: (picked) => setDialog({ kind: "move", entries: picked }),
      archive: (picked) => setDialog({ kind: "archive", entries: picked }),
      extract: (entry) =>
        void attempt(async () => {
          await ops.extract(entry.path);
          setNotice(`Extracting ${entry.name} in the background. Follow or cancel it under Activity, Tasks.`);
        }),
      remove: (picked) => setDialog({ kind: "delete", entries: picked }),
    }),
    [id, dir, navigate, openFile, attempt, ops],
  );

  const onContextMenu = useCallback(
    (entry: FileEntry, x: number, y: number) => {
      const inSelection = selected.has(entry.path);
      if (!inSelection) focusOnly(entry.path);
      setTarget({ x, y, entries: inSelection ? selectedEntries : [entry] });
    },
    [selected, focusOnly, selectedEntries],
  );

  const onOpen = useCallback((entry: FileEntry) => handlers.open(entry), [handlers]);
  const toolbarActions = useMemo(() => actionsFor(selectedEntries, handlers), [selectedEntries, handlers]);
  const menuActions = useMemo(() => (target ? actionsFor(target.entries, handlers) : []), [target, handlers]);

  if (editing) {
    return (
      <div className="grid min-h-[30rem] flex-1 grid-cols-1 items-start gap-5 px-4 sm:px-8 pb-8 lg:min-h-0 lg:grid-cols-[18rem_minmax(0,1fr)] lg:grid-rows-1 lg:items-stretch">
        <section className="flex max-h-[50vh] min-h-0 flex-col overflow-hidden rounded-panel border border-line bg-panel lg:max-h-none">
          <div className="shrink-0 border-b border-line p-3">
            <Breadcrumbs path={dir} onNavigate={navigate} />
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto">
            <Listing
              isPending={listing.isPending}
              error={listing.isError ? errorMessage(listing.error) : null}
              isEmpty={listing.isSuccess && entries.length === 0}
              parent={dir ? parentPath(dir) : null}
              onNavigate={navigate}
            >
              <FileTable
                entries={entries}
                selected={new Set([editing])}
                onPick={pick}
                onOpen={onOpen}
                onContextMenu={onContextMenu}
                compact
              />
            </Listing>
          </div>
        </section>
        <div className="flex min-h-0 min-w-0 flex-col">
          <FileEditor
            key={editing}
            instanceId={id}
            path={editing}
            line={editLine}
            ops={ops}
            onClose={() => setEditing(null)}
          />
        </div>
        {dialog && <FileDialogs dialog={dialog} dir={dir} entries={entries} ops={ops} onOpenFile={openFile} onClose={closeDialog} />}
        {target && <ContextMenu x={target.x} y={target.y} label="File actions" actions={menuActions} onClose={closeMenu} />}
        <UploadPanel />
      </div>
    );
  }

  return (
    <div className="grid grid-cols-1 items-start gap-5 px-4 sm:px-8 pb-8 lg:min-h-0 lg:flex-1 lg:grid-rows-[minmax(0,1fr)_auto] lg:items-stretch xl:grid-cols-[1fr_20rem] xl:grid-rows-1">
      <FileDropZone
        prompt={`Drop files or folders to upload into ${dir ? `/${dir}` : "the instance root"}`}
        onFiles={upload}
        className="lg:flex lg:min-h-0 lg:flex-col"
      >
        <section className="overflow-hidden rounded-panel border border-line bg-panel lg:flex lg:min-h-0 lg:flex-1 lg:flex-col">
          <div className="shrink-0 space-y-3 border-b border-line p-4">
            <FileToolbar
              actions={toolbarActions}
              refreshing={listing.isFetching}
              onNewFolder={() => setDialog({ kind: "newFolder" })}
              onNewFile={() => setDialog({ kind: "newFile" })}
              onRefresh={() => void listing.refetch()}
              onUpload={upload}
            />
            <FileSearchBar
              query={text}
              onQueryChange={(value) => setSearch({ dir, text: value })}
              subfolders={scope.subfolders}
              onSubfoldersChange={(on) => setScope((previous) => ({ ...previous, subfolders: on }))}
              contents={scope.contents}
              onContentsChange={(on) => setScope((previous) => ({ ...previous, contents: on }))}
            />
            <Breadcrumbs path={dir} onNavigate={navigate} />
          </div>
          {error && <p className="shrink-0 border-b border-line px-4 py-2 text-sm text-rose">{error}</p>}
          {notice && <p className="shrink-0 border-b border-line px-4 py-2 text-sm text-ink-2">{notice}</p>}
          <div className="lg:min-h-0 lg:flex-1 lg:overflow-y-auto">
            {showingResults ? (
              <FileSearchResults
                query={query}
                contents={scope.contents}
                result={remoteSearch.data}
                isFetching={remoteSearch.isFetching}
                error={remoteSearch.isError ? errorMessage(remoteSearch.error) : null}
                onOpen={openMatch}
              />
            ) : (
              <Listing
                isPending={listing.isPending}
                error={listing.isError ? errorMessage(listing.error) : null}
                isEmpty={listing.isSuccess && entries.length === 0}
                parent={dir ? parentPath(dir) : null}
                onNavigate={navigate}
              >
                {filtering && listed.length === 0 ? (
                  <EmptyState
                    icon="lucide:search-x"
                    title="Nothing matches"
                    description={`No file or folder here matches "${query}".`}
                  />
                ) : (
                  <FileTable
                    entries={listed}
                    selected={selected}
                    onPick={pick}
                    onOpen={onOpen}
                    onContextMenu={onContextMenu}
                  />
                )}
              </Listing>
            )}
          </div>
        </section>
      </FileDropZone>

      <div className="space-y-5">
        <SftpCard instanceId={id} instanceName={instance.data?.name ?? ""} />
      </div>

      {dialog && <FileDialogs dialog={dialog} dir={dir} entries={entries} ops={ops} onOpenFile={openFile} onClose={closeDialog} />}
      {target && <ContextMenu x={target.x} y={target.y} label="File actions" actions={menuActions} onClose={closeMenu} />}
      <UploadPanel />
    </div>
  );
}

interface ListingProps {
  isPending: boolean;
  error: string | null;
  isEmpty: boolean;
  parent: string | null;
  onNavigate: (path: string) => void;
  children: ReactNode;
}

function Listing({ isPending, error, isEmpty, parent, onNavigate, children }: ListingProps) {
  if (isPending) return <p className="p-6 text-sm text-ink-3">Loading files…</p>;
  if (error) {
    return (
      <EmptyState
        icon="lucide:folder-x"
        title="This folder could not be opened"
        description={error}
        action={parent !== null ? <GhostButton onPress={() => onNavigate(parent)}>Go to parent folder</GhostButton> : undefined}
      />
    );
  }
  if (isEmpty) {
    return <EmptyState icon="lucide:folder-open" title="This folder is empty" description="Drop files anywhere here, or use Upload." />;
  }
  return <>{children}</>;
}
