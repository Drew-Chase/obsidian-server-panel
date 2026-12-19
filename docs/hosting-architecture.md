# Hosting architecture

Status: **decided** (closes the "Routing design" roadmap item). The shared types live in
`crates/obsidian-hosting-api`. Where this document and that crate disagree, the crate wins and
this document is the bug.

## Topology

One host VPS runs Docker and the `obsidian-host` agent. Every customer account gets its own
Obsidian panel container (`acct-{account}`), and that account's Minecraft servers run as
processes inside it, as they do on a self-hosted panel.

```
Internet ──25565──► agent: Minecraft router ──(PROXY v2)──► acct-drew:<internal port>
         ──443────► agent: HTTPS proxy (*.{domain}) ──────► acct-drew:1421
         ──80─────► agent: redirect to 443
         ──pool───► Docker published ports (TCP+UDP) ─────► acct-drew:<same port>
billing ──► agent billing API (service token)
panel   ──► agent panel API (per-account token)
```

- The agent runs with **host networking**. The routers then see real client addresses, with no
  `docker-proxy` in the path, and reach every account container by its bridge IP.
- Account containers share one bridge network, `obsidian-hosting`, created with
  `com.docker.network.bridge.enable_icc=false`. Accounts cannot connect to each other.
  Traffic between the host and a container is not inter-container traffic, so the routers still
  reach every container. The ignored test `docker_network_isolates_accounts_but_not_the_host`
  (`cargo test -p obsidian-host -- --ignored docker`) checks both directions; it passed on Docker
  29.1 on 2026-12-19.
- A panel reaches the agent at the `obsidian-hosting` bridge's gateway address, which the agent
  reads from the network and injects as `OBSIDIAN_HOST_AGENT_URL`. The agent binds its panel API
  to that address only, never to a public interface, and a host firewall must accept that port
  from the bridge subnet. `host.docker.internal` (`host-gateway`) is not used: it resolves to the
  default `docker0` gateway, which that bind does not cover.

## Names and addresses

| What                | Address                                 |
|---------------------|-----------------------------------------|
| Panel               | `https://{account}.{domain}`            |
| Java server         | `{server}.{account}.{domain}` (25565)   |
| Bedrock, voice, etc | `{account}.{domain}:{published port}`   |
| SFTP                | `{account}.{domain}:{sftp port}`        |

