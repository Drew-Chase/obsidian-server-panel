import { useActivityEvents } from "../../../api/activity";
import { ActivityLog } from "../../../components/activitylog/ActivityLog";
import { useInstanceId } from "../../../components/instance/useInstanceId";
import { Panel } from "../../../components/ui/Panel";

export function ActivityTab() {
  const id = useInstanceId();
  useActivityEvents(id);

  return (
    <div className="px-4 sm:px-8 pb-8">
      <Panel title="Activity">
        <ActivityLog scope={{ kind: "instance", instanceId: id }} />
      </Panel>
    </div>
  );
}
