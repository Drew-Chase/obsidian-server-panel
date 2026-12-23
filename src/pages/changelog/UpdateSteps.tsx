import { Icon } from "@iconify-icon/react";
import type { ReactNode } from "react";
import type { Release, UpdateMethod } from "../../api/updates";
import { CopyButton } from "../../components/ui/CopyButton";
import { InstallUpdate } from "../../components/updates/InstallUpdate";
import { COMPOSE_UPDATE, PANEL_IMAGE, pinnedImage } from "./changelog";

interface UpdateStepsProps {
  method: UpdateMethod;
  release: Release;
}

export function UpdateSteps({ method, release }: UpdateStepsProps) {
  if (method === "managed") return null;
  return (
    <section aria-label="How to update" className="mt-6 space-y-4 border-t border-line pt-5">
      <h3 className="text-base font-semibold text-ink-0">How to update</h3>
      {method === "install" && <InstallSteps version={release.version} />}
      {method === "docker" && <DockerSteps version={release.version} />}
      {method === "manual" && <ManualSteps url={release.url} />}
    </section>
  );
}

function InstallSteps({ version }: { version: string }) {
  return (
    <>
      <p className="text-sm leading-relaxed text-ink-2">
        The panel downloads v{version} and restarts in place. Running Minecraft servers keep running, and each one suggests a restart
        when its supervisor is too old for the new panel.
      </p>
      <InstallUpdate version={version} />
    </>
  );
}

function DockerSteps({ version }: { version: string }) {
  return (
    <>
      <p className="flex gap-2.5 rounded-control border border-amber/30 bg-amber/10 px-3 py-2.5 text-sm leading-relaxed text-ink-1">
        <Icon icon="lucide:triangle-alert" width={16} height={16} className="mt-0.5 shrink-0 text-amber" />
        <span>
          Updating the container stops every Minecraft server it runs. Servers set to start with the panel come back when it boots.
        </span>
      </p>
      <p className="text-sm leading-relaxed text-ink-2">
        A Docker container never updates itself. Pull the new image and create the container again; your data stays in its volume.
      </p>
      <ol className="space-y-5">
        <Step number={1} title="On the latest tag">
          <Command value={COMPOSE_UPDATE} />
          <p>
            <code>docker compose restart</code> keeps the old image. When the service sets <code>pull_policy: always</code>,{" "}
            <code>docker compose up -d</code> pulls the new image by itself.
          </p>
        </Step>
        <Step number={2} title="Pinned to a version">
          <p>Change the image tag in your compose file to the new version first, then run the command above.</p>
          <Command value={`image: ${pinnedImage(version)}`} />
        </Step>
        <Step number={3} title="Started with docker run">
          <p>Pull the image, remove the container and run your <code>docker run</code> command again.</p>
          <Command value={`docker pull ${PANEL_IMAGE}:latest`} />
        </Step>
      </ol>
    </>
  );
}

function ManualSteps({ url }: { url: string }) {
  return (
    <p className="text-sm leading-relaxed text-ink-2">
      This build has no installer. Download the release from{" "}
      <a href={url} target="_blank" rel="noopener noreferrer" className="text-accent underline-offset-2 hover:underline">
        GitHub
      </a>{" "}
      and replace the binary, then start the panel again. Running Minecraft servers keep running meanwhile.
    </p>
  );
}

function Step({ number, title, children }: { number: number; title: string; children: ReactNode }) {
  return (
    <li className="flex gap-3">
      <span className="grid size-6 shrink-0 place-items-center rounded-full bg-raised font-mono text-[11px] font-semibold text-ink-1">
        {number}
      </span>
      <div className="min-w-0 flex-1 space-y-2 text-sm leading-relaxed text-ink-2 [&_p_code]:rounded [&_p_code]:bg-raised [&_p_code]:px-1 [&_p_code]:font-mono [&_p_code]:text-[0.85em] [&_p_code]:text-ink-1">
        <p className="font-medium text-ink-0">{title}</p>
        {children}
      </div>
    </li>
  );
}

function Command({ value }: { value: string }) {
  return (
    <div className="flex items-center gap-2 rounded-control border border-line bg-input py-1.5 pr-1.5 pl-3">
      <code className="min-w-0 flex-1 overflow-x-auto font-mono text-xs whitespace-nowrap text-ink-1 [scrollbar-width:none]">{value}</code>
      <CopyButton value={value} aria-label={`Copy ${value}`} />
    </div>
  );
}
