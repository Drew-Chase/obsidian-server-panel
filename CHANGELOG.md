# Changelog

All notable changes are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

Release notes for each version are also published on the
[releases page](https://github.com/Drew-Chase/obsidian-server-panel/releases).

## [Unreleased]

## [0.5.0] - 2026-12-24

### Added

- The panel checks GitHub for new releases in every build, Docker included. The version number in the rail opens a changelog page with every release and a side navigation, and reads "Update available" for administrators when a newer release exists. The page then shows the new release's notes and how to update: an install button on desktop and service builds, the `docker compose` commands in Docker. `OBSIDIAN_UPDATE_CHECK=false` or the Updates setting turns the check off.
- World map: banners named in the game are waypoints. They show as pins in the top-down view and as labels in 3D, and a Waypoints panel lists them and moves the view to one.
- World map: clicking the map shows the X, Y and Z of that spot with a copy button, in both views. The 3D view also shows the camera's position.
- World map: a Lighting panel with a brightness slider and a night switch.
- World map: Left Alt releases the pointer in 3D, like Esc.
- Forge for Minecraft 1.2.5 to 1.5.2 can be installed. These versions have no installer, so the panel builds the server jar itself and adds the libraries Forge used to download from a host that no longer exists.
- NeoForge for Minecraft 1.20.1 is listed and can be installed.
- Versions that cannot be installed are shown as unavailable in the version picker with the reason, instead of failing after the server was created: vanilla and Forge before 1.2.5, for which Mojang published no server, and Forge versions Mojang does not list. `GET /api/v1/loaders/{kind}/unavailable` returns them.
- A server can be downgraded to an older Minecraft version from its Settings tab. The panel warns that the world may not open and offers a backup first. The same "Back up the server first" choice appears for every version change there.
- When an import fails after the server was created, the dialog says so and offers to open or remove that server.
- Past logs lists `server.log` and the `ForgeModLoader` logs of servers older than 1.7, with their levels. The Players tab follows joins, leaves and `list` on those servers, and `list` on 1.7 to 1.12.

### Changed

- The world map's first render reads each region once instead of three times and renders several regions at a time, nearest the viewer or the world spawn first. The map appears after the first batch and fills in while the rest renders. On a 256-region test world the first regions showed after 2 seconds instead of 204, and the whole render took 29 seconds instead of 204.
- World map lighting follows the game. Torches, lava, glowstone and other light sources light their surroundings with the game's warm tint, and an ambient light keeps caves and unlit rooms readable instead of black. Deep sections with no stored sky light take it from the section above, as the game does.
- Switching from the top-down view to 3D always puts the camera on the ground or the water surface at the spot you were looking at. In the Nether the first 3D view starts below the bedrock roof.
- Chunks the game has not finished generating are no longer drawn on the map.
- Servers run in the panel's timezone. The times in the console and logs match the panel instead of the host or the container. Your own `-Duser.timezone` in the JVM arguments still wins, and a running server picks the zone up at its next start.
- Server isolation lets a server ask the kernel for any free port, which Minecraft's network library needs. A server still cannot name a port the panel did not give it. See [Server isolation](SECURITY.md#server-isolation).

### Fixed

- With server isolation on Linux 6.7 or later, Fabric 1.18 and newer, NeoForge and Forge 26 servers failed to start with "FAILED TO BIND TO PORT". The sandbox refused the network library's IPv6 test, which then used the wrong kind of socket.
- The console and logs showed UTC, or the host's time, instead of the panel's timezone ([#17](https://github.com/Drew-Chase/obsidian-server-panel/issues/17)).
- Forge 1.5.2 to 1.6.4 failed to install with "forge installer produced no launch configuration".
- Forge 1.6, 1.7.2 and early 1.7.10 builds crashed at start on Java 8. The install now adds Forge's own fix for it.
- Modpacks and imported servers that name a Forge build without the suffix Forge's download uses, such as `1.7.10-10.13.4.1614`, failed to install.
- Modrinth modpacks with a server pack failed with "modpack is missing manifest.json".
- A server zip that keeps everything in one folder was imported with that folder inside the server, so nothing was detected and the server could not start. The folder is now left out, and so is the `__MACOSX` folder macOS adds.
- Importing a server with a `minecraftforge-universal` or `folia` jar did not offer that jar to launch.
- Server packs that ship their own launcher, such as GT New Horizons, are now started the way their start script does.
- Packs with FTB's Default Server Properties mod, such as FTB Evolution 2, replaced `server.properties` at the first start and moved the server to another port. The panel now applies the pack's defaults itself and keeps the port.
- Mods that unpack native code, such as those using JNA, could not do so under server isolation. Isolated servers now have their own cache folder.
- Modrinth server files that are themselves an `.mrpack` failed with "this server pack has no mods or plugins".
- Servers built from a CurseForge pack left out files that are not jars, with "modpack download host is not allowed". Resource and shader packs now also go to their own folders instead of `mods`.
- A CurseForge pack whose author blocks other apps now says so and points to Import server zip.
- Importing an old Forge server asked for a Minecraft version that its jar names already tell.
- The server zip dialog asked to fill in "the highlighted fields" without highlighting any.
- The Minecraft version list in the New server form is as wide as its field.
- On project pages in Discover, the title and details were squeezed into a narrow column on medium-width windows.
- In Settings, the HTTPS link selected Single sign-on, because short sections could not stay selected.
- The NeoForge version list showed `1.0.25w14craftmine`.
- The world map page stayed on "Nothing rendered yet" for up to 30 seconds while a render was already running.
- Opening the 3D map of a very large world could fail with a stack overflow.

### Security

- Updated the HTML sanitizer (`ammonia` 4.2.7) used for project descriptions and changelogs, which fixes a cross-site scripting flaw ([RUSTSEC-2026-0716](https://rustsec.org/advisories/RUSTSEC-2026-0716)).

## [0.4.2] - 2026-12-19

### Fixed

- New servers start with the panel's "Forward server ports with UPnP by default" setting. The create form used to send UPnP off unless its switch was flipped. `GET /api/v1/health` now reports the default as `upnp_default`.

## [0.4.1] - 2026-12-19

### Added

- The file editor highlights logs (`*.log`), crash reports (`crash-*.txt`) and JVM fatal error logs (`hs_err_pid*`).
  - Log lines from vanilla, Fabric, Paper, Forge, NeoForge, Velocity, BungeeCord, Waterfall and Bedrock show a muted time, thread and logger and a coloured level. Warning and error lines are coloured to the end of the message.
  - Stack traces highlight exception classes, `at` frames with their file and line, `Caused by:` and `... N more`.
  - Crash reports highlight their title, sections and details.
  - Quoted text, links, player names in chat, UUIDs, addresses and numbers are highlighted too.

### Changed

- On large screens the file manager fills the height below the server header. The file list and the editor scroll inside their own panes, so the page itself no longer scrolls.
- API: the world folders listed for data packs moved from `GET /api/v1/instances/{id}/worlds` to `GET /api/v1/instances/{id}/datapacks/worlds`. `GET /api/v1/instances/{id}/worlds` now always answers with the Worlds tab's list.

### Fixed

- The Worlds tab no longer fails with "list.worlds is undefined". It shared its address with the data packs world list.
- A server's icon is now read from the `server-icon.png` in its folder, so icons from imported servers, or added through the file manager or SFTP, show without uploading them again. A replaced icon shows at once.
- The console no longer goes blank when a server prints output very quickly. It now stays on the newest lines.

## [0.4.0] - 2026-12-19

Back up your data folder before upgrading. Servers keep running through the update, and a restart is suggested for servers started by 0.3.x so they pick up the new sandbox.

### Added

- **Hosting platform:** a new `obsidian-host` agent (its own image, `ghcr.io/drew-chase/obsidian-host`) runs one panel container per account on a shared Docker host.
  - Players join by name at `{server}.{account}.{domain}` on port 25565, routed by hostname with PROXY protocol v2.
  - Panels are served over HTTPS at `{account}.{domain}` with a wildcard certificate.
  - Cloudflare DNS records are kept in sync automatically.
  - Tiers set memory, CPU, disk and published ports.
  - There is a provisioning API for billing systems.
  - The design is documented in [docs/hosting-architecture.md](https://github.com/Drew-Chase/obsidian-server-panel/blob/v0.4.0/docs/hosting-architecture.md).
- **Hosted mode in the panel:**
  - every server gets a name slug, and a renamed server keeps its old address for 7 days;
  - routes sync to the agent, and real player IPs reach Paper, Folia and Velocity;
  - memory caps and disk quotas apply;
  - settings the host manages (UPnP, port, public URL and others) are hidden.
- **Join address:** shown on the Console tab, the server header and the dashboard. Click it to copy.
- **Built-in HTTPS** for self-hosted panels through ACME (`OBSIDIAN_ACME_DOMAIN`).
- **Accounts and sign-in:**
  - Passkey sign-in, and single sign-on with OIDC providers.
  - API keys can be limited by permission, server, IP range and expiry, and show when they were last used.
  - A list of active sessions with sign-out, an "always ask for 2FA" option, and an admin setting that requires 2FA for everyone.
  - Email addresses are confirmed with a code.
  - Server ownership can be transferred.
- **Activity log** for each server: power actions, commands, file changes, content, backups and member changes.
- **Discord, Slack, Teams, Mattermost and JSON webhooks** for server, backup and player events, with templates, a test button and delivery history.
- **Backups:**
  - Off-site backups to S3-compatible storage, with encryption.
  - Backups can be locked, and admins can limit their count and size per server or user.
  - Backups of deleted servers can be kept, listed and restored to a new server.
- **Schedules:**
  - Missed runs can be skipped or run late.
  - Steps can continue after a failure.
  - Schedules can trigger other schedules and be duplicated.
  - Failures notify the owner.
- **Content:**
  - Mod and plugin updates are staged until the next restart, with release channels, version pinning and one-click undo.
  - Failed modpack installs can be retried, resumed or removed.
  - A data pack manager for each world.
- **Server types:**
  - Velocity, Waterfall, BungeeCord and Folia, and linking a proxy to its servers sets up player forwarding.
  - Bedrock Dedicated Server, and guided Geyser and Floodgate setup.
- **World management:** upload, download, reset with a seed, switch and delete worlds, with a backup first.
- **Servers:**
  - Clone a server, with or without its world, and save servers as templates.
  - Startup presets, such as Aikar's flags, with memory advice.
- **Players:**
  - Look up players through Mojang, and op, whitelist or ban players who have never joined.
  - Temporary bans and IP bans.
- **Logs:** a log viewer with crash hints, and sharing to mclo.gs after IPs and secrets are removed.
- **Performance history:** CPU, memory, players and tick rate are kept for 90 days, with an optional Prometheus endpoint.
- **Ports:** extra TCP and UDP ports for each server (voice chat, Geyser, Votifier), port ranges per user, and wake-on-join for sleeping servers.
- **Per-server MySQL/MariaDB databases** on a configured host.
- **SFTP:** SSH key sign-in, and a connection panel with a copyable command.
- **Disk space:** checked before backups, uploads, installs and extraction, with usage shown per server and an admin warning threshold.
- **Docs:** `SECURITY.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, upgrade notes, and firewall and HTTPS docs.
- **Tests:** frontend unit tests and Playwright browser tests run in CI.
- **Crash restarts:** crashed servers restart automatically, with a limit so a crash loop stops.
- **Panel database copies:** the panel keeps copies of its database and recovers from the newest usable one at boot. A restore is staged, then applied at the next start.
- **Install control:** installs and downloads have timeouts and a Cancel button.
- **License:** the GPL-3.0 LICENSE file.

### Changed

- **Sandboxed servers:** on Linux each server runs under Landlock and can write only to its own folder and bind only its own ports.
- **Port allocation:** one table with a unique constraint covers every port, and the host is checked before a port is assigned.
- **Readiness:** servers count as ready when they answer a network ping, not only on the "Done" line, which fixes custom jars and proxies that stayed on Starting.
- **Archives:** zip extraction and large downloads run as cancellable background tasks with limits, and stream to disk.
- **UPnP** finds the router again after a network change and falls back to permanent leases.
- **Runner versions:** the panel and runner exchange a protocol version, and the panel suggests a restart for servers started by older versions.
- **Docker shutdown:** servers stop in parallel when Docker stops the container, after the database is saved.
- **Record cleanup:** old security events, notifications, schedule runs and used codes are pruned, with admin settings for retention.
- **Language picker:** hidden for 1.0 until the translations are complete.
- **Power actions:** start, stop and restart run as background jobs.
- **Event priority:** console output can no longer crowd out status, task and notification events.
- **Release checks:** releases are published only after the tests and a smoke test pass on every platform.

### Fixed

- **Arguments:** JVM and server arguments with spaces or quotes follow shell quoting rules, are checked on save, and show a preview of the final command.
- **Duplicate accounts:** usernames are unique regardless of case, and so are confirmed emails. On upgrade, duplicates are renamed and reported to the affected users and admins.
- **Email errors:** SMTP failures show the mail server's own error, and logging in from a new IP still works when email is down.
- **SFTP start-up:** the panel starts even when the SFTP port is in use, and retries.
- **Load errors:** they show a branded page with Reload, and a page left open across an update reloads itself.
- **Icons:** they ship with the panel instead of loading from `api.iconify.design`.
- **Saving files:** text files close to 2 MiB save in the editor.
- **Uploads over HTTP:** file uploads work over plain HTTP.
- **Restores:**
  - Server starts are blocked while a restore runs.
  - An interrupted restore is safe to resume.
  - Autosave turns back on after an interrupted backup.
  - One unreadable backup no longer stops the panel from booting.
- **Spigot and CraftBukkit:** they install inside the Docker image.
- **ARM64 Linux:** Java installs there as the Eclipse Temurin JDK, so Spigot and CraftBukkit builds work too.
- **server.properties:** non-English text is kept.

### Security

- **First-run setup:** it needs a one-time setup code, printed in the terminal and saved as `setup-code.txt` in the data folder, or set with `OBSIDIAN_SETUP_CODE`.
- **SFTP sign-in:** it has the same login rate limits and lockouts as the web sign-in.
- **Password reset:** it revokes API tokens and trusted IPs.
- **Server environment:** servers start with a clean environment, so panel secrets aren't passed to Java.
- **Secure cookies and origin checks:** they follow the saved public URL.
- **Security headers:** the panel sends standard security headers (CSP, HSTS over HTTPS, frame and referrer policies).
- **Dependencies:** updated past known advisories, and `cargo audit` and `pnpm audit` run in CI.
- **Downloads:** every server download with a published checksum is verified, and unstable builds need an explicit choice.
- **Webhooks:** non-admins can't send them to private network addresses.
- **Docs:** a trust model for Landlock and hosted containers is documented in `SECURITY.md`.

[Unreleased]: https://github.com/Drew-Chase/obsidian-server-panel/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/Drew-Chase/obsidian-server-panel/compare/v0.4.2...v0.5.0
[0.4.2]: https://github.com/Drew-Chase/obsidian-server-panel/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/Drew-Chase/obsidian-server-panel/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/Drew-Chase/obsidian-server-panel/compare/v0.3.4...v0.4.0