`{domain}` is configuration (`OBSIDIAN_HOSTED_DOMAIN` and the agent's `domain`), because it is not
chosen yet. It may itself be a subdomain such as `mc.example.com`.

**Slugs.** `{account}` and `{server}` are DNS labels:

- `a-z`, `0-9` and `-`, with no `-` at either end, and no `--` in positions 3–4 (that form is
  reserved for encoded labels such as `xn--`, which browsers render as other text).
- Servers: 1–63 characters. Accounts: 1–58, so that `acct-{account}` is still one DNS label.
- The domain is limited to 130 characters, so every `{server}.{account}.{domain}` fits in 253.
- New names also go through **policy**: a reserved list (`ACCOUNT_RESERVED`, such as `www`,
  `api`, `panel`, `mail`, `status` and `play`; `SERVER_RESERVED` is only `www` and `localhost`,
  so `play.drew.{domain}` stays possible), and an abuse filter (`rustrict`, moderate or
  worse, with hyphens read as spaces).
- Deserialisation checks syntax only. Names accepted earlier must stay readable when the lists
  or the filter grow, so only `parse_new` applies policy.
- Account slugs are globally unique, and the agent owns them. Server slugs are unique within an
  account, and the panel owns them. After a rename the old slug stays as an alias for 7 days.

## Java: the hostname router

No SRV records. Every Java server shares port 25565, and the router picks the backend from the
host name in the handshake:

1. Read the handshake. Strip Forge's `\0FML…\0` markers and any trailing dot, then lower-case the name.
2. `Domain::resolve` maps the name to `(account, server)`, and the account's `RouteSet` maps the
   server slug or alias to an `internal_port`.
3. Connect to the container's IP at that port. If the route has `proxy_protocol`, write a
   PROXY v2 header, then replay the bytes already read and copy both ways.

The backend account always comes from the host name, which the panel cannot choose. A panel can
only route its own names to its own container.

| Case                                  | Router answer                                    |
|---------------------------------------|--------------------------------------------------|
| Unknown host or server                | Status "No server at this address", login disconnect |
| Route exists, connection refused      | Status "Server offline", login disconnect        |
| Legacy `0xFE` ping                    | Close                                            |
| No handshake within 5 s               | Close                                            |
| Over the connection limits            | Close                                            |

The router and the HTTPS proxy live in `crates/obsidian-router`. Each limits open connections per
client (16 on 25565, 64 on 443, counting IPv6 clients per /64) and in total, and the agent swaps
their routing table whole while connections run: open games and WebSockets keep their backend,
and only new connections see the change.

**Wake on join.** A sleeping server keeps its route, with `sleeping: true`. The panel's sleep
listener holds the same internal port, answers status pings, and starts the server when someone
logs in. The flag only feeds `RouteStatus` (`asleep`). The router connects the same way either
way, and the sleep listener accepts connections with or without a PROXY v2 header.

## Traffic without a host name

Bedrock (Geyser), voice chat (Simple Voice Chat), Votifier and SFTP carry no host name, so each
needs its own host port.

- The agent assigns ports from a host pool. Each port is published for **TCP and UDP**, and maps
  to the **same number** inside the container, so plugins that advertise their port advertise
  the right one.
- The tier sets how many: 2, 4, 8 or 10. The panel only lets extra ports, Geyser and voice chat
  bind ports from `OBSIDIAN_PUBLISHED_PORTS` (`30001/both,30002/both`).
- SFTP gets one more port on top of the tier, mapped to the panel's SFTP port inside the
  container. The panel shows it from `OBSIDIAN_SFTP_PUBLIC_PORT`.
- Players connect to `{account}.{domain}:{port}`. A server host also resolves to the host, so
  `{server}.{account}.{domain}:{port}` works too.

## DNS

Each account owns two records. Servers need none of their own.

| Name                    | Type        | Value       |
|-------------------------|-------------|-------------|
| `{account}.{domain}`    | A (+ AAAA)  | host IP     |
| `*.{account}.{domain}`  | A (+ AAAA)  | host IP     |

- Records are **DNS-only**. Cloudflare's proxy cannot carry Minecraft traffic, and it would
  terminate TLS with its own certificate.
- The TTL is 60 s, so an IP change reaches players within minutes.
- Per-account records, not one zone-wide wildcard, keep a later second host possible: an account
  points wherever its container runs.
- **Record limits.** Free Cloudflare zones created on or after 2024-09-01 hold 200 records. Older
  free zones hold 1,000, and Pro holds 3,500. Two records per account fits about 100 accounts on a
  new free zone, and **with IPv6 it is four records, so about 50 accounts**. Some accounts now get
  an account-wide quota instead. The API does not report the limit, so the agent takes it from
  `cloudflare.record_limit` (default 200), counts the zone's records before each new account, and
  refuses the account when its records would not fit.
- **API rate limit.** Cloudflare allows 1,200 requests per 5 minutes per user. The agent's client
  (`governor`) stays below 1,000.
- **Drift repair.** Every 15 minutes the agent compares the records with its registry and fixes
  any difference. Records it creates carry the comment `managed by obsidian-host`. It deletes
  only marked records, apart from strays on an account's own names, and adopts an unmarked record
  on an account's name by updating it.
- **Host IP change.** The host's addresses come from the agent's configuration, or from the
  default-route interface when unset. When they change, the next drift pass re-points every
  account's records: 200 updates fit in one rate-limit window. A fixed or floating IP avoids the
  gap entirely.

## IPv6

When the host has a public IPv6 address, each account gets AAAA records next to its A records,
and the routers listen on both families. Published ports need Docker's `ip6tables` (the default
since Docker 27), or `docker-proxy` hides the client address. Without IPv6 the agent writes no
AAAA records.

## Real player IPs: PROXY protocol v2

Behind the router every connection comes from the agent. A route sets `proxy_protocol` only when
the panel has configured that server to expect the header, because a server that does not expect
it drops the connection.

| Server type                         | Support | Setting the panel writes before launch            |
|-------------------------------------|---------|---------------------------------------------------|
| Paper, Purpur, Folia (1.19+)        | Yes     | `proxies.proxy-protocol: true` in `config/paper-global.yml` |
| Velocity (Custom Jar)               | Yes     | `haproxy-protocol = true` in `velocity.toml`       |
| Sleep listener                      | Yes     | Accepts the header on every port                  |
| Paper before 1.19                   | Not managed | Its older `paper.yml` layout is not written    |
| Spigot, CraftBukkit                 | No      | —                                                 |
| Vanilla, Fabric, Quilt, Forge, NeoForge | No  | —                                                 |

