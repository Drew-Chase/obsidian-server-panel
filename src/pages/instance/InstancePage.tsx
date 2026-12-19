import { cn } from "@heroui/react";
import { useEffect, useState, type ComponentType } from "react";
import { Link, Navigate, useParams } from "react-router";
import { ApiError } from "../../api/client";
import { useInstanceDatabases } from "../../api/databases";
import { hasPermission, isInstanceId, useInstance, type InstancePermission } from "../../api/instances";
import { useLiveInstances } from "../../api/instanceLive";
import { isBedrock, isProxy } from "../../api/loaders";
import { useMaps } from "../../api/maps";
import { useWorldMapStatus } from "../../api/worldmap";
import { CrashHints } from "../../components/instance/CrashHints";
import { InstanceBannerArea, InstanceIdentity } from "../../components/instance/InstanceHero";
import { ModpackInstallNotice } from "../../components/instance/ModpackInstallNotice";
import { RunnerNotice } from "../../components/instance/RunnerNotice";
import { SuspensionNotice } from "../../components/instance/SuspensionNotice";
import { EmptyState } from "../../components/ui/EmptyState";
import { ActivityTab } from "./tabs/ActivityTab";
import { BackupsAndSchedulesTab } from "./tabs/BackupsAndSchedulesTab";
import { ConsoleTab } from "./tabs/ConsoleTab";
import { ContentTab } from "./tabs/ContentTab";
import { DatabasesTab } from "./tabs/DatabasesTab";
import { MapTab } from "./tabs/MapTab";
import { NetworkTab } from "./tabs/NetworkTab";
import { PropertiesTab } from "./tabs/PropertiesTab";
import { SettingsTab } from "./tabs/SettingsTab";
import { WorldsTab } from "./tabs/WorldsTab";

interface TabEntry {
  label: string;
  permission: InstancePermission;
  component: ComponentType;
  /** Proxies have no world or server.properties, only proxies link servers, and Bedrock worlds are not Java worlds. */
  only?: ServerKind[];
  /** A Bedrock server has only files under Content. */
  bedrockLabel?: string;
}

type ServerKind = "proxy" | "server" | "bedrock";

const TABS: Record<string, TabEntry> = {
  console: { label: "Console", permission: "console.read", component: ConsoleTab },
  map: { label: "Map", permission: "map.view", component: MapTab, only: ["server"] },
  content: { label: "Content", permission: "files.read", component: ContentTab, bedrockLabel: "Files" },
  worlds: { label: "Worlds", permission: "files.read", component: WorldsTab, only: ["server"] },
  backups: { label: "Backups & schedules", permission: "backups.download", component: BackupsAndSchedulesTab },
  databases: { label: "Databases", permission: "databases.manage", component: DatabasesTab },
  network: { label: "Network", permission: "settings.edit", component: NetworkTab, only: ["proxy"] },
  properties: { label: "Properties", permission: "settings.edit", component: PropertiesTab, only: ["server", "bedrock"] },
  activity: { label: "Activity", permission: "activity.read", component: ActivityTab },
  settings: { label: "Settings", permission: "settings.edit", component: SettingsTab },
};

const DEFAULT_TAB = "console";

