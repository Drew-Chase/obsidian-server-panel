import { Button, Popover, Tabs } from "@heroui/react";
import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { useUnfinishedInstalls } from "../../api/modpackInstalls";
import { useNotifications } from "../../api/notifications";
import { useTasks } from "../../api/tasks";
import { UnfinishedInstallDialog } from "../modpack/UnfinishedInstallDialog";
import { Tip } from "../ui/Tip";
import { NotificationList } from "./NotificationList";
import { TaskList } from "./TaskList";

type ActivityTab = "notifications" | "tasks";

const BADGE = { accent: "bg-accent-tint text-accent", green: "bg-green/12 text-green", amber: "bg-amber/12 text-amber" };

function CountBadge({ count, tone }: { count: number; tone: keyof typeof BADGE }) {
  if (count === 0) return null;
  const palette = BADGE[tone];
  return <span className={`rounded-full px-1.5 font-mono text-[10px] leading-4 ${palette}`}>{count}</span>;
}

export function ActivityMenu() {
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<ActivityTab>("notifications");
  const [reviewing, setReviewing] = useState<number | null>(null);
  const notifications = useNotifications();
  const tasks = useTasks();
  const installs = useUnfinishedInstalls();

  const unread = (notifications.data ?? []).filter((item) => !item.read).length;
  const running = (tasks.data ?? []).filter((task) => task.status === "running").length;
  const unfinished = (installs.data ?? []).filter((install) => !install.running).length;
  const dot = unread > 0 ? "bg-accent" : unfinished > 0 ? "bg-amber" : running > 0 ? "bg-green animate-pulse" : null;
  const label = [
    "Activity",
    unread > 0 && `${unread} unread`,
    running > 0 && `${running} running`,
    unfinished > 0 && `${unfinished} unfinished ${unfinished === 1 ? "install" : "installs"}`,
  ].filter(Boolean).join(", ");

  return (
    <>
      <Popover isOpen={open} onOpenChange={setOpen}>
        <Tip label={label}>
          <Button
            variant="ghost"
            isIconOnly
            aria-label={label}
            className="relative size-11 rounded-control text-ink-3 hover:bg-raised hover:text-ink-1"
          >
            <Icon icon="lucide:bell" width={20} height={20} />
            {dot && <span className={`absolute top-2 right-2 size-2 rounded-full ring-2 ring-rail ${dot}`} />}
          </Button>
        </Tip>
        <Popover.Content placement="right bottom" className="w-96 rounded-panel border border-line-strong bg-input">
          <Popover.Dialog aria-label="Activity" className="p-0">
            <Tabs selectedKey={tab} onSelectionChange={(key) => setTab(String(key) as ActivityTab)}>
              <div className="border-b border-line px-3 pt-1">
                <Tabs.ListContainer>
                  <Tabs.List aria-label="Activity sections">
                    <Tabs.Tab id="notifications">
                      Notifications
                      <CountBadge count={unread} tone="accent" />
                      <Tabs.Indicator />
                    </Tabs.Tab>
                    <Tabs.Tab id="tasks">
                      Tasks
                      <CountBadge count={running} tone="green" />
                      <CountBadge count={unfinished} tone="amber" />
                      <Tabs.Indicator />
                    </Tabs.Tab>
                  </Tabs.List>
                </Tabs.ListContainer>
              </div>
              <Tabs.Panel id="notifications" className="p-0">
                <NotificationList />
              </Tabs.Panel>
              <Tabs.Panel id="tasks" className="p-0">
                <TaskList
                  onNavigate={() => setOpen(false)}
                  onReviewInstall={(instanceId) => {
                    setOpen(false);
                    setReviewing(instanceId);
                  }}
                />
              </Tabs.Panel>
            </Tabs>
          </Popover.Dialog>
        </Popover.Content>
      </Popover>
      <UnfinishedInstallDialog instanceId={reviewing} onClose={() => setReviewing(null)} />
    </>
  );
}
