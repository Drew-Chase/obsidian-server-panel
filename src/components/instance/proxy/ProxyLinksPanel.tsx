import { Button } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useMemo, useState } from "react";
import { Link } from "react-router";
import { useInstances, type InstanceView } from "../../../api/instances";
import { isProxy } from "../../../api/loaders";
import { useSetProxyLinks, type LinkRequest, type ProxyNetwork } from "../../../api/proxy";
import { FormField } from "../FormField";
import { LOADER_META, versionChip } from "../../runtime/loaderMeta";
import { Chip } from "../../ui/Chip";
import { GhostButton } from "../../ui/GhostButton";
import { Panel } from "../../ui/Panel";
import { PrimaryButton } from "../../ui/PrimaryButton";
import { SearchSelect } from "../../ui/SearchSelect";
import { SwitchRow } from "../../ui/SwitchRow";
import { isActive } from "../status";
import { ForwardingSummary } from "./ForwardingSummary";

interface DraftLink {
  server_id: number;
  name: string;
  fallback: boolean;
}

const NAME_PATTERN = /^[a-z0-9_-]{0,32}$/;

function draftOf(network: ProxyNetwork): DraftLink[] {
  return network.servers.map(({ server_id, name, fallback }) => ({ server_id, name, fallback }));
}

function sameLinks(a: DraftLink[], b: DraftLink[]): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

interface ProxyLinksPanelProps {
  proxy: InstanceView;
  network: ProxyNetwork;
}

export function ProxyLinksPanel({ proxy, network }: ProxyLinksPanelProps) {
  const instances = useInstances();
  const save = useSetProxyLinks(proxy.id);
  const saved = useMemo(() => draftOf(network), [network]);
  const [draft, setDraft] = useState<DraftLink[] | null>(null);
  const links = draft ?? saved;
  const dirty = draft !== null && !sameLinks(draft, saved);
  const invalid = links.find((link) => !NAME_PATTERN.test(link.name.trim()));

  const byId = useMemo(() => new Map((instances.data ?? []).map((view) => [view.id, view])), [instances.data]);
  const candidates = (instances.data ?? [])
    .filter((view) => view.id !== proxy.id && !isProxy(view.loader) && !links.some((link) => link.server_id === view.id))
    .map((view) => ({ id: String(view.id), label: view.name, detail: `${LOADER_META[view.loader].label} · ${view.mc_version} · port ${view.port}` }));
  const running = [proxy, ...links.map((link) => byId.get(link.server_id))].filter(
    (view): view is InstanceView => view !== undefined && isActive(view.status),
  );

  const edit = (serverId: number, change: Partial<DraftLink>) =>
    setDraft(links.map((link) => (link.server_id === serverId ? { ...link, ...change } : link)));
  const add = (value: string | null) => {
    if (value !== null) setDraft([...links, { server_id: Number(value), name: "", fallback: links.length === 0 }]);
  };
  const remove = (serverId: number) => setDraft(links.filter((link) => link.server_id !== serverId));
  const submit = () => {
    const body: LinkRequest[] = links.map((link) => ({ server_id: link.server_id, name: link.name.trim() || null, fallback: link.fallback }));
    save.mutate(body, { onSuccess: () => setDraft(null) });
  };

  return (
    <Panel title="Linked servers">
      <div className="space-y-5">
        <p className="text-sm text-ink-2">
          Players join {proxy.name} on port {proxy.port} and are sent to these servers. Each linked server only listens on
          127.0.0.1 and runs in offline mode, so players can reach it only through the proxy.
        </p>
        <ForwardingSummary proxy={proxy} network={network} />
        {links.length === 0 ? (
          <p className="rounded-control border border-dashed border-line-strong p-4 text-sm text-ink-3">
            No servers are linked yet. Add one below.
          </p>
        ) : (
          <ul className="divide-y divide-line rounded-control border border-line">
            {links.map((link) => {
              const view = byId.get(link.server_id);
              const linked = network.servers.find((server) => server.server_id === link.server_id);
              return (
                <li key={link.server_id} className="grid grid-cols-1 items-center gap-3 p-3 md:grid-cols-[minmax(0,1fr)_14rem_auto_auto]">
                  <div className="min-w-0">
                    <Link to={`/instances/${link.server_id}`} className="block truncate text-sm font-medium text-ink-0 hover:text-accent">
                      {view?.name ?? linked?.server_name ?? `Server ${link.server_id}`}
                    </Link>
                    {view && (
                      <span className="mt-1 flex flex-wrap gap-1.5">
                        <Chip tone="secondary">{LOADER_META[view.loader].label}</Chip>
                        <Chip>{versionChip(view.loader, view.mc_version)}</Chip>
                        <Chip>PORT {view.port}</Chip>
                      </span>
                    )}
                  </div>
                  <FormField
                    label="Name in the proxy"
                    value={link.name}
                    onChange={(name) => edit(link.server_id, { name })}
                    placeholder={linked?.name ?? "made from the server name"}
                    error={NAME_PATTERN.test(link.name.trim()) ? null : "Lowercase letters, digits, - and _ only"}
                    isDisabled={save.isPending}
                  />
                  <SwitchRow
                    label="Fallback"
                    isSelected={link.fallback}
                    onChange={(fallback) => edit(link.server_id, { fallback })}
                    isDisabled={save.isPending}
                    className="py-0"
                  />
                  <Button
                    isIconOnly
                    variant="ghost"
                    aria-label={`Unlink ${view?.name ?? link.server_id}`}
                    onPress={() => remove(link.server_id)}
                    isDisabled={save.isPending}
                  >
                    <Icon icon="lucide:unlink" width={16} height={16} />
                  </Button>
                </li>
              );
            })}
          </ul>
        )}
        <SearchSelect
          label="Add a server"
          options={candidates}
          value={null}
          onChange={add}
          placeholder={instances.isLoading ? "Loading servers…" : candidates.length ? "Search your servers" : "No other servers to link"}
          emptyText="No server matches"
          isDisabled={save.isPending || candidates.length === 0}
        />
        <p className="text-xs text-ink-3">
          Players join a fallback server first, and move to the next fallback when it goes down. Linking changes each server&apos;s
          online-mode and server-ip, and the old values come back when it is unlinked.
        </p>
        {running.length > 0 && dirty && (
          <p className="flex items-center gap-2 text-xs text-amber">
            <Icon icon="lucide:rotate-cw" width={14} height={14} />
            Restart {running.map((view) => view.name).join(", ")} after saving for the change to take effect.
          </p>
        )}
        {save.error && <p className="text-sm text-rose">{save.error.message}</p>}
        <div className="flex justify-end gap-2">
          {dirty && <GhostButton onPress={() => setDraft(null)}>Discard</GhostButton>}
          <PrimaryButton isDisabled={!dirty || invalid !== undefined} isPending={save.isPending} onPress={submit}>
            Save links
          </PrimaryButton>
        </div>
      </div>
    </Panel>
  );
}
