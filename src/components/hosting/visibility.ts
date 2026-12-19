import type { Health, ManagedSetting } from "../../api/types";

/** What the UI shows. A hosted panel hides what the hosting provider runs: UPnP, firewalls, ports and paths. */
export interface Visibility {
  hosted: boolean;
  upnp: boolean;
  firewallHints: boolean;
  publicUrl: boolean;
  backupsDir: boolean;
  provisioning: boolean;
  portRanges: boolean;
  suspendServer: boolean;
  dataPaths: boolean;
}

type HealthLike = Pick<Health, "hosted" | "hosting"> | undefined;

export function isManaged(health: HealthLike, setting: ManagedSetting): boolean {
  return health?.hosting?.managed.includes(setting) ?? false;
}

export function visibility(health: HealthLike): Visibility {
  const hosted = health?.hosted === true;
  const shown = (setting: ManagedSetting) => !hosted && !isManaged(health, setting);
  return {
    hosted,
    upnp: shown("upnp"),
    firewallHints: !hosted,
    publicUrl: shown("public_url"),
    backupsDir: shown("backups_dir"),
    provisioning: shown("service_tokens"),
    portRanges: shown("port_ranges"),
    suspendServer: shown("suspension"),
    dataPaths: shown("data_paths"),
  };
}

/** Java players reach a hosted server by name, so its game port is internal. Bedrock still needs a published port. */
export function showsGamePort(view: Visibility, loader: string | null): boolean {
  return !view.hosted || loader === "bedrock";
}

/** A hosted panel gives a Java server an address label; elsewhere the address is the panel's host and the port. */
export function showsSlug(view: Visibility, loader: string | null): boolean {
  return view.hosted && loader !== "bedrock";
}
