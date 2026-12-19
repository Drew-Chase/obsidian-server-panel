import { Icon } from "@iconify-icon/react";
import { useState } from "react";
import { hasPermission, type InstanceView } from "../../api/instances";
import { GhostButton } from "../ui/GhostButton";
import { Tip } from "../ui/Tip";
import { CloneServerDialog } from "./CloneServerDialog";
import { SaveTemplateDialog } from "./SaveTemplateDialog";

type Open = "clone" | "template" | null;

/** Clone and template buttons beside the power controls, for anyone who may read the server's files. */
export function CopyActions({ view }: { view: InstanceView }) {
  const [open, setOpen] = useState<Open>(null);
  if (!hasPermission(view, "files.read") || view.status.installing) return null;
  const close = () => setOpen(null);
  return (
    <div className="flex gap-2">
      <Tip label="Clone server" placement="top">
        <GhostButton isIconOnly aria-label="Clone server" className="size-10" onPress={() => setOpen("clone")}>
          <Icon icon="lucide:copy" width={16} height={16} />
        </GhostButton>
      </Tip>
      <Tip label="Save as template" placement="top">
        <GhostButton isIconOnly aria-label="Save as template" className="size-10" onPress={() => setOpen("template")}>
          <Icon icon="lucide:layout-template" width={16} height={16} />
        </GhostButton>
      </Tip>
      {open === "clone" && <CloneServerDialog view={view} onClose={close} />}
      {open === "template" && <SaveTemplateDialog view={view} onClose={close} />}
    </div>
  );
}