export function InstancePage() {
  const { id: rawId = "", tab = DEFAULT_TAB } = useParams();
  const id = Number(rawId);
  const validId = isInstanceId(id);
  const instance = useInstance(id);
  useLiveInstances(validId ? [id] : []);
  const maps = useMaps(id, validId);
  const canViewMap = instance.data !== undefined && hasPermission(instance.data, "map.view");
  const worldMap = useWorldMapStatus(id, validId && canViewMap);
  const canManageDatabases = instance.data !== undefined && hasPermission(instance.data, "databases.manage");
  const databases = useInstanceDatabases(id, validId && canManageDatabases);
  const [root, setRoot] = useState<HTMLDivElement | null>(null);
  const [tabContent, setTabContent] = useState<HTMLDivElement | null>(null);
  const [anchor, setAnchor] = useState<HTMLDivElement | null>(null);
  const [stuck, setStuck] = useState(false);

  useEffect(() => {
    if (!anchor) return;
    const observer = new IntersectionObserver(([entry]) => setStuck(!entry.isIntersecting));
    observer.observe(anchor);
    return () => observer.disconnect();
  }, [anchor]);

  useEffect(() => {
    if (!root || !tabContent) return;
    const measure = () => root.style.setProperty("--instance-top-h", `${tabContent.offsetTop}px`);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(root);
    return () => observer.disconnect();
  }, [root, tabContent]);

  if (!validId || instance.isError) {
    const notFound = !validId || (instance.error instanceof ApiError && (instance.error.status === 403 || instance.error.status === 404));
    return (
      <div className="px-4 sm:px-8 py-8">
        <EmptyState
          icon="lucide:search-x"
          title={notFound ? "Instance not found" : "Instance unavailable"}
          description={notFound ? "It may have been deleted, or you no longer have access." : instance.error?.message}
        />
      </div>
    );
  }
  if (tab === "files") return <Navigate to={`/instances/${id}/content?section=files`} replace />;
  const view = instance.data;
  if (!view) return <p className="px-4 sm:px-8 py-8 text-sm text-ink-3">Loading instance…</p>;

  const mapTabShown =
    maps.isPending ||
    (canViewMap && worldMap.isPending) ||
    worldMap.data?.enabled === true ||
    (maps.data ?? []).some((map) => map.settings.enabled);
  const kind: ServerKind = isProxy(view.loader) ? "proxy" : isBedrock(view.loader) ? "bedrock" : "server";
  const databasesTabShown =
    databases.isPending ||
    databases.isError ||
    (databases.data?.hosts.length ?? 0) > 0 ||
    (databases.data?.databases.length ?? 0) > 0;
  const visibleTabs = Object.entries(TABS).filter(
    ([key, entry]) =>
      hasPermission(view, entry.permission) &&
      (entry.only === undefined || entry.only.includes(kind)) &&
      (key !== "map" || mapTabShown) &&
      (key !== "databases" || databasesTabShown),
  );
  const active = visibleTabs.find(([key]) => key === tab)?.[1];
  if (!active) {
    const first = visibleTabs[0];
    return first ? (
      <Navigate to={`/instances/${id}/${first[0]}`} replace />
    ) : (
      <div className="px-4 sm:px-8 py-8">
        <EmptyState icon="lucide:lock" title="No access" description="You don't have permission to use this instance." />
      </div>
    );
  }
  const ActiveTab = active.component;

  return (
    <div ref={setRoot} className="relative flex min-h-full flex-col">
      <InstanceBannerArea view={view} />
      <div ref={setAnchor} aria-hidden data-scroll-keep className="-mt-[7.5rem] h-0" />
      <div className={cn("sticky top-0 z-30 transition-colors", stuck && "bg-canvas/95 backdrop-blur")}>
        <div className="px-4 sm:px-8">
          <InstanceIdentity view={view} />
        </div>
        <nav className="flex gap-7 overflow-x-auto border-b border-line px-4 sm:px-8 [scrollbar-width:none]" aria-label="Instance sections">
          {visibleTabs.map(([key, entry]) => (
            <Link
              key={key}
              to={`/instances/${id}/${key}`}
              aria-current={key === tab ? "page" : undefined}
              className={cn(
                "-mb-px border-b-2 py-3 text-sm font-medium whitespace-nowrap transition-colors",
                key === tab ? "border-accent text-ink-0" : "border-transparent text-ink-3 hover:text-ink-1",
              )}
            >
              {kind === "bedrock" ? (entry.bedrockLabel ?? entry.label) : entry.label}
            </Link>
          ))}
        </nav>
      </div>
      <SuspensionNotice view={view} />
      <CrashHints status={view.status} />
      <RunnerNotice view={view} />
      <ModpackInstallNotice view={view} />
      <div ref={setTabContent} className="flex min-h-0 flex-1 flex-col pt-6">
        <ActiveTab />
      </div>
    </div>
  );
}
