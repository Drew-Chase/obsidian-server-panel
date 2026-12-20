import { cn } from "@heroui/react";
import { useSearchParams } from "react-router";
import { useInstance } from "../../../api/instances";
import { isBedrock } from "../../../api/loaders";
import { useInstanceId } from "../../../components/instance/useInstanceId";
import { SectionTabs, type SectionTab } from "../../../components/ui/SectionTabs";
import { FilesTab } from "./FilesTab";
import { InstalledContentPanel } from "./InstalledContentPanel";

type Section = "content" | "files";

const TABS: SectionTab<Section>[] = [
  { id: "content", label: "Content" },
  { id: "files", label: "Files" },
];

export function ContentTab() {
  const [params, setParams] = useSearchParams();
  const instance = useInstance(useInstanceId());
  const filesOnly = isBedrock(instance.data?.loader);
  const section: Section = filesOnly || params.get("section") === "files" ? "files" : "content";

  return (
    <div
      className={cn(
        "flex min-h-0 flex-1 flex-col gap-6",
        // Files fill the screen below the header and scroll inside their own panes, like the console.
        section === "files" && "lg:h-[calc(100dvh_-_var(--instance-top-h,0px)_-_1.5rem)] lg:min-h-[32rem] lg:flex-none",
      )}
    >
      {!filesOnly && (
        <SectionTabs
          label="Content sections"
          tabs={TABS}
          value={section}
          onChange={(next) => setParams({ section: next }, { replace: true })}
          className="mx-4 sm:mx-8 mt-2"
        />
      )}
      {section === "files" ? <FilesTab /> : <InstalledContentPanel />}
    </div>
  );
}
