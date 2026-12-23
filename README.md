# Obsidian

A self-hostable **Minecraft server panel**. Obsidian is a single native binary
that serves a web UI and an open REST API for creating, running and managing
Minecraft servers.

- Vanilla, Fabric, Quilt, Forge, NeoForge, Paper, Purpur, Spigot, CraftBukkit
  and custom jars.
- Mods, plugins and modpacks from Modrinth, CurseForge, Hangar and Spiget.
- A live console, a file manager with a code editor, and a built-in SFTP server.
- An optional world map for each instance, with a top-down view and a free-fly
  3D view. Live player positions come from the console or, if you opt in, RCON.
- Web maps from BlueMap, Dynmap, Squaremap and Pl3xmap, shown in the Map tab.
- Deduplicated, incremental backups with single-file restore.
- A plain-English scheduler for backups, restarts and commands.
- Instance sharing through preset roles with granular permissions, including
  separate permissions for the map and for player positions.
- TOTP two-factor login, passkey sign-in, single sign-on through OpenID
  Connect, new-IP verification and invite-only accounts.
- Java is downloaded automatically for each Minecraft version, so you don't
  need to install it yourself.

Minecraft servers run as detached processes. Restarting or updating the panel
does not stop them.

## Contents

- [Quick start](#quick-start)
- [Docker](#docker)
- [Windows](#windows)
- [macOS](#macos)
- [Linux](#linux)
- [Configuration](#configuration)
- [Ports](#ports)
- [Data directory](#data-directory)
- [Single sign-on](#single-sign-on)
- [Running behind a reverse proxy](#running-behind-a-reverse-proxy)
- [HTTPS](#https)
- [Hosting platform](#hosting-platform)
- [Command line](#command-line)
- [Updates](#updates)
- [Upgrading](#upgrading)
- [Supported versions](#supported-versions)
- [Security and support](#security-and-support)
- [API](#api)
- [Building from source](#building-from-source)
- [License](#license)

## Quick start

1. Install Obsidian using one of the methods below.
2. Open `http://<host>:1421` in a browser.
3. Enter the setup code, which proves the server is yours. The panel prints it
   to its log when it starts. `obsidian setup-code` also prints it, and the tray
   icon fills it in for you. In Docker, run
   `docker exec obsidian obsidian setup-code`.
4. Complete the setup wizard. It creates the admin account and asks for the
   optional SMTP settings, the timezone and the default UPnP behaviour.

After setup, new accounts come only from one-time invite links or from an admin.
There is no open signup.

## Docker

The image is published for `linux/amd64` and `linux/arm64`:

```
ghcr.io/drew-chase/obsidian-server-panel
```

Tags are `latest`, the full version (for example `0.1.1`) and the minor
version (for example `0.1`).

Minecraft servers run as plain processes inside the same container. Java
runtimes are downloaded into the data volume the first time they are needed.

### Docker Compose

There are two ways to set up networking:

| Option                                   | Use it when                                                                 |
|------------------------------------------|-----------------------------------------------------------------------------|
| [Published ports](#option-1-published-ports) | You want the container isolated and know which ports to expose.         |
| [Host network](#option-2-host-network)   | You want UPnP, or don't want to manage port ranges. Linux hosts only.       |

#### Option 1: published ports

```yaml
services:
  obsidian:
    image: ghcr.io/drew-chase/obsidian-server-panel:latest
    container_name: obsidian
    restart: unless-stopped
    ports:
      - "1421:1421"               # web panel and API
      - "2022:2022"               # SFTP
      - "25565-25575:25565-25575" # Minecraft servers, one port per instance
      # - "443:443"               # built-in HTTPS, with OBSIDIAN_ACME_DOMAIN below
      # - "80:1421"               # plain HTTP, which then redirects to HTTPS
    volumes:
      - obsidian-data:/data
    environment:
      OBSIDIAN_TIMEZONE: "America/New_York"
      # OBSIDIAN_PUBLIC_URL: "https://panel.example.com"
      # Keep in step with stop_grace_period below (default 90) so the panel can warn about a long stop timeout.
      # OBSIDIAN_STOP_GRACE_SECS: "90"

      # Optional: built-in HTTPS from Let's Encrypt. Uncomment the 443 and 80 ports above too.
      # OBSIDIAN_ACME_DOMAIN: "panel.example.com"
      # OBSIDIAN_ACME_EMAIL: "admin@example.com"

      # Optional: create the first admin without the setup wizard.
      # OBSIDIAN_ADMIN_USERNAME: "admin"
      # OBSIDIAN_ADMIN_EMAIL: "admin@example.com"
      # OBSIDIAN_ADMIN_PASSWORD: "change-me"

      # Optional: SMTP enables password resets and emailed login codes.
      # OBSIDIAN_SMTP_HOST: "smtp.example.com"
      # OBSIDIAN_SMTP_PORT: "587"
      # OBSIDIAN_SMTP_USERNAME: "panel@example.com"
      # OBSIDIAN_SMTP_PASSWORD: "secret"
      # OBSIDIAN_SMTP_FROM: "Obsidian <panel@example.com>"
      # OBSIDIAN_SMTP_TLS: "starttls"
    stop_grace_period: 90s # must exceed OBSIDIAN_STOP_TIMEOUT_SECS (30 by default) by at least 5 seconds

volumes:
  obsidian-data:
```

#### Option 2: host network

The container shares the host's network stack, so there are no port mappings.
The panel listens on the host's ports `1421` and `2022`, every Minecraft server
is reachable on whatever port it's given, and UPnP port forwarding works.

```yaml
services:
  obsidian:
    image: ghcr.io/drew-chase/obsidian-server-panel:latest
    container_name: obsidian
    restart: unless-stopped
    network_mode: host
    volumes:
      - obsidian-data:/data
    environment:
      OBSIDIAN_TIMEZONE: "America/New_York"
      # OBSIDIAN_PORT: "1421"
      # OBSIDIAN_SFTP_PORT: "2022"
      # OBSIDIAN_BIND: "0.0.0.0"
      # OBSIDIAN_UPNP_DEFAULT: "true"
      # OBSIDIAN_PUBLIC_URL: "https://panel.example.com"
      # Keep in step with stop_grace_period below (default 90) so the panel can warn about a long stop timeout.
      # OBSIDIAN_STOP_GRACE_SECS: "90"

      # Optional: create the first admin without the setup wizard.
      # OBSIDIAN_ADMIN_USERNAME: "admin"
      # OBSIDIAN_ADMIN_EMAIL: "admin@example.com"
      # OBSIDIAN_ADMIN_PASSWORD: "change-me"

      # Optional: SMTP enables password resets and emailed login codes.
      # OBSIDIAN_SMTP_HOST: "smtp.example.com"
      # OBSIDIAN_SMTP_PORT: "587"
      # OBSIDIAN_SMTP_USERNAME: "panel@example.com"
      # OBSIDIAN_SMTP_PASSWORD: "secret"
      # OBSIDIAN_SMTP_FROM: "Obsidian <panel@example.com>"
      # OBSIDIAN_SMTP_TLS: "starttls"
    stop_grace_period: 90s # must exceed OBSIDIAN_STOP_TIMEOUT_SECS (30 by default) by at least 5 seconds

volumes:
  obsidian-data:
```

With host networking, change the panel or SFTP port through `OBSIDIAN_PORT`
and `OBSIDIAN_SFTP_PORT` instead of a port mapping, and make sure nothing else
on the host already uses them. Host networking only behaves this way on Linux;
Docker Desktop on Windows and macOS runs containers inside a VM, so use
option 1 there.

Start the stack:

```bash
docker compose up -d
```

When the container stops, the panel saves its database, then sends `stop` to
every running server at once and waits for them to save. `stop_grace_period`
gives it time to do that before Docker kills the container, so keep it at least
5 seconds above the panel's stop timeout (30 seconds by default, up to 600). The
examples use 90 seconds, which fits a stop timeout up to 85. If you raise the
stop timeout, raise `stop_grace_period` (or `--stop-timeout` with `docker run`)
with it, and set `OBSIDIAN_STOP_GRACE_SECS` to the same number. The panel logs
a warning at boot and shows one in Settings whenever the stop timeout does not
fit the grace period. Without the variable it assumes 90 seconds.

### docker run

```bash
docker run -d \
  --name obsidian \
  --restart unless-stopped \
  --stop-timeout 90 \
  -p 1421:1421 \
  -p 2022:2022 \
  -p 25565-25575:25565-25575 \
  -v obsidian-data:/data \
  -e OBSIDIAN_TIMEZONE=America/New_York \
  ghcr.io/drew-chase/obsidian-server-panel:latest
```

The host-network equivalent:

```bash
docker run -d \
  --name obsidian \
  --restart unless-stopped \
  --stop-timeout 90 \
  --network host \
  -v obsidian-data:/data \
  -e OBSIDIAN_TIMEZONE=America/New_York \
  ghcr.io/drew-chase/obsidian-server-panel:latest
```

### Using a host folder instead of a named volume

The container runs as the unprivileged user `obsidian` with UID and GID
`10001`. A bind-mounted folder must be writable by that user:

```bash
mkdir -p ./obsidian-data
```

```bash
sudo chown -R 10001:10001 ./obsidian-data
```

Then mount it with `-v ./obsidian-data:/data`, or in Compose with
`- ./obsidian-data:/data`.

### Docker notes

- **Minecraft ports:** each new instance takes the next free port from 25565
  upwards. With published ports, publish a range that covers as many instances
  as you plan to run. You can change an instance's port in its settings.
  Extra ports that use UDP, such as voice chat, need a UDP mapping too, for
  example `-p 24454:24454/udp`.
- **RCON ports:** each instance also gets an RCON port from 25600–25699. The
  panel uses it locally to read TPS and MSPT, so never publish that range.
  UPnP refuses to forward it, and game ports cannot be set inside it. On a VPS,
  block the range in the firewall, because Minecraft listens for RCON on every
  interface unless `server-ip` is set.
- **UPnP:** UPnP discovery needs the host's network, so the per-instance UPnP
  toggle only works with the [host network](#option-2-host-network) option.
- **Server isolation:** servers are confined to their own folder with Landlock
  inside the container too, when the host kernel supports it (Linux 5.19 or
  later) and the container's seccomp profile allows it. Each server's Settings
  tab shows what applies. See [Server isolation](SECURITY.md#server-isolation).
- **Updates:** Docker builds never update themselves. The panel still checks
  for new releases and shows the commands in its changelog, see
  [Updates](#updates). Pull a new image and recreate the container. Because
  the servers live in the same container, recreating it stops them cleanly;
  the panel restarts instances marked *auto start* when it boots.

## Windows

Download from the
[latest release](https://github.com/Drew-Chase/obsidian-server-panel/releases/latest):

| File                                         | What it is                     |
|----------------------------------------------|--------------------------------|
| `obsidian-<version>-x86_64-pc-windows-msvc.msi` | Installer (recommended)     |
| `obsidian-x86_64-pc-windows-msvc.zip`        | Portable `obsidian.exe`        |

### Installer

Run the `.msi`. It installs Obsidian to `C:\Program Files\Obsidian`, adds it to
`PATH`, and creates a Start Menu shortcut.

The installer has an optional feature, **Run as a system service**. Pick the
one that fits:

- **Tray app (default):** launch *Obsidian* from the Start Menu. A tray icon
  appears; click it to open the panel. Data lives in
  `%APPDATA%\Obsidian`.
- **System service:** enable the feature during install. The panel starts on
  boot without anyone logged in, and data lives in `C:\ProgramData\Obsidian`.
  Don't also start the tray app from the Start Menu.

### Portable

Unzip `obsidian.exe` anywhere and run it. To install it as a service later,
run this from an elevated terminal:

```powershell
obsidian service install
```

```powershell
obsidian service start
```

Allow ports `1421`, `2022` and your Minecraft ports through Windows Firewall if
other machines need to reach them.

## macOS

Download from the
[latest release](https://github.com/Drew-Chase/obsidian-server-panel/releases/latest).
Pick `aarch64` for Apple silicon or `x86_64` for Intel Macs.

| File                                     | What it is                       |
|------------------------------------------|----------------------------------|
| `obsidian-<version>-<arch>-apple-darwin.dmg` | `Obsidian.app` with a menu bar icon |
| `obsidian-<arch>-apple-darwin.tar.gz`    | The bare `obsidian` binary       |

### App

Open the `.dmg` and drag **Obsidian** into **Applications**. Launch it, then
click the menu bar icon to open the panel. Data lives in
`~/Library/Application Support/Obsidian`.

If macOS refuses to open the app because it can't verify the developer,
right-click the app and choose **Open**, or clear the quarantine flag:

```bash
xattr -dr com.apple.quarantine /Applications/Obsidian.app
```

### Install script

The script installs the binary to `/usr/local/bin`:

```bash
curl -fsSL https://github.com/Drew-Chase/obsidian-server-panel/releases/latest/download/install.sh | sh
```

To run the panel as a launchd service that starts on boot:

```bash
sudo obsidian service install
```

```bash
sudo obsidian service start
```

The service keeps its data in `/Library/Application Support/Obsidian`.

## Linux

Release binaries are built for `x86_64` and `aarch64` (glibc).

### Install script

```bash
curl -fsSL https://github.com/Drew-Chase/obsidian-server-panel/releases/latest/download/install.sh | sh
```

The script detects your architecture, verifies the download against the
published `SHA256SUMS`, and installs `obsidian` to `/usr/local/bin`. Set these
variables to change what it does:

| Variable             | Default             | Effect                                                                 |
|----------------------|---------------------|------------------------------------------------------------------------|
| `OBSIDIAN_VERSION`   | `latest`            | Release tag to install, for example `v0.1.1`.                          |
| `OBSIDIAN_PREFIX`    | `/usr/local/bin`    | Where the `obsidian` command goes.                                     |
| `OBSIDIAN_SERVICE`   | `0`                 | `1` installs a systemd service running as the `obsidian` user from `/opt/obsidian`. |
| `OBSIDIAN_DATA_DIR`  | `/var/lib/obsidian` | Data directory for the service.                                        |
| `OBSIDIAN_DESKTOP`   | `0`                 | `1` installs the build with a tray icon. It needs GTK 3 and an AppIndicator library. |

Pass variables to `sh`, not to `curl`.

### Recommended: systemd service

```bash
curl -fsSL https://github.com/Drew-Chase/obsidian-server-panel/releases/latest/download/install.sh | OBSIDIAN_SERVICE=1 sh
```

This creates the `obsidian` system user, installs the binary to
`/opt/obsidian`, writes `/etc/systemd/system/obsidian.service` and starts it.
Manage it with `systemctl`:

```bash
sudo systemctl status obsidian
```

```bash
journalctl -u obsidian -f
```

Set environment variables in a drop-in:

```bash
sudo systemctl edit obsidian
```

```ini
[Service]
Environment=OBSIDIAN_PORT=8080
Environment=OBSIDIAN_PUBLIC_URL=https://panel.example.com
```

The unit uses `KillMode=process`, so restarting or updating the panel leaves
running Minecraft servers alone.

### Manual install

Download `obsidian-<arch>-unknown-linux-gnu.tar.gz` (headless) or
`obsidian-desktop-<arch>-unknown-linux-gnu.tar.gz` (tray icon) from the
[latest release](https://github.com/Drew-Chase/obsidian-server-panel/releases/latest),
then:

```bash
tar -xzf obsidian-x86_64-unknown-linux-gnu.tar.gz
```

```bash
sudo install -m 0755 obsidian /usr/local/bin/obsidian
```

```bash
obsidian serve --headless
```

The headless build keeps its data in `./data` under the current directory
unless `OBSIDIAN_DATA_DIR` is set. The desktop build uses
`~/.local/share/Obsidian`. You can also register either build as a service with
`sudo obsidian service install`.

Open the panel and SFTP ports in your firewall if needed, for example:

```bash
sudo ufw allow 1421/tcp && sudo ufw allow 2022/tcp && sudo ufw allow 25565:25575/tcp
```

## Configuration

Settings are read in this order, and later sources win:

1. Built-in defaults.
2. `config.toml` in the [data directory](#data-directory).
3. `OBSIDIAN_*` environment variables.

Everything the setup wizard asks for can also be set through environment
variables, so a server can be provisioned without opening the UI.

### Environment variables

| Variable                     | Default    | Description |
|------------------------------|------------|-------------|
| `OBSIDIAN_DATA_DIR`          | see [Data directory](#data-directory) | Where the database, instances, backups and Java runtimes are stored. Only settable through the environment. |
| `OBSIDIAN_BIND`              | `0.0.0.0`  | Address the panel and SFTP server listen on. |
| `OBSIDIAN_PORT`              | `1421`     | Web panel and API port. With built-in HTTPS it only redirects to HTTPS. |
| `OBSIDIAN_SFTP_PORT`         | `2022`     | SFTP port. `0` disables SFTP. If the port is taken the panel still starts, notifies admins and retries every 30 seconds. |
| `OBSIDIAN_PUBLIC_URL`        | *unset*    | The URL users reach the panel at, for example `https://panel.example.com`. Used for email links, CSRF origin checks and the tray icon. When set, it can't be changed in the UI. With `OBSIDIAN_ACME_DOMAIN` it defaults to that domain over HTTPS. |
| `OBSIDIAN_ACME_DOMAIN`       | *unset*    | Turns on [built-in HTTPS](#built-in-https) with a Let's Encrypt certificate for this domain, which must point at this machine. Comma-separate further names for the same certificate; the first is the panel's address. Ignored on hosted panels. |
| `OBSIDIAN_ACME_EMAIL`        | *unset*    | Contact address for the Let's Encrypt account. Optional. |
| `OBSIDIAN_ACME_STAGING`      | `false`    | `true` gets certificates from Let's Encrypt's staging service, which browsers don't trust, to test the setup without hitting rate limits. Turning it off orders a trusted certificate. |
| `OBSIDIAN_HTTPS_PORT`        | `443`      | Port built-in HTTPS listens on. Used only with `OBSIDIAN_ACME_DOMAIN`. Let's Encrypt always connects on 443, so forward 443 to this port when it differs. |
| `OBSIDIAN_TIMEZONE`          | `UTC`      | IANA timezone for schedules and for the times servers print in their console and logs, for example `Europe/Berlin`. A timezone saved in the panel takes precedence. |
| `OBSIDIAN_TRUSTED_PROXIES`   | *empty*    | Comma-separated IPs or CIDRs of reverse proxies whose `X-Forwarded-*` headers are trusted, for example `127.0.0.1,10.0.0.0/8`. |
| `OBSIDIAN_UPNP_DEFAULT`      | *unset*    | `true` or `false`: whether new instances have UPnP port forwarding on. Overrides the panel setting on every boot. |
| `OBSIDIAN_STOP_TIMEOUT_SECS` | `30`       | Seconds to wait after sending `stop` before killing a server, from 5 to 600. Overrides the panel setting on every boot. |
| `OBSIDIAN_ACTIVITY_RETENTION_DAYS` | `90` | Days each server's activity log is kept, from 1 to 3650. Overrides the panel setting on every boot. |
| `OBSIDIAN_SECURITY_RETENTION_DAYS` | `365` | Days sign-in and account security events are kept, from 1 to 3650. Overrides the panel setting on every boot. |
| `OBSIDIAN_NOTIFICATION_RETENTION_DAYS` | `30` | Days read notifications are kept, from 1 to 3650. Unread ones stay for at least a year. Overrides the panel setting on every boot. |
| `OBSIDIAN_SCHEDULE_RUN_RETENTION_DAYS` | `90` | Days a schedule's run history is kept, from 1 to 3650. Its 20 newest runs always stay. Overrides the panel setting on every boot. |
| `OBSIDIAN_STOP_GRACE_SECS`   | `90` in Docker, otherwise unchecked | Seconds the host lets the panel run after its stop signal. The panel warns when the stop timeout plus 5 seconds does not fit. Set it to the same value as Docker's `stop_grace_period`; `0` turns the warning off. |
| `OBSIDIAN_DATABASE_HOST`    | *unset*    | MySQL or MariaDB server that servers get databases on, as `mysql://user:password@host:3306`. Optional query options: `name`, `public_host` (the address users connect to) and `max_databases`. The account needs to create databases and users and grant privileges. The host is read-only in the UI. |
| `OBSIDIAN_DATABASE_LIMIT`   | `2`        | How many databases each server may have. Administrators can still set a different limit per server. Overrides the panel setting. |
| `OBSIDIAN_TWO_FACTOR`        | *unset*    | Who must use an authenticator app: `optional`, `required` (everyone sets one up) or `every_login` (everyone sets one up and enters a code at every sign-in, even from a trusted address). Overrides the panel setting on every boot. |
| `OBSIDIAN_PORT_RANGES`       | *unset*    | Port ranges per username, for example `alice=30000-30019,bob=30020-30039`. Each user's servers and web maps get ports only from their range, other users stay out of it, and servers outside it are moved in on boot. A range set here can't be changed in the UI; without one, admins set ranges in the user dialog. Allow each range in the host firewall. In `config.toml` use a `[port_ranges]` table such as `alice = "30000-30019"`. |
| `OBSIDIAN_METRICS_ENABLED`   | *unset*    | `true` or `false`: whether `/api/v1/metrics` answers Prometheus scrapes. Overrides the panel setting on every boot. See [Metrics](#metrics). |
| `OBSIDIAN_DISK_WARN_GB`      | `5`        | Free space in gigabytes below which administrators get a notification, from 0 to 100000. `0` turns the warning off. Overrides the panel setting. |
| `OBSIDIAN_UPDATE_CHECK`      | *unset*    | `true` or `false`: whether the panel asks GitHub for new releases. `false` suits a host with no outbound access. Overrides the panel setting. See [Updates](#updates). |
| `OBSIDIAN_MEMORY_LIMIT_MB`   | *unset*    | Total maximum heap, in megabytes, that running servers and servers that start with the panel may add up to. A start or memory change that would go over it is refused. Administrators can also set limits per user and per server. |
| `OBSIDIAN_DISK_QUOTA_GB`     | *unset*    | Gigabytes the data directory and the backups may hold together. When full, uploads, SFTP writes, installs, extraction and local backups are refused. |
| `OBSIDIAN_SFTP_PUBLIC_PORT`  | *unset*    | The SFTP port users connect to, when a firewall or container maps a different one to `OBSIDIAN_SFTP_PORT`. Shown in the Files tab. |
| `OBSIDIAN_SANDBOX`          | `on`       | `off` starts servers without isolation. On Linux, servers are otherwise confined to their own folder and ports with Landlock. See [Server isolation](SECURITY.md#server-isolation). |
| `OBSIDIAN_ADMIN_USERNAME`    | *unset*    | Creates the first admin on boot. Used only while no account exists. Requires `OBSIDIAN_ADMIN_PASSWORD`. |
| `OBSIDIAN_ADMIN_EMAIL`       | *unset*    | Email for the bootstrapped admin. |
| `OBSIDIAN_ADMIN_PASSWORD`    | *unset*    | Password for the bootstrapped admin. |
| `OBSIDIAN_SERVICE_TOKEN`     | *unset*    | Service token for a billing system, at least 32 characters. It works on the provisioning API (`/api/v1/provisioning`, `/users/{id}/suspension`, `/instances/{id}/suspension`) and can't be revoked in the panel. More tokens can be created under Settings, Provisioning. |
| `OBSIDIAN_SETUP_CODE`        | random     | Setup code for the first-run wizard, for images that can't show the log. Not needed when the admin is created from `OBSIDIAN_ADMIN_*`. |
| `OBSIDIAN_SMTP_HOST`         | *unset*    | SMTP server. Setting it together with `OBSIDIAN_SMTP_FROM` enables email. |
| `OBSIDIAN_SMTP_PORT`         | `587`      | SMTP port. |
| `OBSIDIAN_SMTP_USERNAME`     | *unset*    | SMTP login. |
| `OBSIDIAN_SMTP_PASSWORD`     | *unset*    | SMTP password. |
| `OBSIDIAN_SMTP_FROM`         | *unset*    | Sender address, for example `Obsidian <panel@example.com>`. |
| `OBSIDIAN_SMTP_TLS`          | `starttls` | `none`, `starttls` or `tls`. |
| `OBSIDIAN_S3_BUCKET`         | *unset*    | Bucket for off-site backups. Setting it turns off-site backups on and makes them read-only in the UI. Needs the access key, the secret and the passphrase below. |
| `OBSIDIAN_S3_ENDPOINT`       | AWS        | S3 API address, for example `https://<account>.r2.cloudflarestorage.com`, `https://s3.us-west-004.backblazeb2.com` or `http://minio:9000`. Leave unset for AWS S3. |
| `OBSIDIAN_S3_REGION`         | `us-east-1` | Bucket region. `auto` for Cloudflare R2. |
| `OBSIDIAN_S3_PREFIX`         | `obsidian` | Folder inside the bucket, so several panels can share one bucket. |
| `OBSIDIAN_S3_ACCESS_KEY_ID`  | *unset*    | Access key with permission to list, read, write and delete in the bucket. |
| `OBSIDIAN_S3_SECRET_ACCESS_KEY` | *unset* | Secret for the access key. |
| `OBSIDIAN_S3_PATH_STYLE`     | `false`    | `true` puts the bucket in the path instead of the host name. MinIO and most self-hosted servers need it. |
| `OBSIDIAN_S3_PASSPHRASE`     | *unset*    | Encrypts every backup before it leaves the machine, at least 12 characters. Keep a copy elsewhere: without it nobody can restore the off-site backups. |
| `OBSIDIAN_S3_KEEP_HOURLY`, `_DAILY`, `_WEEKLY`, `_MONTHLY` | `0`, `7`, `4`, `3` | How many off-site copies to keep per server: the newest per hour, day, week and month. All `0` keeps every copy. Locked backups are always kept. |
| `OBSIDIAN_S3_BANDWIDTH_MBPS` | `0`        | Caps off-site transfers in megabits per second. `0` means no cap. |
| `OBSIDIAN_S3_AUTO_UPLOAD`    | `true`     | Copies every manual and scheduled backup off-site when it finishes. Admins are notified when a copy fails. |
| `OBSIDIAN_OIDC_ISSUER`       | *unset*    | Single sign-on provider's issuer URL, for example `https://id.example.com/realms/hosting`. Setting it together with `OBSIDIAN_OIDC_CLIENT_ID` turns single sign-on on and makes it read-only in the UI. See [Single sign-on](#single-sign-on). |
| `OBSIDIAN_OIDC_CLIENT_ID`    | *unset*    | Client ID the provider gave the panel. |
| `OBSIDIAN_OIDC_CLIENT_SECRET` | *unset*   | Client secret. Leave unset for a public client that relies on PKCE alone. |
| `OBSIDIAN_OIDC_NAME`         | `Single sign-on` | Label on the sign-in button: "Sign in with …". |
| `OBSIDIAN_OIDC_SCOPES`       | `email profile` | Scopes asked for besides `openid`, separated by spaces. |
| `OBSIDIAN_OIDC_ACCOUNT_CREATION` | `existing_only` | `existing_only` refuses sign-ins without a matching account; `automatic` creates one. |
| `OBSIDIAN_OIDC_MATCHING`     | `email`    | How a first sign-in finds its account: `email` (verified address), `username` (`preferred_username`), `external_id` (the provisioning API's external ID equals the provider's subject) or `none`. |
| `OBSIDIAN_OIDC_ENABLED`      | `true`     | `false` keeps the provider configured but hides the button. |

SMTP is optional. With it, users can reset forgotten passwords and receive
emailed codes when they sign in from a new IP. Without it, a login from a new
IP is allowed and the user and admins get an in-panel security notification,
unless the user has TOTP enabled.

If SMTP is configured but the mail setup cannot work at all (the server is
unreachable, times out, fails TLS, or refuses the panel's credentials), the
panel does not lock anyone out. A sign-in from a new IP that needed an emailed
code is allowed as if SMTP were off: the address is trusted, the user gets a
security notification, and every admin gets a "Sign-in email failed"
notification with the mail server's reason. If the server works but refuses
that one message (a sending limit, a throttled account, a rejected recipient),
the sign-in is refused with a "try again later" error and admins are notified,
because anyone holding a password could otherwise exhaust the mail account on
purpose to skip the code. Accounts with TOTP are unaffected, because they never
use email. A failed password reset email is not shown to the requester, so the
answer cannot reveal which addresses have an account; admins get a "Password
reset email failed" notification instead. **Send test email** in Settings shows
the mail server's own error, such as a refused login, an unreachable host or a
TLS mismatch. Connections to the mail server time out after 15 seconds.

Off-site backups are optional too. With an S3-compatible bucket (AWS S3,
Cloudflare R2, Backblaze B2, Wasabi, MinIO), new backups are copied off-site,
and any copy can be restored from the server's Backups tab, even after the
backup is gone from the panel's disk. Each chunk is compressed, then encrypted
with XChaCha20-Poly1305 under a key derived from the passphrase with Argon2id,
and only chunks the bucket does not hold yet are sent. Object names are keyed
hashes, so the bucket learns nothing about the files. A panel reinstalled with
the same bucket, folder and passphrase sees the copies of servers it still has
under the same id and creation time. **Test connection** in Settings → Backups
writes, reads and deletes a test object and checks the passphrase.

### config.toml

The same settings, in `config.toml` inside the data directory:

```toml
bind = "0.0.0.0"
port = 1421
sftp_port = 2022
https_port = 443
public_url = "https://panel.example.com"
timezone = "Europe/Berlin"
trusted_proxies = ["127.0.0.1", "10.0.0.0/8"]
upnp_default = false
stop_timeout_secs = 30
metrics_enabled = false
update_check = true

[smtp]
host = "smtp.example.com"
port = 587
username = "panel@example.com"
password = "secret"
from = "Obsidian <panel@example.com>"
tls = "starttls"

[admin]
username = "admin"
email = "admin@example.com"
password = "change-me"

[s3]
endpoint = "https://<account>.r2.cloudflarestorage.com"
region = "auto"
bucket = "obsidian-backups"
access_key_id = "..."
secret_access_key = "..."
passphrase = "a long passphrase kept somewhere safe"
keep_daily = 14

[acme]
domain = ["panel.example.com"]
email = "admin@example.com"
staging = false
```

## Ports

| Port            | Protocol | Purpose                                   | Setting              |
|-----------------|----------|-------------------------------------------|----------------------|
| `1421`          | TCP      | Web panel, REST API and WebSocket         | `OBSIDIAN_PORT`      |
| `443`           | TCP      | Built-in HTTPS, when turned on            | `OBSIDIAN_HTTPS_PORT` |
| `2022`          | TCP      | SFTP                                      | `OBSIDIAN_SFTP_PORT` |
| `25565` and up  | TCP      | Minecraft servers, one per instance       | per instance         |
| `25600-25699`   | TCP      | RCON, one per instance. Local use only    | automatic            |
| any free port   | TCP, UDP | Extra ports for mods and plugins          | per instance         |

Open `1421` (or put the panel behind a [reverse proxy](#running-behind-a-reverse-proxy)
on `80` and `443`), `2022` if you use SFTP, and the Minecraft and extra ports of
the instances players join. Open nothing else.

Never forward or open the RCON range `25600-25699`. The panel talks to RCON on
the same machine, to read TPS and MSPT and, if you opt in, player positions.
Minecraft listens for RCON on every network interface unless `server-ip` is
set, so on a VPS block the range in the firewall. The panel keeps game ports
out of that range, and UPnP refuses to forward it.

Some mods and plugins open extra ports, for example voice chat (UDP), Geyser
(UDP) or Votifier (TCP). Reserve each one under **Settings → Extra ports** of
the instance, then set the same port in the mod's config. A reserved port comes
from the owner's port range, no other server can take it, and UPnP forwards it
with its own protocol while the server runs. The panel never edits the mod's
config, so a port range change leaves extra ports where they are. The panel
lists the `ufw` rules for the instance's ports.

UPnP keeps working across network changes. When the router stops answering the
panel searches for it again, and a mapping that failed is retried in the
background with a growing delay. A router that refuses timed leases gets
permanent ones, which the panel removes when the server stops. The UPnP panel
warns when the router reports a private or shared (CGNAT) internet address,
because a second router in front of it needs the forward too.

A server with **Settings → Sleep → Wake when a player joins** keeps its game
port open while it is stopped. The panel answers there itself, so the server
list shows it as sleeping, and a player who joins starts it and is asked to join
again a moment later (the Java client gives up waiting after about 30 seconds,
which is too short for a server to start). Players the server's whitelist or
bans would turn away don't wake it. The UPnP forward of the game port stays in
place while it sleeps. Pair it with the **Stop when empty** schedule so an idle
server goes back to sleep.

The Map tab reaches a web map through the panel, so that map's port
needs forwarding only if players should open it directly.

Example firewall rules on Linux with `ufw`, for a panel behind a reverse proxy:

```bash
sudo ufw allow 80,443/tcp && sudo ufw allow 2022/tcp && sudo ufw allow 25565:25575/tcp
```

```bash
sudo ufw deny 25600:25699/tcp
```

## Data directory

| How Obsidian runs                          | Default data directory                     |
|--------------------------------------------|--------------------------------------------|
| Docker                                     | `/data`                                    |
| Windows tray app                           | `%APPDATA%\Obsidian`                       |
| Windows service                            | `C:\ProgramData\Obsidian`                  |
| macOS app                                  | `~/Library/Application Support/Obsidian`   |
| macOS service                              | `/Library/Application Support/Obsidian`    |
| Linux desktop build                        | `~/.local/share/Obsidian`                  |
| Linux service (install script or `service install`) | `/var/lib/obsidian`               |
| Linux headless build                       | `./data` in the working directory          |

`OBSIDIAN_DATA_DIR` overrides all of them. Inside it:

| Path            | Contents                                                       |
|-----------------|----------------------------------------------------------------|
| `obsidian.db`   | The database                                                   |
| `database-copies/` | Older versions of the database, see [Panel database](#panel-database) |
| `secret.key`    | Key that encrypts TOTP secrets. Back it up with the database.  |
| `sftp_host_key` | SFTP host key                                                  |
| `config.toml`   | Optional configuration                                         |
| `instances/`    | One folder per Minecraft server                                |
| `backups/`      | Backup chunk store and snapshots, and server templates in `backups/templates/` |
| `java/`         | Downloaded Java runtimes                                       |
| `cache/`        | Cached server jars and downloads                               |
| `runners/`      | Runner pidfiles and IPC endpoints                              |
| `metrics.db`    | Performance history of every server, kept on disk              |
| `logs/`         | Panel and runner logs                                          |

The database lives in memory and is written to `obsidian.db` every 30 seconds
when something changed, and on a clean shutdown. A hard crash or power loss
can lose up to 30 seconds of panel changes. Minecraft worlds and backups are
written straight to disk and are not affected.

### Panel database

The panel copies its database every day and before each update, and keeps the
last seven daily copies. If `obsidian.db` is damaged when the panel starts, the
newest usable copy takes its place, the damaged file is kept beside it, and
administrators get a notification.

Administrators can create, download and restore copies in **Settings →
Database**. The same works from the command line, also while the panel runs:

```bash
obsidian database list
obsidian database backup ./obsidian-backup.db
obsidian database restore daily-20261216-040000.db
```

`restore` takes the name of a copy or the path of a file. It replaces the
database the next time the panel starts, and everyone has to sign in again.
To move a panel to another machine, bring `secret.key` along with the database.

## Single sign-on

Users can sign in with an OpenID Connect provider such as Authentik, Keycloak,
Zitadel, Okta, Microsoft Entra ID or Google, or with the account system of a
billing panel. Set it up under **Settings → Single sign-on**, or with the
`OBSIDIAN_OIDC_*` variables above.

1. Set the panel's public URL. The provider only sends users back to an address
   registered with it, so single sign-on needs one.
2. Create a confidential OpenID Connect client at the provider and register
   `<public URL>/api/v1/auth/oidc/callback` as its redirect URI. The settings
   page shows the exact address.
3. Enter the issuer URL, client ID and client secret, and use **Test provider**
   to check that the issuer is right.
4. Choose who can sign in and how existing accounts are matched:
   - **Only people who already have an account** refuses sign-ins that match no
     account. **Create an account for anyone the provider lets in** creates a
     regular account with no password and the default server limit.
   - **Verified email address** matches the address the provider marks as
     verified. **Username** matches `preferred_username`, which is only safe
     when users can't pick their own name at the provider. **Provisioning
     external ID** matches the external ID a billing system set through the
     provisioning API, so one billing account opens the panel too. With
     **Don't match**, each user connects the provider under Settings, Account.

Once a provider account is connected, it always signs in to the same panel
account, even if its email address changes. Administrator accounts are never
matched or created automatically: an administrator signs in with their password
once and connects the provider under Settings, Account.

The provider handles the password and two-factor, so the panel does not ask
for its own authenticator code after a provider sign-in, just as with
passkeys. An administrator's two-factor requirement still makes every account
set up an authenticator app. Accounts created by single sign-on have no
password until their user sets one under Settings, Account; they need one to
change their email address or use SFTP with a password. A password reset
disconnects the provider, and so does a password change unless the user keeps
their connections.

With single sign-on on, the provisioning API can create accounts without a
password.

## Running behind a reverse proxy

Put Obsidian behind a proxy such as Caddy or nginx to serve it over HTTPS.

1. Set `OBSIDIAN_PUBLIC_URL` to the public HTTPS address.
2. Set `OBSIDIAN_TRUSTED_PROXIES` to the proxy's address, so client IPs and the
   scheme come from `X-Forwarded-*` headers.
3. Proxy WebSocket upgrades for `/api/v1/ws`.

Caddy:

```
panel.example.com {
    reverse_proxy 127.0.0.1:1421
}
```

nginx:

```nginx
server {
    listen 443 ssl;
    server_name panel.example.com;

    client_max_body_size 0;

    location / {
        proxy_pass http://127.0.0.1:1421;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

SFTP and Minecraft traffic do not go through the HTTP proxy. Expose those ports
directly.

## HTTPS

Serve the panel over HTTPS in one of two ways: let it get its own certificate
from Let's Encrypt, or put it behind a
[reverse proxy](#running-behind-a-reverse-proxy) that terminates TLS.

### Built-in HTTPS

Set `OBSIDIAN_ACME_DOMAIN` to a domain whose DNS record points at the machine,
for example `panel.example.com`. The panel then:

- listens for HTTPS on port 443 (`OBSIDIAN_HTTPS_PORT`), with HTTP/2;
- gets a certificate from Let's Encrypt through the TLS-ALPN-01 challenge,
  keeps it and the account key in `acme/` inside the data directory, and renews
  it when two thirds of its lifetime have passed (about 30 days before a 90-day
  certificate expires);
- answers on its plain port (`OBSIDIAN_PORT`) only with a permanent redirect
  to HTTPS, except `GET /api/v1/health`, so health checks keep working;
- uses `https://<domain>` as the public URL unless `OBSIDIAN_PUBLIC_URL` says
  otherwise.

Let's Encrypt checks the challenge on port **443**, from the internet. Port 443
must reach the panel's HTTPS port, and nothing else may answer on 443 for that
domain. If the panel listens on another port, forward 443 to it. Publish port
80 to the plain port so `http://` links land on HTTPS too.

- **Docker:** publish `443:443` and `80:1421`. The image runs as a normal user,
  and Docker lets containers bind low ports. With host networking it can't, so
  set `OBSIDIAN_HTTPS_PORT=8443` and forward 443 to 8443 instead.
- **Linux service:** a normal user can't bind 443. Add
  `AmbientCapabilities=CAP_NET_BIND_SERVICE` to the systemd unit, or use
  `OBSIDIAN_HTTPS_PORT=8443` and forward 443 to it.
- **Windows and macOS:** allow the port in the firewall when asked.

Try a new setup with `OBSIDIAN_ACME_STAGING=true` first. Staging certificates
are not trusted by browsers, but staging has no tight rate limits: Let's
Encrypt allows only 5 failed checks per domain per hour. Remove the variable
once Settings → HTTPS shows an active certificate; the panel then orders a
trusted one.

Settings → HTTPS shows the certificate's issuer, expiry and next renewal. When
a request fails the panel retries with a growing delay, shows the error there,
and notifies administrators once. Built-in HTTPS can't issue wildcard or IP
address certificates; use a reverse proxy for those. Hosted panels ignore
these settings, because the host terminates TLS.

### Over HTTPS

Once the panel is reached over HTTPS:

- Behind a proxy, set `OBSIDIAN_PUBLIC_URL` to the `https://` address. Built-in
  HTTPS sets it for you. Sessions opened over HTTPS get a `Secure` cookie,
  which browsers never send over plain HTTP. Open the panel by its public
  address, not by `http://<host>:1421`.
- Behind a proxy, close port `1421` in the firewall, so nobody can reach the
  panel without TLS. Built-in HTTPS redirects that port instead.
  `OBSIDIAN_BIND=127.0.0.1` also works, but it binds SFTP to the same address,
  so use it only if nobody needs SFTP from another machine. With Docker, keep
  the default bind and publish the panel as `127.0.0.1:1421:1421`; the proxy
  then reaches it through the Docker network gateway, so add that network (for
  example `172.16.0.0/12`) to `OBSIDIAN_TRUSTED_PROXIES`.
- SFTP has its own encryption, so it needs no certificate.
- SFTP signs in with an SSH public key added under Settings, Account, with your
  panel password, or with an API token. The Files tab shows the host key
  fingerprint and a copyable `sftp` command.
- Passkeys turn on: users add them under Settings, Account, and sign in with
  **Sign in with a passkey** instead of a password and code. Passkeys belong to
  the public URL's domain, so they need a domain name rather than an IP
  address, and they stop working if the panel moves to another domain. Over
  plain HTTP the passkey options are hidden. A password reset removes the
  account's passkeys, and so does a password change unless the user keeps them.

Without HTTPS, passwords and session cookies cross the network in clear text.
Use plain HTTP only on a trusted local network.

## Hosting platform

Obsidian can also run as a hosting platform: one host VPS with Docker, where
every customer account gets its own panel container and its servers are
reached by name, `{server}.{account}.{domain}`, on port 25565. The
`obsidian-host` agent runs on the host. It creates and removes the account
containers, routes Minecraft and HTTPS traffic to them, keeps each account's
DNS records in Cloudflare, and holds one `*.{domain}` certificate. Billing talks
to the agent's API, never to the panels. The design, its limits and the trust
model are in [docs/hosting-architecture.md](docs/hosting-architecture.md).

Self-hosted panels need none of this.

### What to set up

1. **A domain.** Panels live at `{account}.{domain}`. It can be a subdomain such
   as `mc.example.com`. Set it as `domain` in `host.toml`. The official
   hosting uses `playobsidianservers.com`.
2. **A Cloudflare zone** for that domain, and an API token limited to
   **Zone → DNS → Edit** on that one zone. The token goes in `CF_API_TOKEN` on
   the host, never in a file in the repository. Put the zone ID in
   `cloudflare.zone_id`. Each account uses 2 records (4 with IPv6). A free zone
   created since September 2024 holds 200; set `cloudflare.record_limit` if
   yours holds more.
3. **Tiers.** `tiers.toml` lists the plans billing sells, each with the
   servers' total heap (`memory_mb`), CPU (`cpu_millicores`, 1000 is one core),
   the disk quota (`disk_gb`) and how many host ports it gets for Bedrock,
   Geyser, voice chat and Votifier (`published_ports`). The image ships
   [placeholder numbers](crates/obsidian-host/tiers.toml); put your own
   `tiers.toml` next to the compose file and uncomment its mount there.
4. **`host.toml`**, copied from
   [`packaging/host/host.example.toml`](packaging/host/host.example.toml).
   Set `tls.acme_terms_agreed = true` to accept the Let's Encrypt subscriber
   agreement; the agent then gets the certificate through a DNS-01 challenge
   in the same zone. Try `tls.acme_directory =
   "https://acme-staging-v02.api.letsencrypt.org/directory"` first.
5. **A billing token** of at least 32 characters in
   `OBSIDIAN_HOST_SERVICE_TOKEN`.

Then start the agent with
[`docker-compose.hosting.yml`](docker-compose.hosting.yml):

```bash
docker compose -f docker-compose.hosting.yml run --rm obsidian-host check-config
docker compose -f docker-compose.hosting.yml up -d
```

The agent runs with host networking and the Docker socket, so treat it as root
on the host. Billing reaches its API on `127.0.0.1:7400`. The API reference is
at `http://127.0.0.1:7400/api/docs`, and `obsidian-host openapi` prints it.
`just host-dev` runs the agent against local Docker with a self-signed
certificate and no DNS, at `https://{account}.obsidian.localhost:8443`.

### Host firewall

| Port                      | Protocol | Open to                 | Purpose |
|---------------------------|----------|-------------------------|---------|
| `25565`                   | TCP      | everyone                | Minecraft, routed by host name |
| `443`                     | TCP      | everyone                | Panels over HTTPS |
| `80`                      | TCP      | everyone                | Redirect to HTTPS |
| `30000-30999` (the pool)  | TCP, UDP | everyone                | Each account's published ports and its SFTP port (`docker.port_pool`) |
| `7401`                    | TCP      | the `obsidian-hosting` subnet only | The panel API, on the network's gateway address (`listen.panel_port`) |
| `7400`                    | TCP      | nobody (localhost)      | The billing API (`listen.billing`) |

Docker opens the published pool itself, ahead of `ufw`. The panel API needs an
explicit rule, because containers reach it through the host's input chain:

```bash
sudo ufw allow 25565/tcp && sudo ufw allow 80,443/tcp
sudo ufw allow from 172.30.0.0/16 to 172.30.0.1 port 7401 proto tcp
```

Don't add port mappings to account containers by hand. Servers that read the
PROXY protocol header trust it from anyone, so only the router may reach their
game ports, and RCON must stay inside the container.

### Agent settings

`obsidian-host` reads `/etc/obsidian-host/host.toml` (or `--config`), then
`OBSIDIAN_HOST_*` variables with `__` between section and key, for example
`OBSIDIAN_HOST_DOCKER__IMAGE`. `obsidian-host check-config` validates them
without starting anything.

| Variable                              | Default | Description |
|---------------------------------------|---------|-------------|
| `OBSIDIAN_HOST_CONFIG`                | `/etc/obsidian-host/host.toml` | The config file. |
| `OBSIDIAN_HOST_DOMAIN`                | *required* | The hosting domain (`domain`). |
| `OBSIDIAN_HOST_SERVICE_TOKEN`         | *required* | Bearer token billing sends, at least 32 characters. |
| `CF_API_TOKEN`                        | *unset* | Cloudflare token with Zone.DNS:Edit on the zone. Without it the agent writes no DNS records and can only use `manual` or `self-signed` TLS. `OBSIDIAN_HOST_CLOUDFLARE__API_TOKEN` overrides it. |
| `OBSIDIAN_HOST_CLOUDFLARE__ZONE_ID`   | *unset* | The zone's ID (`cloudflare.zone_id`). Required with a token. |
| `OBSIDIAN_HOST_DATA_DIR`              | `/var/lib/obsidian-host` | Registry database, certificates and ACME account. |
| `OBSIDIAN_HOST_TIERS`                 | `tiers.toml` | The tiers file, relative to the config file's folder. |
| `OBSIDIAN_HOST_PUBLIC_IPV4`, `_IPV6`  | detected | Addresses the DNS records point at. Set them when the host sits behind NAT. |
| `OBSIDIAN_HOST_PUBLIC_HTTPS_PORT`     | `443` | The port in each panel's public URL. |
| `OBSIDIAN_HOST_DOCKER__IMAGE`         | `ghcr.io/drew-chase/obsidian-server-panel:latest` | The panel image for account containers. |
| `OBSIDIAN_HOST_DOCKER__SUBNET`        | `172.30.0.0/16` | Subnet of the `obsidian-hosting` network, used when the agent creates it. |
| `OBSIDIAN_HOST_DOCKER__PORT_POOL`     | `30000-30999` | Host ports handed to accounts. Must miss 1421, 2022, the RCON range and the agent's own ports. |
| `OBSIDIAN_HOST_DOCKER__PUBLISH_IP`    | every address | Host address published ports bind to. |
| `OBSIDIAN_HOST_DOCKER__STOP_TIMEOUT_SECS` | `120` | Docker's stop grace period. A panel warns when its servers' stop timeout does not fit inside it. |
| `OBSIDIAN_HOST_TLS__MODE`             | `acme`  | `acme`, `manual` (`{data_dir}/tls/fullchain.pem` and `privkey.pem`, reloaded on change) or `self-signed`. |
| `OBSIDIAN_HOST_TLS__ACME_EMAIL`       | *unset* | Let's Encrypt contact address. |
| `OBSIDIAN_HOST_TLS__ACME_DIRECTORY`   | Let's Encrypt | ACME directory URL. |
| `OBSIDIAN_HOST_TLS__ACME_TERMS_AGREED`| `false` | Must be `true` for `acme`. |
| `OBSIDIAN_HOST_CLOUDFLARE__RECORD_LIMIT` | `200` | Records the zone may hold. New accounts that would not fit are refused. |
| `RUST_LOG`                            | `info`  | Log filter. |

Extra environment for every panel, such as `OBSIDIAN_SMTP_*` or
`OBSIDIAN_DATABASE_HOST`, goes in the `[docker.env]` table of `host.toml`.
Panels show those settings read-only.

### Hosted panels

The agent configures each account's panel through these variables. Don't set
them by hand. A panel is hosted when `OBSIDIAN_HOSTED_DOMAIN` and
`OBSIDIAN_HOSTED_ACCOUNT` are both set.

| Variable                      | Description |
|-------------------------------|-------------|
| `OBSIDIAN_HOSTED_DOMAIN`      | The hosting domain. |
| `OBSIDIAN_HOSTED_ACCOUNT`     | The account's name, the `{account}` in every address. |
| `OBSIDIAN_HOST_AGENT_URL`     | The agent's panel API, on the network gateway. |
| `OBSIDIAN_HOST_AGENT_TOKEN`   | The account's token for that API. A recreated container gets a new one. |
| `OBSIDIAN_PUBLISHED_PORTS`    | Host ports forwarded into the container, such as `30001/both,30002/udp`. Extra ports, Geyser and voice chat may only use these. |
| `OBSIDIAN_SFTP_PUBLIC_PORT`   | The published SFTP port the Files tab shows. |
| `OBSIDIAN_MEMORY_LIMIT_MB`    | The tier's heap budget for all servers together. |
| `OBSIDIAN_DISK_QUOTA_GB`      | The tier's disk quota. |

It also sets `OBSIDIAN_PUBLIC_URL`, `OBSIDIAN_TRUSTED_PROXIES` (the gateway),
`OBSIDIAN_PORT`, `OBSIDIAN_SFTP_PORT`, `OBSIDIAN_STOP_GRACE_SECS`, and on the
first create only, `OBSIDIAN_ADMIN_*` from the billing request. A hosted panel
ignores `OBSIDIAN_ACME_*`, because the agent terminates TLS, and hides what the
host manages: UPnP, Java servers' game ports, the public URL, the backup
folder, the provisioning tokens, port ranges and server suspension. Landlock
isolation (`OBSIDIAN_SANDBOX`) stays on wherever the kernel and Docker's seccomp
profile allow it, so the servers of one account can't read each other's files
or the panel's.

## Command line

```
obsidian [COMMAND]
```

| Command                          | Description                                                              |
|----------------------------------|--------------------------------------------------------------------------|
| `serve`                          | Run the panel. This is the default. Shows a tray icon on desktop builds. |
| `serve --headless`               | Run the panel without a tray icon.                                       |
| `service install`                | Register the panel as an OS service that starts on boot.                 |
| `service start` / `service stop` | Start or stop the installed service.                                     |
| `service uninstall`              | Remove the service.                                                      |
| `setup-code`                     | Print the code the setup wizard asks for.                                |
| `database list\|backup\|restore`  | List, save or restore copies of the panel database.                      |
| `reset-password <username>`      | Replace a user's password with a printed temporary one.                  |
| `sandbox-exec --rw <dir> -- <cmd>` | Run a command confined with Landlock (Linux). The runner starts servers this way. |
| `--version`                      | Print the version.                                                       |

`service` commands need administrator or root rights. Services use
systemd on Linux, launchd on macOS and the Service Control Manager on Windows.
They are not available in the Docker image.

### Locked out?

Stop the panel, run `reset-password`, then start it again and sign in with the
printed password. Run it with the same `OBSIDIAN_DATA_DIR` as the panel.

Linux service:

```bash
sudo systemctl stop obsidian
```

```bash
sudo -u obsidian env OBSIDIAN_DATA_DIR=/var/lib/obsidian /opt/obsidian/obsidian reset-password admin
```

```bash
sudo systemctl start obsidian
```

Docker Compose:

```bash
docker compose stop obsidian
```

```bash
docker compose run --rm obsidian reset-password admin
```

```bash
docker compose start obsidian
```

## Updates

Every build, the Docker image included, asks GitHub for new releases shortly
after it starts and every six hours. When a newer one exists, the version
number in the side bar turns purple and reads **Update available** for
administrators, who also get one notification per new version. The version
number opens the **Changelog** page (`/changelog`), which shows the notes of
every release and, for the new one, how to update. `/changelog#v0.4.2` links
to one version.

The check is a plain request to GitHub's public API, which sees the panel's
version and address and nothing else. Turn it off in
**Settings → Updates**, or with `OBSIDIAN_UPDATE_CHECK=false` on a host with
no outbound access; the changelog then stays empty.

How the update itself happens depends on the build:

- **Desktop, service and standalone builds** update in place: press
  **Install update** on the changelog page or in **Settings → Updates**. The
  panel downloads the release and restarts. Running Minecraft servers keep
  running during the update.
- **Docker images** never update themselves. Pull the new image and create
  the container again, which stops the servers it runs:

  ```bash
  docker compose pull && docker compose up -d
  ```

  `docker compose restart` keeps the old image. When the service sets
  `pull_policy: always`, `docker compose up -d` pulls the new image by
  itself. If your compose file pins a version, such as
  `ghcr.io/drew-chase/obsidian-server-panel:0.4.2`, change the tag first.
- **Hosted panels** are updated by the hosting provider.

## Upgrading

Desktop and service updates never stop running Minecraft servers. Recreating
the Docker container stops them cleanly, and instances marked *auto start*
come back when the panel boots. Before each upgrade, especially to a new minor
or major version:

1. Read the [changelog](CHANGELOG.md) and the release notes for anything marked
   as changed or removed.
2. Back up the panel database. In **Settings → Database** press **Copy now**,
   or run `obsidian database backup ./obsidian-backup.db`. When a new version
   first starts and has to upgrade the database, it saves a `before-update`
   copy by itself.
3. Copy `secret.key` and, for a full safety net, the whole
   [data directory](#data-directory) while the panel is stopped. Instances live
   there too, and so does the backup store unless you moved it. Back up
   important instances from the panel first.
4. Update. Desktop and standalone builds update from the panel, see
   [Updates](#updates). Docker users run
   `docker compose pull && docker compose up -d`. If you installed with the
   [install script](#install-script-1), you can also run it again with the same
   variables.
5. Check that the panel starts and your instances come back.

Database migrations only move forward, so an older release cannot open a
database that a newer one has upgraded. To roll back, stop the panel, copy the
newest `database-copies/before-update-*.db` (or your own backup) over
`obsidian.db` in the data directory, then install and start the previous
release.

## Supported versions

Only the latest release receives fixes, including security fixes. Upgrade
before reporting a bug, and see [SECURITY.md](SECURITY.md) for reporting
vulnerabilities.

Release binaries are built for Windows and Linux on `x86_64`, Linux on
`aarch64`, and macOS on Intel and Apple silicon. The Docker image covers
`linux/amd64` and `linux/arm64`.

## Security and support

- Report a vulnerability privately, as described in [SECURITY.md](SECURITY.md).
- Ask questions and report bugs in the
  [issue tracker](https://github.com/Drew-Chase/obsidian-server-panel/issues).
  Include the version, how you run the panel and the relevant lines from the
  log. Remove secrets first.
- To contribute, read [CONTRIBUTING.md](CONTRIBUTING.md).

## API

- REST API under `/api/v1`.
- Interactive docs at `/api/docs`, and the OpenAPI 3.1 spec at
  `/api/docs/openapi.json`.
- Health check at `/api/v1/health`.
- One multiplexed WebSocket at `/api/v1/ws` for console output, status,
  stats, tasks and notifications.

Create personal API tokens under your account settings. A token can do only
what its creator can do.

### Metrics

Each server's CPU, memory, players and tick rate are kept for 90 days: every
minute for 2 days, every 10 minutes for 14 days, then hourly. The Console tab
shows them under **History**, and `/api/v1/instances/{id}/stats/history`
returns them.

For Prometheus, turn on the metrics endpoint in **Settings → General** or with
`OBSIDIAN_METRICS_ENABLED=true`. It serves `/api/v1/metrics` in the
OpenMetrics format, with the servers the token's owner can read the console
of:

```yaml
scrape_configs:
  - job_name: obsidian
    metrics_path: /api/v1/metrics
    authorization:
      credentials: <api token>
    static_configs:
      - targets: ["panel.example.com:1421"]
```

## Building from source

Requirements:

- Rust (stable)
- Node.js 22 and pnpm
- [`just`](https://github.com/casey/just)
- On Linux, for the tray build: `libgtk-3-dev`, `libxdo-dev` and
  `libayatana-appindicator3-dev`

| Recipe                | What it does                                                       |
|-----------------------|--------------------------------------------------------------------|
| `just dev`            | Debug run with Vite hot reload, data in `target/dev-env`           |
| `just dev-tray`       | The same, with the tray icon                                       |
| `just build`          | Release desktop binary (tray, service, updater)                    |
| `just build-headless` | Release binary with the Docker feature set (no tray, no updater)   |
| `just docker-build`   | Build the Docker image as `obsidian-server-panel:dev`              |
| `just docker-run`     | Build and run the image on ports 1421 and 2022                     |
| `just docker-smoke`   | Set up the image and run test servers in it (see below)            |
| `just test-frontend`  | Frontend unit tests (Vitest)                                       |
| `just e2e`            | Browser tests (Playwright) against a debug build (see below)       |
| `just ci`             | Clippy, tests, type checks, frontend build, line limit, browser tests |

`just docker-smoke` downloads and runs real Minecraft servers, so it only works
with `MINECRAFT_EULA=true`, which accepts the
[Minecraft EULA](https://aka.ms/MinecraftEULA). Releases run the same test on
every platform and need a repository variable with that name and value.

`just e2e` starts a fresh panel with a throwaway data dir and drives it in
Chromium: setup, sign-in, creating, starting and using a server, uploads, and a
backup and restore. The server is a stand-in script, so no Minecraft or Java is
downloaded, but creating it still accepts the EULA, so those tests are skipped
unless `MINECRAFT_EULA=true`. Run `pnpm exec playwright install chromium`
once first, or point `OBSIDIAN_E2E_CHROME` at an installed Chrome. CI runs
them on Linux with the same repository variable.

Builds go to `target/release/obsidian`. The Vite dev server for `just dev`
needs port 3000 free.

CurseForge features need an API key at **build time**:

```bash
CURSEFORGE_API_KEY=your-key just build
```

Without a key, CurseForge is disabled and every other source still works.

Cargo features:

| Feature   | Includes                                            |
|-----------|-----------------------------------------------------|
| `desktop` | Default. `tray`, `service` and `updater`.           |
| `tray`    | System tray icon that opens the panel.              |
| `service` | `obsidian service …` commands.                      |
| `updater` | In-place updates from GitHub Releases. The check for new releases and the changelog are in every build. |
| `docker`  | Used by the Docker image. Build with `--no-default-features --features docker`. |

## License

Obsidian is free software under the [GNU General Public License](LICENSE),
version 3 or any later version (`GPL-3.0-or-later`). You may use it for any
purpose, including commercially. If you distribute it, changed or not, you must
pass on the source code and the same rights.

---

Obsidian is not affiliated with Mojang or Microsoft.