Servers without support see the agent's address. IP bans, per-IP limits and `/ban-ip` then act on
every player at once, and the panel says so. Mods that add support exist, but the panel does not
manage them. A server with PROXY protocol enabled trusts the header from any client, so its game
port must never be published. Only the router reaches it.

## TLS

- The agent holds one certificate for `{domain}` and `*.{domain}`. It is issued and renewed by ACME
  DNS-01 through Cloudflare (`_acme-challenge.{domain}`), because a wildcard needs DNS-01.
- The wildcard covers every panel host `{account}.{domain}`. It does not cover server hosts, and
  they need none, because Minecraft does not use TLS. Maps are served through the panel host.
- The private key stays on the host and never enters a customer container. The HTTPS proxy sets
  `X-Forwarded-For` and `X-Forwarded-Proto`, and the agent puts its bridge gateway address in the
  panel's `OBSIDIAN_TRUSTED_PROXIES`.
- Self-hosted panels instead use built-in ACME (TLS-ALPN-01) for their own domain.

## Tiers and limits

A tier lives in the agent's `tiers.toml` and becomes `Tier { id, name, memory_mb,
cpu_millicores, disk_gb, published_ports }`.

- **Memory.** `memory_mb` is the heap budget the customer buys. The panel refuses servers whose
  maximum heaps add up to more (`OBSIDIAN_MEMORY_LIMIT_MB`). The container limit is larger,
  `memory_mb × 1.25 + 512 MB` (`AccountLimits::container_memory_mb`), covering each JVM's off-heap
  memory and the panel itself, so a fully committed budget does not trigger the OOM killer. Swap is
  off.
- **CPU.** `--cpus` (NanoCPUs) on the container. An account's servers share it.
- **Disk.** Docker cannot cap a named volume on ext4. The agent measures each volume, and the
  panel enforces `OBSIDIAN_DISK_QUOTA_GB` on uploads, SFTP writes, installs, extraction and local
  backups. It is a soft limit: a running server can overshoot until the next check.
- **Ports.** `published_ports`, plus the SFTP port.
- Changing tier recreates the container and keeps the volume. That stops the account's servers,
  and the billing API reports it.

The shipped `tiers.toml` holds placeholder numbers until real ones are chosen.

## Trust model

| Boundary                    | Enforced by                                                         |
|-----------------------------|---------------------------------------------------------------------|
| Host ↔ accounts             | Docker containers: no privileges, no Docker socket, memory/CPU limits |
| Account ↔ account           | Separate containers on a bridge with inter-container traffic off    |
| Server ↔ server in an account, and ↔ the panel's data | Landlock, applied by the runner before Java starts |
| Panel ↔ agent               | Per-account bearer token. The agent takes the account from the token, never from the request |
| Billing ↔ agent             | Service token. The billing API is not exposed to the internet       |

- **Landlock.** On Linux the runner starts Java through `obsidian sandbox-exec`. Each server can
  write only to its own folder and a private tmp folder, and can read its Java runtime and the
  system libraries. It cannot read the panel's database, secrets, or other servers' folders (and
  so their RCON passwords). On kernels with Landlock ABI 4 (Linux 6.7+), TCP bind is limited to
  the server's own ports. On older kernels the panel shows a warning. Docker's default seccomp
  profile allows the `landlock_*` syscalls on Docker 29.1 (older releases may not). Checked with every
  capability dropped, as the agent starts account containers: writes outside the allowed folders were
  refused. The sandbox reports when it cannot apply, rather
  than failing open silently.
- **Allowed paths are not a way out.** `/proc` is readable, but Landlock also refuses ptrace
  access outside the server's own domain, so `/proc/<pid>/environ`, `fd` and `mem` of the panel
  (which holds `OBSIDIAN_HOST_AGENT_TOKEN`) and of other servers stay closed. Paths reached
  through `/proc/<pid>/root` or symlinks are checked where they resolve. No directory the panel
  writes secrets to may be on the read-only list.
- **Not covered.** Servers in one account share its network namespace, so they can connect to
  each other's ports and to the panel's HTTP API, which still requires authentication. They also
  compete for the account's CPU and memory. Both are within one customer.
- **The agent is root-equivalent**, because it holds the Docker socket and the Cloudflare token.
  It runs only on the host, its billing API listens on localhost or a private interface, and the
  Cloudflare token is limited to `Zone.DNS:Edit` on the one zone.
- **A hostile panel** (a customer with a shell in their own container) can push any `RouteSet`
  for its own account. It cannot claim another account's names, reach another account's
  container, or read the certificate key.

## Agent API

Paths are constants in `obsidian_hosting_api::paths`. Every request carries
`Authorization: Bearer <token>`.

| Caller  | Method and path                         | Body → response                      |
|---------|-----------------------------------------|--------------------------------------|
| Panel   | `PUT /api/v1/panel/routes`              | `RouteSet` → `RouteStatusReport`     |
| Panel   | `GET /api/v1/panel/routes/status`       | → `RouteStatusReport`                |
| Panel   | `GET /api/v1/panel/account`             | → `AccountInfo`                      |
| Billing | `POST /api/v1/accounts`                 | `AccountSpec` → account              |
| Billing | `GET`, `DELETE /api/v1/accounts/{slug}` |                                      |
| Billing | `PUT /api/v1/accounts/{slug}/tier`      |                                      |
| Billing | `POST /api/v1/accounts/{slug}/rename`   | `{ "slug" }` → account, restarted    |
| Billing | `POST /api/v1/accounts/{slug}/suspend`, `/resume` |                            |
| Billing | `GET /api/v1/tiers`, `GET /api/v1/ports`|                                      |

- The panel pushes the full `RouteSet` whenever a server is created, renamed, deleted or changes
  port, and again every 5 minutes. Each push replaces the previous set.
- **Compatibility.** Account containers can run an older panel than the agent. Fields added later
  must be optional (`#[serde(default)]`). Unknown fields are ignored. Enums the panel reads
  (`RouteState`, `PortPurpose`) fall back to `Unknown`.
