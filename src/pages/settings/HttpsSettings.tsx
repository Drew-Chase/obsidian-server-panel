import { useHttps, type CertState, type HttpsView } from "../../api/https";
import { Chip } from "../../components/ui/Chip";
import { Panel } from "../../components/ui/Panel";
import type { Tone } from "../../components/ui/tone";

const STATES: Record<CertState, { label: string; tone: Tone; pulse?: boolean }> = {
  pending: { label: "Requesting certificate", tone: "amber", pulse: true },
  active: { label: "Certificate active", tone: "green" },
  expired: { label: "Certificate expired", tone: "rose" },
  failed: { label: "No certificate", tone: "rose" },
};

export function HttpsSettings() {
  const https = useHttps();
  return (
    <Panel title="HTTPS">
      {https.isPending ? (
        <div className="h-24 animate-shimmer rounded-control bg-raised" />
      ) : https.isError ? (
        <p className="text-sm text-rose">{https.error.message}</p>
      ) : (
        <HttpsDetails view={https.data} />
      )}
    </Panel>
  );
}

function HttpsDetails({ view }: { view: HttpsView }) {
  if (view.mode === "hosted") {
    return <p className="text-sm text-ink-2">The hosting platform serves this panel over HTTPS and renews its certificate.</p>;
  }
  if (view.mode === "off") {
    return (
      <p className="text-sm leading-relaxed text-ink-2">
        The panel serves plain HTTP. Set <code>OBSIDIAN_ACME_DOMAIN</code> to a domain that points at this machine and it gets and
        renews a free Let's Encrypt certificate by itself, or put a reverse proxy with HTTPS in front of it.
      </p>
    );
  }
  const state = view.state ? STATES[view.state] : null;
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap gap-2">
        {state && (
          <Chip tone={state.tone} pulse={state.pulse}>
            {state.label}
          </Chip>
        )}
        {view.staging && <Chip tone="amber">Staging · not trusted by browsers</Chip>}
      </div>
      <dl className="grid grid-cols-[8rem_1fr] gap-x-4 gap-y-3 text-sm">
        <Row label="Domains" value={view.domains.join(", ")} />
        <Row label="HTTPS port" value={view.https_port === null ? "—" : String(view.https_port)} />
        <Row label="Contact" value={view.email ?? "None"} />
        <Row label="Issuer" value={view.issuer ?? "—"} />
        <Row label="Valid from" value={formatDate(view.not_before)} />
        <Row label="Expires" value={formatDate(view.not_after)} />
        <Row label="Renews" value={formatDate(view.renews_at)} />
      </dl>
      {view.last_error && (
        <p className="text-sm break-words text-rose">
          {view.state === "active" ? "Renewal failed" : "Request failed"}
          {view.last_error_at && ` ${new Date(view.last_error_at).toLocaleString()}`}: {view.last_error}
        </p>
      )}
      <p className="text-xs leading-relaxed text-ink-3">
        Set by the <code>OBSIDIAN_ACME_*</code> environment variables, so it is read-only here. Let's Encrypt checks the domain on
        port 443, so that port must reach the panel's HTTPS port. The plain HTTP port redirects to HTTPS.
      </p>
    </div>
  );
}

function formatDate(value: string | null): string {
  return value ? new Date(value).toLocaleString() : "—";
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt className="self-center font-mono text-[11px] tracking-wider text-ink-3 uppercase">{label}</dt>
      <dd className="min-w-0 truncate font-mono text-ink-1" title={value}>
        {value}
      </dd>
    </>
  );
}
