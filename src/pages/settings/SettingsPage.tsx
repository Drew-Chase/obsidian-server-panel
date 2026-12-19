import { cn } from "@heroui/react";
import { useEffect, useMemo, type ComponentType, type MouseEvent } from "react";
import { Link, Navigate, useLocation, useNavigate, useParams } from "react-router";
import { useCurrentUser, useHealth } from "../../api/session";
import { useSmoothScroll } from "../../components/layout/SmoothScroll";
import { KEEP_SCROLL } from "../../components/layout/useScrollReset";
import { PageHeader } from "../../components/ui/PageHeader";
import { AccountSettings } from "./AccountSettings";
import { ActivitySettings } from "./ActivitySettings";
import { BackupSettings } from "./BackupSettings";
import { DatabaseSettings } from "./DatabaseSettings";
import { DatabaseHostsSettings } from "./DatabaseHostsSettings";
import { GeneralSettings } from "./GeneralSettings";
import { HttpsSettings } from "./HttpsSettings";
import { JavaSettings } from "./JavaSettings";
import { ProvisioningSettings } from "./ProvisioningSettings";
import { SecuritySettings } from "./SecuritySettings";
import { SmtpSettings } from "./SmtpSettings";
import { SsoSettings } from "./SsoSettings";
import { UpdateSettings } from "./UpdateSettings";
import { UsersSettings } from "./UsersSettings";
import { useSettingsScrollSpy } from "./useSettingsScrollSpy";
import { useVisibility } from "../../api/hosting";

interface Section {
  label: string;
  component: ComponentType;
}

const SECTIONS: Record<string, Section> = {
  general: { label: "General", component: GeneralSettings },
  smtp: { label: "Email (SMTP)", component: SmtpSettings },
  java: { label: "Java", component: JavaSettings },
};

const UPDATES_SECTION: Section = { label: "Updates", component: UpdateSettings };
const DATABASE_SECTION: Section = { label: "Database", component: DatabaseSettings };
const BACKUPS_SECTION: Section = { label: "Backups", component: BackupSettings };
const DATABASE_HOSTS_SECTION: Section = { label: "Database hosts", component: DatabaseHostsSettings };
const USERS_SECTION: Section = { label: "Users", component: UsersSettings };
const ACTIVITY_SECTION: Section = { label: "Activity", component: ActivitySettings };
const SECURITY_SECTION: Section = { label: "Security", component: SecuritySettings };
const HTTPS_SECTION: Section = { label: "HTTPS", component: HttpsSettings };
const SSO_SECTION: Section = { label: "Single sign-on", component: SsoSettings };
const PROVISIONING_SECTION: Section = { label: "Provisioning", component: ProvisioningSettings };
const ACCOUNT_SECTION: Section = { label: "Account", component: AccountSettings };

const ADMIN_ONLY_KEYS = ["updates", "users", "security", "https", "sso", "provisioning", "activity", "backups", "database", "database-hosts"];
const DEFAULT_SECTION = "general";

export function SettingsPage() {
  const { section = DEFAULT_SECTION } = useParams();
  const location = useLocation();
  const navigate = useNavigate();
  const health = useHealth();
  const currentUser = useCurrentUser();
  const smoothScroll = useSmoothScroll();
  const isAdmin = currentUser.data?.is_admin === true;
  const showUpdates = health.data?.updater_enabled === true && isAdmin;
  const { provisioning } = useVisibility();
  const sections = useMemo<Record<string, Section>>(
    () => ({
      ...SECTIONS,
      ...(showUpdates ? { updates: UPDATES_SECTION } : {}),
      ...(isAdmin
        ? {
            users: USERS_SECTION,
            security: SECURITY_SECTION,
            https: HTTPS_SECTION,
            sso: SSO_SECTION,
            ...(provisioning ? { provisioning: PROVISIONING_SECTION } : {}),
            activity: ACTIVITY_SECTION,
            backups: BACKUPS_SECTION,
            database: DATABASE_SECTION,
            "database-hosts": DATABASE_HOSTS_SECTION,
          }
        : {}),
      account: ACCOUNT_SECTION,
    }),
    [showUpdates, isAdmin, provisioning],
  );
  const keys = Object.keys(sections);
  const keysKey = keys.join("|");
  const active = useSettingsScrollSpy(keys, section);
  const content = useMemo(
    () =>
      Object.entries(sections).map(([key, entry]) => {
        const Component = entry.component;
        return (
          <section key={key} id={key} className="scroll-mt-6">
            <Component />
          </section>
        );
      }),
    [sections],
  );

  useEffect(() => {
    if (active !== section) navigate(`/settings/${active}`, { replace: true, state: KEEP_SCROLL });
  }, [active]);

  useEffect(() => {
    if (location.state?.keepScroll) return;
    document.getElementById(section)?.scrollIntoView({ block: "start" });
  }, [location.key, keysKey]);

  if (!(section in sections)) {
    const loading = health.isPending || currentUser.isPending;
    if (loading && ADMIN_ONLY_KEYS.includes(section)) {
      return <div className="mx-auto h-64 max-w-[1920px] animate-shimmer rounded-panel bg-raised" />;
    }
    return <Navigate to="/settings" replace />;
  }

  const jumpTo = (key: string) => (event: MouseEvent) => {
    event.preventDefault();
    const target = document.getElementById(key);
    if (!target) return;
    if (smoothScroll) smoothScroll.scrollTo(target, { offset: 0 });
    else target.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  return (
    <div className="mx-auto w-full max-w-[1920px]">
      <PageHeader title="Settings" subtitle="Panel defaults, outgoing email, Java runtimes, users and your account." />
      <div className="flex flex-col gap-8 px-4 sm:px-8 pb-8 md:flex-row">
        <nav
          className="flex max-w-full gap-1 overflow-x-auto [scrollbar-width:none] md:sticky md:top-6 md:h-fit md:w-52 md:shrink-0 md:flex-col md:overflow-visible"
          aria-label="Settings sections"
        >
          {Object.entries(sections).map(([key, entry]) => (
            <Link
              key={key}
              to={`/settings/${key}`}
              onClick={jumpTo(key)}
              aria-current={key === active ? "page" : undefined}
              className={cn(
                "shrink-0 whitespace-nowrap rounded-control px-3 py-2 text-sm font-medium transition-colors",
                key === active ? "bg-raised text-ink-0" : "text-ink-3 hover:bg-raised hover:text-ink-1",
              )}
            >
              {entry.label}
            </Link>
          ))}
        </nav>
        <div className="mx-auto flex w-full min-w-0 max-w-4xl flex-1 flex-col gap-8">{content}</div>
      </div>
    </div>
  );
}