- The environment the agent injects is listed in `obsidian_hosting_api::env`.
- A rename stops the container, recreates it under the new name on the same volume, and holds
  the old name for 7 days for that account only. A deleted account's name is held for 7 days for
  everyone.
- Every billing call is idempotent: repeating a create, tier change, rename or delete after a
  timeout finishes the first attempt instead of failing.

## Running the agent

`crates/obsidian-host` is the agent. `obsidian-host serve` reads `/etc/obsidian-host/host.toml`
(or `--config`, or `OBSIDIAN_HOST_CONFIG`), then `OBSIDIAN_HOST_*` variables with `__` between
section and key. `packaging/host/host.example.toml` lists every setting, and `obsidian-host
check-config` validates one without starting anything. The README's
[Hosting platform](../README.md#hosting-platform) section has the setup steps, the host firewall
ports and both variable tables.

- **Secrets.** `OBSIDIAN_HOST_SERVICE_TOKEN` (32+ characters) and `CF_API_TOKEN` (or
  `OBSIDIAN_HOST_CLOUDFLARE__API_TOKEN`) come from the environment.
- **State.** `{data_dir}/registry.db` (SQLite) holds accounts, slug holds, port leases, route sets
  and hashed panel tokens. Docker labels carry a fingerprint of each container's settings, so a
  changed setting recreates the container on the next tier change, resume or rename. A restart of
  the agent never recreates a running container.
- **Containers** get a fixed address on the network, so routes survive restarts, and run with every
  capability dropped, `no-new-privileges`, a PID limit and swap off. The volume is named after the
  account's number, not its name, so a rename keeps it.
- **Panel tokens** are issued whenever a container is created, so a recreated container gets a new
  one and the old one stops working. The admin bootstrap variables are only passed on the first
  create; a recreated panel is already set up.
- **TLS modes.** `acme` (needs Cloudflare and `tls.acme_terms_agreed = true`), `manual` (reads
  `{data_dir}/tls/fullchain.pem` and `privkey.pem`, reloading when they change) and `self-signed`
  (development).
- `docker-compose.hosting.yml` runs the agent with host networking and the Docker socket. Each
  release publishes the agent image as `ghcr.io/<owner>/obsidian-host`.
  `just host-dev` runs it locally at `https://{account}.obsidian.localhost:8443` with a
  self-signed certificate and no DNS.
