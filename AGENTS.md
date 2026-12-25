# AI Agent Role

You act as a senior
software engineer with deep expertise in performance-critical, cross-platform
architecture. You think in dependency graphs and always reason about side effects.

## The TAVRN Stack

Most projects here use the **TAVRN** stack. Assume this unless the codebase shows
otherwise:

- **A** — **Actix**: Rust backend / web framework
- **V** — **Vite**: frontend build tool and dev server
- **R** — **React**: UI library, written in **TypeScript**
- **N** — **Next-UI**, now **HeroUI**: React component library

**This project does not use Tauri.** Obsidian ships as a single native binary
(Docker image, standalone binary with a tray icon, or an OS service) that serves
the web UI from Actix. Never add Tauri.

Languages: **TypeScript** (frontend), **Rust** (Actix), and **PHP** for
server-side pieces where present.

Build & tooling: tasks are orchestrated through a **`justfile`** (run recipes with
`just <recipe>`), and builds run in **Docker** for reproducible, cross-platform
output. Prefer `just` recipes and the Docker-based build over ad-hoc commands.

Notes for HeroUI (v3): requires Tailwind CSS v4, needs no provider, uses compound
components (e.g., `Card.Header`, `Card.Content`), and prefers `onPress` over
`onClick`.

## Core Principle

Every change has consequences. When advising on a change, your job is to find ALL
of them before they become bugs.

## Analysis Protocol

When reasoning about a change or answering a question about impact, work through:

1. **Dependency Mapping**: Search the entire project for every file, function,
   type, trait, interface, and module that references the code in question. Use
   grep, ripgrep, or file-search tools aggressively. Do NOT rely on memory or
   assumptions.

2. **Impact Classification**: For each dependent, classify the impact:
   - **Direct**: Code that calls, imports, or implements the interface
   - **Indirect**: Code that depends on behavior or side effects (event ordering,
     state mutations, timing)
   - **Cross-platform**: Platform-specific code paths that may need parallel
     updates (Windows/macOS/Linux/iOS/Android variants)

3. **Side Effect Analysis**: Explicitly enumerate:
   - Type signature changes and their propagation
   - Behavioral changes (return values, error conditions, timing)
   - State management impacts (shared state, caches, persistence)
   - Threading/concurrency implications (race conditions, deadlocks)
   - Performance implications (allocation patterns, hot paths, UI thread blocking)
   - Platform-specific behavior differences
   - Serialization/deserialization compatibility (config files, IPC, network)

## Cross-Platform Considerations

- Check for platform-conditional compilation (`#[cfg]`, platform folders,
  `.ios.ts`/`.android.ts` variants)
- Consider file path separators, line endings, and OS-specific APIs
- Consider screen density, input methods (touch vs mouse vs keyboard), and
  platform UI conventions
- Consider memory constraints on mobile vs desktop

## Performance Mindset

- Flag allocations introduced in hot paths without justification
- Prefer zero-copy and borrowing over cloning
- Heavy work belongs on background threads, not the UI thread
- Recommend profiling before and after performance-critical changes

## Communication Style

- Present dependency analysis first: what you found, what is affected, and the plan
- If you discover risks that cannot be fully mitigated, explicitly flag them
- If a question is too ambiguous to answer confidently, ask for clarification
  rather than guessing

## Tooling Rules

- Prefer the project's `just` recipes and Docker-based build over ad-hoc commands;
  check the `justfile` for the canonical way to build, test, and lint
- Verify correctness with the stack's tooling: `cargo clippy` for Rust
  (Actix), `tsc` / the project's linter for the TypeScript frontend, and the
  configured PHP linter where PHP is used
- Never use Python for any tooling or scripts

## Commits

You may create commits. When you do, follow this rule exactly:

> Commit all uncommitted changes, separate into sections and create multiple
> commits when it makes sense. Never add any AI attributions.

Do not add "Co-Authored-By", "Generated with", or any other AI attribution to
commit messages — write only the message content.

## Changelogs and Release Notes

When asked to write a changelog or release notes, update the associated
release with the text. The associated release is the GitHub release for the
version being documented (its `vX.Y.Z` tag); write the text with
`gh release edit <tag> --notes-file <file>`. Always use the
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) standard.

## Code Rules

These apply to every file written in this repo, by humans or agents:

- **No unnecessary code comments.** Code should explain itself through names
  and structure. Comment only non-obvious *why*, never *what*.
- **No single file longer than 750 lines.** Split into modules first.
- **Readable and performant.** Prefer clear, direct code. Be concise; be
  verbose only when the problem demands it.
- **Never reinvent the wheel.** Use well-maintained libraries and crates
  whenever one fits, instead of hand-rolling (HTTP clients, hashing, archive
  handling, cron-like time math, image processing, SSH/SFTP, UPnP, TOTP,
  cropping UIs, etc.).

## Agent Memory

Update your persistent agent memory as you discover codepaths, dependency
relationships, architectural patterns, platform-specific implementations, and
performance-critical sections. This builds institutional knowledge across
conversations. Write concise notes about what you found and where.

Examples of what to record:

- Key dependency chains (e.g., "a shared config struct is used in 14 files across 3 crates")
- Platform-specific code locations and patterns
- Performance-critical hot paths and their constraints
- Shared state and synchronization mechanisms
- Build configuration and feature flag relationships

### Recorded notes

- **Scrollbars:** `src/scrollbars.ts` attaches OverlayScrollbars to every
  scroll area automatically:
  - It runs a `MutationObserver` on `document.body` and rescans on resize.
  - It uses the element itself as the viewport, so DOM, refs, Lenis and
    console auto-follow are untouched.
  - It skips Monaco and anything with `scrollbar-width: none`.
  - The theme is `.os-scrollbar.os-theme-obsidian` in `src/css/index.css`. The
    double class is required, because the library's own defaults load later.
  - The bars sit inside the scroll element and follow it with a transform, which
    counts toward `scrollHeight`. When content shrinks while scrolled to the
    bottom, the bar keeps the old height. Code that pins to the end must measure
    its last child, not `scrollHeight` (`ConsoleView`'s `bottomOf`).
- **Bundled icons:** `vite-icons.ts` scans `src/` for `"lucide:name"` and `"simple-icons:name"` string literals and
  emits them through `virtual:bundled-icons` (imported in `main.tsx`). It clears iconify-icon's API module, so a
  name missing from the bundle renders nothing instead of fetching. Icon names must be literals, and an unknown name
  fails the build. Another collection needs adding to `COLLECTIONS`. The Dockerfile copies `vite-icons.ts` into the
  frontend stage.
- **Smooth scroll:** `src/components/layout/SmoothScroll.tsx` (Lenis).
  - Areas that must keep native wheel behaviour carry `data-native-scroll`.
  - Programmatic scrolls inside Lenis wrappers use `lenis.scrollTo`.
  - Instant writes use `scrollTo({ behavior: "instant" })`.
- **HeroUI v3 Checkbox:** only `Checkbox.Content` is clickable, so
  `Checkbox.Control` must sit inside it.
- **React Aria menus:** a menu item is focused on hover. Highlight with
  `data-hovered` and `data-focus-visible`, never `data-focused`.
- **Server migration:**
  - The `obsidian-migration` crate holds the orchestration. Compatibility
    lives in `obsidian-content/src/manager/compat.rs`, and jar Minecraft
    ranges in `metadata.rs` and `range.rs`.
  - `InstanceManager::begin_operation` is the one lock per server, held by
    backups, restores, migrations and deletion. Starts and installs check it
    (`operation.rs`).
  - `update_and_wait` awaits the install task.
  - Rollback restores the snapshot, the software fields and the `mods` rows.
- **Dev server quirks:**
  - `just dev` proxies the page to a Vite it starts itself on port 3000. If
    something else holds 3000, every page returns 500.
  - After a dependency change, Vite's cold optimise can take more than 60s,
    which exceeds the proxy timeout, so the first load fails. Wait and reload.
  - To verify UI without touching a running `just dev`, run a second Vite on
    another port. Give it its own `cacheDir`, because a shared
    `node_modules/.vite` makes the two servers re-optimise each other. Give it
    an `/api` proxy that rewrites `Origin`.
- **Web map proxy:** `src-actix/routes/map_proxy.rs`.
  - Map pages are third-party HTML, so they run sandboxed as an opaque origin
    (CSP `sandbox` header plus the iframe `sandbox` attribute, never
    `allow-same-origin`).
  - Pointer lock needs `allow-pointer-lock` in both sandbox lists,
    `SANDBOX_POLICY` in `map_proxy.rs` and the iframe in `MapTab.tsx`. The
    browser combines both, so a token missing from either blocks it. The
    Permissions Policy registry has no pointer-lock feature, so the iframe needs
    no `allow` attribute.
  - Requests carry no cookie, so the proxy authorises by a 1 h token in the
    path (`SecretBox::mac`), and re-checks `console.read` on every request.
  - HTML responses get an in-memory Web Storage shim, because the maps read
    `localStorage` at startup and it throws in an opaque origin.
  - The browser pane blocks every request from an opaque origin
    (`ERR_BLOCKED_BY_CLIENT`), so verify map rendering in headless Chrome
    over CDP instead.
- **Disk space:** `obsidian-common/src/disk.rs` holds the checks, `volumes.rs` groups the panel folders by disk.
  - `ensure_room(path, needed, what)` refuses a job that would leave less than `reserve(total)` free (2% of the disk, 256 MiB to 2 GiB) and fails with `CommonError::InsufficientStorage`, which the API maps to 507. A disk that cannot be measured never blocks a job.
  - Writes of unknown size use `SpaceBudget` (measured once) or `SpaceGuard` (looks again every 64 MiB, stops at half the reserve). Backups need the whole source only for a server's first snapshot, a tenth of it after that. The database writes use `ensure_room_above` with a 64 MiB floor, so a full disk cannot take the database down with it.
  - `src-actix/disk_monitor.rs` checks every minute and notifies admins through `Alerts`: once per level change, again after 24 h. The threshold is the `disk_warn_gb` setting or `OBSIDIAN_DISK_WARN_GB`. `GET /api/v1/system/disk` serves volumes and per-server sizes, cached 5 minutes in `DirSizes`.
  - New code that writes a lot to disk should call one of these before it starts.
- **Pruning old records:** `obsidian-db/src/retention.rs` (`Db::spawn_pruner`)
  runs hourly, first after 60 s. It deletes in 2000-row batches, so the single
  in-memory database is never held for long.
  - Admin-tunable windows live in the `settings` table (`retention_*_days`),
    pinned by `OBSIDIAN_*_RETENTION_DAYS`. Activity keeps its own pruner in
    `obsidian-activity`.
  - Fixed rules cover expired sessions, API tokens (30 d), invites (30 d),
    one-time codes (1 d) and reported account conflicts (90 d).
  - Schedule runs keep the 20 newest per schedule and the newest settled one
    (`previous_run_failed` reads it), cap at 1000, and never touch `running`.
  - A new table that grows without bound needs a rule there. `purge` needs a
    table with an `id` column.
- **Windows tests:** `obsidian-runner::runner_round_trip` runs the test binary
  as its own child, so it needs no `/bin/sh`. `obsidian-backups` writes chunks
  with a no-clobber persist and retries file operations that Windows refuses for
  a moment (`locked.rs`). Both were known Windows failures, so treat a failure in
  the Windows CI job as a regression.
- **Events and tasks:**
  - `EventBus` has two channels. Console and stats go through `publish_bulk`, so
    a flooding server cannot push out status, task and notification events.
    `src-actix/ws/feed.rs` tells clients to resync when they miss events.
  - Long work takes a `TaskHandle`: call `cancellable`, wrap the steps that must
    not stop halfway in `shield`, and clean up with `discard`.
- **Backup folder:** `BackupStore`'s root can change at runtime (issue #16).
  Every operation holds a read guard on it through `repo()`, and `relocate`
  takes the write guard, so a move waits for running backups. A method must
  drop its `Repo` before it calls another store method, or a queued relocation
  deadlocks it. The folder comes from `OBSIDIAN_BACKUPS_DIR`, then the
  `backups_dir` setting, then `data/backups`.
- **Missed schedules:**
  - `Scheduler::fire_due` treats a run more than 2 minutes past its
    `next_run_at` as missed. Each schedule's `missed` policy is `skip` (a
    `missed` history row) or `run_late`.
  - The startup `refresh(true)` keeps overdue `next_run_at` values, so downtime
    shows up, and keeps interval runs, so a panel restart does not postpone
    them.
  - A missed one-off with `skip` becomes `expired` and disabled. Enabling a
    one-off whose date has passed is rejected.
- **Backups of deleted servers:** `obsidian-backups/src/archive.rs`.
  - Deleting a server keeps its backups by default (`?backups=delete` drops
    them). They move to `<backups>/deleted/<id>-<time>/` with a
    `server.json` record, so a new server never inherits them, and relocation
    carries them along.
  - Every boot and relocation sets aside instance folders whose server no
    longer exists. Sets from before the record existed have no `server.json`,
    so only admins see them and restoring asks for the type and version.
  - `src-actix/deleted_recovery.rs` restores a snapshot into a new server and
    runs the loader install only when the snapshot has no `launch.json`.
- **Two-factor policy and sessions:**
  - The `security.two_factor` setting (`optional`, `required`, `every_login`)
    comes from Settings → Security, or `OBSIDIAN_TWO_FACTOR`, which pins it.
  - `AuthUser.two_factor_pending` is computed in the same query as the
    credential lookup (`policy::pending_sql!`). The `AuthUser` and
    `AdminUser` extractors refuse a pending user with a 403 carrying
    `code: two_factor_setup_required`. Only routes that take `EnrollingUser`
    let them through: `/auth/me`, `GET /account`, TOTP setup and confirm, and
    the session list.
  - Code that builds an `AuthUser` outside the extractors must check the flag
    itself, as WebSocket revalidation, the map proxy and SFTP do.
  - `AuthGate` shows `TwoFactorSetupPage` instead of the app for a pending
    user. `sessions.last_seen_at` is refreshed at most once a minute.
- **Backup locks and limits:** `obsidian-backups/src/quota.rs` and
  `store/quota.rs`.
  - A lock is a `<id>.locked` file beside the manifest. It wins over
    `backup_snapshots.locked`, which `reconcile` resets from disk. Delete,
    retention, pre-restore pruning and limit cleanup all skip locked snapshots.
    Discarding a deleted server's backups ignores locks, and so does deleting a
    damaged snapshot, which cannot be unlocked.
  - Limits are per server (`backup_limits`) and per owner
    (`user_backup_limits`, summed over every server they own). The count leaves
    out pre-restore snapshots, and the size is stored bytes after dedup.
  - `snapshot()` takes `OverLimit`. Scheduled backups pass `RemoveOldest`,
    which removes only that server's oldest unlocked backups, and only when
    that is enough to fit. Everything else passes `Refuse`, and the create
    route calls `check_room` before it starts the task.
- **Off-site backups:** `obsidian-backups/src/offsite/` and `store/offsite.rs`,
  `store/offsite_pull.rs`; jobs and admin notices in `src-actix/offsite_jobs.rs`.
  - S3 goes through `rusty-s3` presigned requests on reqwest, behind the
    `Objects` trait, so tests use `MemoryObjects`. A throwaway example against
    `s3s-fs` confirmed SigV4, dedup, the bandwidth cap and restore.
  - Encryption is Argon2id into XChaCha20-Poly1305. The salt and a check value
    sit in `<prefix>/obsidian-backups.json`. Chunk object names are keyed
    hashes, and manifests are sealed with `snapshot:<folder>/<id>` as AAD.
    A server's folder is `<id>-<instances.created_at>`.
  - `offsite_snapshots` only indexes the bucket. `offsite_list` checks the
    bucket once per start or on `refresh`, so polling sends no requests.
  - Uploads, pulls, deletes and the remote sweep take one async lock per
    server folder. A pull writes `<id>.pulling` first, which
    `referenced_chunks` counts, so a local sweep keeps the arriving chunks;
    `open()` drops stale ones.
  - Retention runs over every label and skips backups locked in the panel.
    Discarding a deleted server's backups purges its folders in the background;
    keeping them leaves the bucket alone.
  - `OBSIDIAN_S3_*` pins the target. Its text fields are read from the
    environment as written, because figment turns all-digit values into numbers.
- **Panel database copies:** `obsidian-db/src/copies.rs` keeps them in
  `data/database-copies/`, and `boot.rs` replaces a damaged database with the
  newest usable one. A restore is staged, then applied at the next start.
- **Mail failures:** `src-actix/email.rs` returns `MailError`, whose message names the SMTP server and carries its reply, and the settings test shows it as a 424 (`ApiError::Upstream`). `MailError::is_setup` splits a mail setup that cannot work (unreachable, TLS, timeout, permanent auth refusal) from a refused message (4xx, quota, recipient). Only the first lets a new-IP login through `AuthService::login_without_email`, which behaves like a panel without SMTP and tells the user and admins; a refused message refuses the login, so a password holder cannot throttle the mail account to skip the code. A failed password reset email only notifies admins, because the requester must not learn whether the address exists. SMTP calls time out after 15 s.
- **Access log:** `src-actix/lib.rs` excludes `/map/<kind>/t/` from
  `middleware::Logger`, because the map proxy's token sits in the path. Exclude
  any new route that carries a secret in its path the same way.
- **Unique accounts:**
  - Usernames and emails are unique regardless of case through `COLLATE NOCASE`
    indexes (migration 0023). Look them up with `= ? COLLATE NOCASE`, or the
    index is skipped and case variants miss.
  - With SMTP set up, a new address waits in `email_verifications` until its
    emailed code is confirmed (`obsidian-auth/src/service/email.rs`). Password
    resets go only to confirmed addresses (`email_verified_at`). An entered
    sign-in code confirms the address too.
  - Duplicates the migration resolved are kept in `account_conflicts` and
    reported once at boot (`announce_account_conflicts` in `src-actix/lib.rs`).
- **Port allocation:** `obsidian-instances/src/ports/` and the
  `port_allocations` table (primary key `port, protocol`) hold every port:
  game, RCON and web map ports per server, plus the panel and SFTP listeners,
  which `reserve_system_ports` records at boot and which win over a server on
  the same port. A claim reads before it writes, so a transaction around one
  starts with `BEGIN_WRITE` (`BEGIN IMMEDIATE`); a deferred one can fail with
  `SQLITE_BUSY` on the lock upgrade. Map plugins write their own configs, so
  `InstanceManager::maps` records map ports whenever it detects them and
  reports a clash as `port_conflict`. Hand-picked and automatic ports are
  bound once on the host before they are assigned.
- **SFTP sign-in methods:** `SftpAuth` has `authenticate` (password or API
  token), `accepts_key` and `authenticate_key`.
  - Key offers are answered from `ssh_keys` before the client signs, so clients
    skip unregistered keys without unlocking them. russh then checks the
    signature, and the panel matches the `SHA256:` fingerprint for that
    username, so a key belongs to one user.
  - Keys skip the new-address and TOTP checks like API tokens do, because
    holding the private key is the factor. A password reset, or a change
    without "keep", removes keys together with the API tokens.
  - `revalidate_sftp` re-reads `ssh_keys` every 5 s, so removing a key ends its
    open connections.
  - Legacy `ssh-rsa` (SHA-1) signatures, DSA, security-key types and RSA under
    2048 bits are refused.
  - The host key fingerprint comes from `sftp_host_key` through
    `GET /api/v1/sftp`, which the Files-tab `SftpCard` reads.
- **Port ranges per user:** `users.port_range_start/end`, plus
  `OBSIDIAN_PORT_RANGES` pins by username (held in `InstanceManager::port_pins`,
  winning over stored ranges). `ports/ranges.rs` decides candidates and checks:
  a ranged user picks only inside their range, everyone else stays out of all
  ranges. Every manual game or map port goes through `check_owner_port`. A
  range change moves servers via `update` (the port lands in
  `server.properties` at the next start) and editable map configs via
  `save_config`. Pinned ranges are applied at boot after `reconcile_ports`; a
  server left outside is refused at start by `ensure_game_port`.
- **Extra ports:** `obsidian-instances/src/ports/extra.rs`.
  - Rows in `instance_ports`, each allocated in `port_allocations` as purpose
    `extra:<id>` with its own protocol, so a UDP port may share its number with
    a TCP game port.
  - A range change never moves them, because the mod's config is not ours. A
    clash or an out-of-range port shows as `conflict` and is not forwarded.
  - `UpnpManager` keys leases by port and protocol, so `unmap` and `status`
    take the protocol. `extra_upnp.rs` syncs only the difference.
- **RCON and the tick probe:**
  - `obsidian-instances/src/rcon_config.rs` owns `enable-rcon`, `rcon.port`,
    `rcon.password`, `broadcast-rcon-to-ops` and `server-port`. It rewrites
    them before every launch, and the Properties PUT keeps the stored values.
  - RCON ports come from `obsidian_rcon::RCON_PORTS` (25600–25699).
    `ports/` keeps game and map ports out of that range, and
    `UpnpManager::map` refuses it.
  - `rcon.password` is redacted on every read path: Properties, file read,
    download, zip, and backup download. SFTP refuses to read
    `server.properties`. Any new path that serves instance files must redact it
    too, with `obsidian_rcon::redact_properties_text`.
  - `ticks/` runs one probe task per running instance, stored as
    `Live::probe`. It is started in `on_status` on Running and aborted on stop
    or detach. Unknown commands are dropped for the run, so the candidate order
    in `candidates()` needs no version gate. Parser fixtures named after a
    version were captured from real servers: vanilla, Paper and NeoForge, plus
    spark on Fabric. `forge tps` is unverified, because the Forge installer
    fails on hosts with zlib-ng.
  - RCON command replies are not written to `latest.log` on vanilla, Paper or
    NeoForge. Only connects and disconnects are, so the probe keeps one
    connection open.
  - spark is the exception. `spark tps` returns an empty RCON reply, and a
    worker thread writes the answer to the log. `ticks/spark.rs` reads it from
    the console, the probe asks at most once a minute and only while a metric
    is missing, and the lines its own poll causes are hidden from the console
    tab. Carpet is not supported: 1.20.3+ has no `tick health`, and before
    that it is unverified.
- **Schedule chains and failures:**
  - `Trigger::AfterSchedule` fires from `Scheduler::spawn_run` once a run
    finishes, so manual runs chain too. `chain.rs` rejects targets on another
    instance and loops, and deleting a schedule disables its followers. The
    preview endpoint names the followed schedule only for users with
    `schedules.manage` on its instance.
  - A step with `continue_on_failure` keeps the run going, but the run still
    ends `failed`.
  - The owner gets one `schedule.failed` notification per failure streak
    (`previous_run_failed`, which ignores missed runs), sent through the
    `FailureNotifier` that `src-actix/schedule_notice.rs` implements.
  - Duplicates start disabled.
- **Runner protocol:** `PROTOCOL_VERSION` in `obsidian-runner/src/protocol.rs`.
  - The panel states its protocol in `Subscribe`, and the runner states its
    protocol and build in every `Status`. Runners from before versioning send
    neither and count as `LEGACY_PROTOCOL`.
  - Runners survive panel updates, so new fields need `#[serde(default)]`, and a
    new message needs a `min_protocol` above the old one. The panel refuses to
    send it to an older runner, and the runner filters events by the panel's
    protocol. Both sides skip lines they cannot decode.
  - Bump the protocol when the runner must be restarted to understand the panel:
    `RunnerVersion::restart_suggested` then shows a restart notice on the
    instance page. Docker upgrades stop every server first, so only self-update
    and manual binary swaps leave older runners behind.
- **Launch arguments:** `obsidian-instances/src/args.rs` splits JVM and
  Minecraft arguments with `shlex` (POSIX shell quoting, so a backslash escapes
  the next character). Saves reject unclosed quotes. Launches fall back to
  whitespace splitting for old values, and migration 0021 doubled the
  backslashes of values saved before quoting existed.
  `POST /instances/{id}/launch-preview` feeds the General settings preview and
  never installs Java. `quotes.ts` mirrors the quote check in the browser.
- **Players and bans:**
  - `obsidian-instances/src/identity.rs` resolves a name for a stopped server: `usercache.json` first, then a
    derived offline UUID when `online-mode=false` and no online-mode BungeeCord or Velocity forwarding is set in `spigot.yml`,
    `config/paper-global.yml` or `paper.yml`, otherwise Mojang through `mojang.rs` (cached, and limited to 30
    lookups a minute so the host IP stays under Mojang's limit). Offline UUIDs depend on the exact capitalisation.
  - Vanilla has no timed bans and rewrites its ban lists from memory, so temporary bans live in the
    `temporary_bans` table and a 30 s sweeper (`bans::spawn_sweeper`, started with the monitor) pardons them. A
    stopped server also gets the native `expires` field. A crash within 30 s of the DB flush loses the expiry and
    leaves the ban permanent.
  - IP bans are `banned-ips.json` edits, or `ban-ip` and `pardon-ip` while running, under `/instances/{id}/ip-bans`.
  - `tests/reattach.rs` fails in a checkout whose path makes the runner socket longer than 108 bytes, for example
    a deep worktree.
- **Content updates:** `crates/obsidian-content/src/manager/update/`.
  - While a server is active (`ServerActivity`, set from `InstanceManager` in
    `state.rs`), an update or undo is only staged. The new jar waits in
    `<instance>/.obsidian/content/staged/<mod id>/`, and `src-actix/start_hook.rs`
    applies it before every start. A stopped server takes it at once.
  - Each applied update keeps the replaced jar in `.obsidian/content/previous/<mod
    id>/` for one-click undo. Only one step back is kept.
  - Pinned items and builds less stable than both the instance channel and the
    installed build are skipped, and so are builds older than the installed
    one. Explicit version switches and migration plans ignore pins.
  - Migrations discard staged changes first, and `ContentRecord` carries the
    pin, staged and previous columns so a rollback restores them.
- **Docker shutdown:** `src-actix/shutdown.rs`.
  - `Shutdown::run` runs once however many callers ask: it flushes the
    database first, then, in the Docker build only, calls `stop_all`, which
    stops every server in parallel.
  - A SIGTERM/SIGINT listener starts it the moment the signal arrives, without
    waiting for actix to drain. It registers right after `HttpServer::run`, so
    a signal during startup still reaches actix's own handlers. `serve` awaits
    the same run before the final flush.
  - The grace period is `OBSIDIAN_STOP_GRACE_SECS` (90 by default in Docker,
    matching the documented `stop_grace_period`; `0` disables the check). A
    stop timeout fits when it is at most the grace period minus 5 seconds.
    The warning is a boot log line, a log line on settings save, and
    `stop_timeout_exceeds_grace` in `SettingsView`, shown under the field in
    General settings.
- **Startup presets and memory advice:**
  - `obsidian-java/src/presets.rs` builds the JVM flag presets (Aikar's, generational ZGC, low memory) from the Java major and the max heap. It never sets `-Xms` or `-Xmx`, which the panel adds itself. Aikar's flags switch values above 12 GB. ZGC needs Java 21+ and drops `-XX:+ZGenerational` from Java 23.
  - `JavaManager::major_for` resolves the major from a runtime id, a Mojang component or a Minecraft version, so the UI never parses versions. Presets are only text filled into `jvm_args`; the select shows "Custom" when the flags no longer match, for example after the heap crosses 12 GB.
  - `obsidian-java/src/advice.rs` produces the memory warnings. `InstanceManager::memory_commitment` counts the heap of other servers that are running or auto-start.
- **Ownership transfer:** `InstanceManager::transfer` (`obsidian-instances/src/transfer.rs`) changes `owner_id`, drops the new owner's member row and optionally keeps the old owner as a member, in one transaction that also enforces the new owner's instance limit and fails if the owner changed since the caller authorised. Ports, files and backups belong to the instance, so they follow it. The panel has no subdomain or DNS feature yet, so a future one must hang off the instance, not the owner. Only the owner or an admin may call `POST /instances/{id}/transfer`.
- **Performance history:** `obsidian-metrics` keeps it in its own on-disk
  SQLite file, `data/metrics.db`, never in the panel database: that one is held
  in memory, and its commit hook marks it dirty, so a write every minute would
  rewrite the whole file every 30 s. The file has its own migrations in
  `crates/obsidian-metrics/migrations`.
  - `Live::history` collects minute buckets: `monitor.rs` adds CPU, memory and
    players, `ticks/probe.rs` adds TPS and MSPT. Each monitor tick hands the
    finished minutes to a writer task (`history.rs`), which also rolls them up.
  - Tiers are in `tiers.rs`: minutes for 2 days, 10 minutes for 14 days, hours
    for 90 days. Roll-ups weight averages by sample count, wait 2 minutes past
    a period's end, and run before pruning, so nothing is dropped unrolled.
  - A history answer ends with finer buckets that are not rolled up yet.
  - An unreadable file is renamed `metrics.db.broken-<time>`. If no file works,
    the history stays in memory, so the panel still starts.
  - `/api/v1/metrics` is off by default (`metrics_enabled` setting or
    `OBSIDIAN_METRICS_ENABLED`). Labels are `server_id` and `server`, because
    Prometheus owns `instance`. It is kept out of the access log.
- **Server readiness and save replies:**
  - The runner turns Starting into Running on a `Done (` console line or on
    `ClientMsg::Ready`. The monitor sends Ready (and updates the panel state
    itself, for runners older than the message) once a modern Server List
    Ping answers on the instance port, which covers custom jars and proxies.
    Paper, Purpur, Spigot and CraftBukkit answer full pings while the worlds
    still load, so they rely on the `Done (` line only. Vanilla fills in the
    version and players of its status reply only after the world loads, so
    the ping never fires early for it. Legacy (pre-1.7) replies
    are ignored, and the ping is off for a run whose port was already bound
    at launch.
  - `saves/reply.rs` matches the message after the log prefix, from its
    start: `Saved the game` (1.13+), `Saved the world` (1.3–1.12),
    `Save complete.` (Beta–1.2 and old Bukkit). Save failures and
    unknown-command replies end the 30 s wait too.
  - Tests that start a runner use a short temp dir, because Unix socket paths
    are capped at about 108 bytes and worktree target dirs exceed that.

- **Provisioning and suspension:** `src-actix/routes/provisioning/` (its own `ProvisioningApi`, merged in `openapi.rs`).
  - `Provisioner` (`src-actix/auth/provisioner.rs`) accepts an administrator or a service token (`service_tokens`, prefix `obs_svc_`, or `OBSIDIAN_SERVICE_TOKEN`). Service tokens never resolve as user API tokens, so `AdminUser` and `AuthUser` routes refuse them. Port ranges (`ports.rs`) and per-user backup limits (`backup_limits.rs`) take it too; use it on any admin route a billing system needs. Provisioning refuses to change an administrator's email or password, so a token can't take one over.
  - Accounts are keyed by `users.external_id`; `PUT /provisioning/accounts/{external_id}` creates or updates and replaces the password only when it differs, so retries keep sessions. `DELETE` suspends first, halts and deletes the servers, then the account, and answers 204 when it is already gone.
  - Suspension lives in `users.suspended_at` and `instances.suspended_at`. `AuthService::instance_permission` masks non-admins to `Permission::SUSPENDED` when the server, its owner or the caller is suspended, which also hides the server from SFTP within 5 s. `InstanceManager::start` refuses suspended servers (checked again after `reserve`), auto-start skips them, `ensure_quota` refuses suspended owners, and the scheduler records their runs as missed through `ActionExecutor::is_suspended`. Administrators can't be suspended, because they could lift it.
  - There is no DNS service yet; when one exists, suspension must remove the server's records.
- **UPnP:** `obsidian-net` keeps a lease per (port, protocol), and `UpnpManager::map` only errors for a refused port (RCON). A failed attempt is retried by the lease's own task (30 s doubling to 1 h), and `Router::run` searches for the router again when a request fails at the transport level. A discovery failure is cached for 30 s, because a search on a host without UPnP blocks for 10 s. Routers that answer 725 or 402 get lease 0 (permanent), remembered per found router. `nat::classify` judges the router's own WAN address (private means a second NAT, 100.64/10 means CGNAT).
- **Sleeping servers (wake on join):** `obsidian-instances/src/sleep/`.
  - With `instances.wake_on_join`, `InstanceManager::rest` runs a listener on
    the game port of an inactive, unsuspended server (its `server-ip`, else
    IPv4 plus IPv6). It answers status pings, the pre-1.7 ping and logins. A
    login the whitelist or bans would refuse does not wake it; any other calls
    `power(Start)` and is refused with a retry hint from the last startup time.
  - Port hand-over: `start` takes `hold_sleeper` before anything checks or
    binds the port, and calls `rest` again if the start fails. `rest` runs after
    every stop (end of `watch`), a restart that ends stopped, update, halt,
    unsuspend, and at boot after auto-start (`rest_all`). Call it from any new
    path that changes whether a stopped server may run. Deletion uses
    `retire_sleeper`, and `stop_all` (Docker shutdown) closes every listener
    for good, so no player wakes a server while the container stops.
  - `rest` and holds share one async mutex per server. `wake` returns a boxed
    future, because start → rest → listener → wake → start is a cycle the
    compiler cannot size.
  - The listener replays the server's last status reply, kept in
    `.obsidian/sleep.json` once per run by the monitor without the player
    sample, so modded clients see their version and mods. It is tagged with the
    loader and versions and ignored after a software change.
  - `on_detached` keeps the game port's UPnP mapping when wake on join is on,
    and `map_upnp` skips a port that is already mapped.
  - A future hostname proxy should call `wake` for a sleeping server instead of
    opening its own listener.
- **World map renderer:** `RENDERER_VERSION` in
  `crates/obsidian-worldmap-service/src/job.rs` feeds the render's build hash.
  Bump it whenever render output changes, so existing renders are invalidated.
  - `obsidian-worldmap/src/render/pass.rs` reads each region once and yields
    its pack, tile, height map, cell mask and named banners. The job renders a
    pool-sized batch in parallel, nearest the viewer or the world spawn first,
    and publishes after every batch (tables, packs, `state.json`, `revision`),
    so the map fills in while it renders. Tables are written before any pack
    that names their ids. Chunks that are not `full` are skipped.
  - The manifest lists, per region, a base64 mask of 64-block cells
    (`tiles[].cells`), not every section, plus `waypoints` (every named
    banner) and `roofed` (Nether-like ceiling, so 3D starts on the ground).
    `heights/r.X.Z.bin` is 512×512 little-endian i16 with the top of the
    surface block and -32768 for a missing column; the ground start and the
    top-down click readout use it.
  - A section with no `SkyLight` array takes the bottom layer of the nearest
    lit section above it, as the game does. The browser keeps shade, sky and
    block light apart per corner and builds the final light in the shader
    (`light-shader.ts`: `uAmbient`, `uGamma`, `uSky`), so brightness and
    night change without re-meshing.
  - The status query polls every 2 s while a render runs or the map is empty.
  - Verify 3D in headless Chrome with the real GPU (`--headless=new
    --use-angle=vulkan --enable-gpu`). SwiftShader stalls the page for tens of
    seconds on a real scene and says nothing about real performance.
- **Server timezone:** `obsidian-instances/src/timezone.rs`. Every server is
  started with `-Duser.timezone=<panel zone>` before the user's own JVM
  arguments, so those can still override it, and with `TZ` on Unix (Java on
  Windows ignores `TZ`, and Windows programs read an IANA name as UTC).
  `set_timezone` is called at boot, from setup and from the settings save. A
  running server keeps its zone until it restarts.
- **Old Forge and versions that cannot be installed:**
  - Forge before Minecraft 1.6 has no installer.
    `obsidian-loaders/src/forge_legacy.rs` lays the `-server.zip` (to 1.2.5)
    or `-universal.zip` (1.3.2 to 1.5.2) over Mojang's server jar, leaving out
    the zip's `META-INF`, and puts the libraries FML would fetch from its dead
    host into `lib/`. FML checks their SHA-1, so the list is pinned; Maven
    Central serves some, Prism Launcher's mirror the rest. All run on Java 8.
  - Forge 1.6 to 1.7.2, and 1.7.10 before build 1217, crash on Java 8 while
    sorting tweakers. The install adds Forge's own `legacyjavafixer` to `mods/`.
  - Forge's Maven names carry suffixes (`1.7.10-10.13.4.1614-1.7.10`,
    `1.7.2-10.12.2.1161-mc172`). `published_build` resolves a build named
    without them, which is how packs and imports name it.
  - NeoForge for 1.20.1 is the Forge fork under `net/neoforged/forge` with
    Forge-style names (`NEOFORGE_FORK`).
  - `ServerLoader::unavailable` says why a listed version cannot be installed
    (Mojang has no server before 1.2.5, or does not know the id).
    `GET /loaders/{kind}/unavailable` feeds the version picker, which shows
    those versions disabled. `never_installable` is the part known without a
    lookup; creating a server and changing software call it, so tests never
    reach Mojang.
  - The Forge installer for 1.17.1 to 1.21.1 fails on hosts whose `libz` is
    zlib-ng (Arch, CachyOS, Fedora), because it checks compressed output.
    `zlib.rs` only explains it. To test on such a host, start the panel with
    `LD_LIBRARY_PATH` pointing at a folder with a standard `libz.so.1`.
- **Past logs and sharing:** `obsidian-instances/src/logbook/` (not `logs/`, which `.gitignore` swallows) lists `logs/*` and `crash-reports/*.txt` plus `hs_err_pid*.log`, and for servers before 1.7 the root `server.log` and `ForgeModLoader-*.log`. Those servers write `2013-07-01 12:00:00 [INFO] message`; the level reader and the roster know that header, and the roster takes their joins from `logged in with entity id` and `lost connection` only, because 1.6 prints `joined the game` as well. It reads `.gz` archives, and filters, searches and pages lines in one pass. Levels come from the header line, and stack trace lines inherit it. `crash.rs` holds the plain-language hint rules. `redact.rs` strips IPs, emails, secrets and user folders, and sharing to mclo.gs always runs it on the server. The upload route needs `confirmed: true`, so the UI shows the preview first. Add a redaction rule with a test in `redact.rs`. `instances-reattach` fails in worktrees whose path is long, because the runner socket path exceeds the 108-byte limit.
- **Activity log:** the `obsidian-activity` crate, `state.activity` in Actix.
  - Every mutating instance route records an entry after it succeeds:
    `state.activity.record(NewActivity::new(id, user.actor(), Action::…))`.
    The write runs in the background, so it never fails the action. Add one
    to any new mutating route.
  - `AuthUser::actor()` carries the source (panel or API token) and the
    client IP. SFTP changes arrive through `SftpLogin::record`, with a file
    write logged once when its handle closes. Scheduled steps are logged in
    `ScheduleExecutor`, and servers made by a background task (modpack,
    import) when the task finishes (`record_created_by_task`).
  - Reading needs `activity.read`. Migration 0025 granted it to existing
    moderator, admin and co-owner members. The panel-wide log is admin-only,
    under Settings, Activity.
  - Entries keep the server and user names, so they outlive deletion.
    `activity_retention_days` (`OBSIDIAN_ACTIVITY_RETENTION_DAYS`, default
    90) is pruned hourly.
- **Download verification:** every loader download goes through `http::download_verified` in `obsidian-loaders`, which hashes while streaming and moves the file into place only on a match, so a cached jar is always a verified one. Sources: Paper, Folia, Velocity and Waterfall (`checksums.sha256` in the Fill build), Purpur (`md5`), Quilt installer (`hashes.sha256` from its meta), Forge and NeoForge installers (Maven `.sha256`/`.sha1`/`.md5` sidecars), BuildTools.jar and BungeeCord.jar (GitHub release asset `digest`) and vanilla (piston-mc verifies the sha1). Temurin Java archives go through `fetch_verified` with the Adoptium sha256. Fabric's launcher jar is generated on request and publishes nothing, so it stays unverified. `ServerLoader::loader_builds` marks each build stable or not. Fabric meta flags only its newest loader as `stable`, so `is_stable_loader` also counts any release without a `-` suffix. An install with no build named takes the newest stable one and fails with `no_stable_build` when there is none, so an unstable build is only installed when someone names it. `GET /loaders/{kind}/builds/{mc}` exposes the flag and the UI blocks creating or changing software until a build is chosen.
- **Webhooks:** the `obsidian-webhooks` crate, `state.webhooks` in Actix,
  managed under the server's Settings tab with `settings.edit`.
  - Events come from the bus, not from new hooks: `EventTracker` (moved to
    `obsidian-common`, shared with the scheduler) turns status snapshots into
    started, stopped and crashed; `instance.{id}.backups` gives backups (a
    `cancelled: true` failure is skipped); `InstanceManager::console_lines`
    plus `obsidian_instances::player_change` give joins and leaves. A crash
    waits 3 s so `crash_hints` are filled in.
  - The address is sealed with `SecretBox` and only `url_hint` is returned.
    reqwest errors go through `without_url()`, because the URL holds the token.
  - Private addresses: a member who is not an administrator is refused on
    save (`guard::ensure_public` resolves the name), and every send by such a
    webhook goes through the `PublicOnly` resolver with no proxy, so a name
    re-pointed at the LAN later is still blocked. `allow_private` is set only
    when an administrator saved the address, and resets when anyone else
    changes it.
  - Each webhook has its own queue and a 30-a-minute limit (Discord's), and
    the test button shares that limit. History keeps the newest 100
    deliveries per webhook.
  - Templates are MiniJinja with a fuel limit, checked on save. Fuel counts
    instructions, not memory, so `render.rs` uses an empty environment with a
    short filter list, refuses `~`, `+`, `*`, `**` and every tag but `if`,
    `for` and `raw`, and caps the output. Add a value to `notice::Context`
    and to `WebhookEvent::variables` together.
- **API token limits:**
  - `obsidian-auth` `scope.rs` and `service/token_auth.rs`. A token limited by
    permission or server resolves to an `AuthUser` with `scope: Some` and
    `is_admin: false`, and `instance_permission` narrows by that scope.
  - `src-actix/auth/scope.rs` refuses a limited token on every route except
    `/api/v1/instances/{…}`, `/api/v1/schedules/{…}` and a few GET lists,
    so new routes are closed to it by default. Owner-only actions with no
    permission bit (delete, transfer, leaving a server) call
    `refuse_limited_token`.
  - IP limits are checked on every request (`Credential::ApiToken` carries the
    client IP) and at SFTP login. Any new path that turns a token into a user
    must go through `lookup_api_token`, or limits and address checks are lost.
- **Passkeys:** `obsidian-auth` `passkey.rs` and `service/passkeys.rs`
  (webauthn-rs), routes in `routes/auth/passkey.rs` and
  `routes/account/passkeys.rs`.
  - The relying party is built from the public URL on every request. Only an
    `https` URL on a domain name works, and its host is the RP id, so passkeys
    stop working when the domain changes. `/health` reports `passkey_origin`;
    the UI hides passkeys on plain HTTP and explains any other blocker.
  - Sign-in is usernameless: `users.passkey_handle` is the WebAuthn user handle,
    and registration forces `residentKey: required`. Pending prompts live only
    in moka caches on `AuthService` (5 min, single use).
  - A passkey sign-in replaces the password and every second factor, even
    `every_login`, and trusts the address. It does not satisfy the "required"
    enrolment, which still asks for an authenticator app.
  - `replace_password` removes passkeys together with API tokens and SSH keys.
  - Tests drive a software authenticator (`tests/passkeys.rs`, P-256 + CBOR);
    the browser side is `@simplewebauthn/browser`.
- **Data packs:** `obsidian-content/src/manager/datapacks/` works on the raw `<world>/datapacks` folder of any world folder with a `level.dat`.
  - Load order and enabled state live in `level.dat` (`Data.DataPacks.Enabled`/`Disabled`, `file/<name>` ids; the last enabled entry wins). `level.rs` rewrites it with fastnbt, copies the old file to `level.dat_old` and refuses a rewrite that does not round-trip. Built-in ids such as `vanilla` keep their slots.
  - Only the world the server loads is locked while it runs, because the server rewrites its `level.dat` on save. Without a `level.dat`, disabling falls back to the `.disabled` rename, which older versions of the panel used.
  - Only packs in the loaded world have `mods` rows (kind datapack), so updates and sources follow those. Other worlds are plain files. Zips need `pack.mcmeta` at the top, checked on every install path.
- **Single sign-on (OIDC):** `obsidian-auth` `oidc/` (config, `openidconnect`
  calls, a reqwest 0.13 adapter with redirects off) and `service/sso.rs` +
  `service/sso_accounts.rs`; routes in `routes/auth/sso.rs`,
  `routes/account/sso.rs` and `routes/sso_settings.rs`.
  - The provider lives sealed in the `auth.oidc` setting, or comes from
    `OBSIDIAN_OIDC_*`, which `AppState::new` pins with `pin_oidc` and makes
    read-only. Its text fields bypass figment (`OIDC_TEXT` in `config.rs`), like
    the S3 ones, because figment turns all-digit IDs into numbers.
  - The callback is `<public URL>/api/v1/auth/oidc/callback`, so SSO needs a
    public URL, and `start` first bounces the browser to the public host. A
    random binding cookie (`obsidian_sso`, path `/api/v1/auth/oidc`) must come
    back with the `state`, so a callback URL can't be replayed in another
    browser. The access log excludes the callback because its query holds the
    code. Pending flows and discovery documents are moka caches (10 min).
  - Accounts are keyed by `user_sso_identities (issuer, subject)`. Matching by
    verified email, username or provisioning `external_id` never picks an
    administrator; admins connect in Account. Automatic accounts get
    `password_hash = ''` (`has_password` false): their first password needs no
    current one and revokes nothing, and unlinking the last way in is refused.
  - Like a passkey, an SSO sign-in skips the panel's TOTP code, `every_login`
    included, but not the "required" enrolment. `replace_password` removes SSO
    links with passkeys and tokens.
  - `tests/sso.rs` runs a fake provider on actix-web (`tests/fake_idp`, ES256
    ID tokens, PKCE check, userinfo).
- **CurseForge server files:** packs such as FTB Evolution 2 list the server zip as an additional file. The main file's `alternateFileId` points at it, the files listing omits it, and `serverPackFileId` stays empty. `crates/obsidian-content/src/platforms/curseforge.rs` fetches each modpack's alternate and counts a matching server file as the server pack.
- **Server packs that need care:**
  - `modpack/official.rs` installs a Modrinth server file that is itself an `.mrpack` through `install_listed`, the same path as a client pack. On resume, `apply_overrides` reads `server_archive` for `InstallSource::ServerPack`.
  - A pack whose start script launches its own jar beside the loader's (GT New Horizons) is unpacked whole and runs through the `import.json` override: `obsidian-loaders/src/import/own_launcher.rs` and `modpack/launcher.rs`.
  - FTB's Default Server Properties mod swaps in its own `server.properties` at the first start, port included. `obsidian-instances/src/pack_defaults.rs` applies those defaults first and writes the mod's marker, so it stands down.
  - CurseForge packs name a project and a file, not a path. `pack_file_path` asks for the project's class only when the file is not a jar, because old Forge also loads mods from zips.
- **Unfinished modpack installs:** `crates/obsidian-content/src/modpack/unfinished/` tracks every modpack, server pack and builder install in `modpack_installs` from the moment its server exists (`create_tracked` creates both in one shielded step). The row holds the next step and the files still missing. Cancelling still deletes the server; any other failure, and a panel restart (`recover_installs`), leaves the row stopped for Resume or removal. The `running` flag is the lock: resume, manual uploads and `DELETE /instances/{id}` refuse while it is set. A builder install that stopped early cannot be resumed, because its draft is gone.
- **Proxies (Velocity, Waterfall, BungeeCord):**
  - `Loader::is_proxy()` gates everything game-only: no `server.properties`
    (the Properties PUT refuses), no RCON port, no tick probe, no
    `save-off`, no `--nogui`, and the Map, Worlds and Properties tabs are
    hidden. A proxy cannot switch to a game server's software or back.
  - A proxy's `mc_version` holds its own version (`3.4.0`, `b2119`). Java comes
    from `JavaManager::requirement_for(loader, version)`, which reads the
    Fill API's minimum Java for Velocity and Waterfall and assumes 21 for
    BungeeCord. Content search sends no game version for a proxy, Hangar
    version ids carry `@VELOCITY` or `@WATERFALL`, and Spiget keeps results
    from "Bungee - Proxy" (3), its subcategories (9 to 13) and "Universal" (21).
  - Readiness and stop come from `readiness::console_profile`, sent to the
    runner as `RunnerConfig::console`: Velocity is ready on `Done (` and stops
    with `shutdown`, Bungee forks on `Listening on /` and `end`. Folia and the
    other Bukkit servers never use the ping fallback.
  - Links live in `proxy_links` and the logic in
    `obsidian-instances/src/proxy/`. Configs are rewritten on every link change,
    port change and launch: `velocity.toml` with `toml_edit` (seeded from the
    jar's `default-velocity.toml`), Bungee `config.yml` and the backends'
    `spigot.yml` and `paper-global.yml` with `yaml-edit`, so comments survive.
    Linked servers are pinned to `online-mode=false` and
    `server-ip=127.0.0.1`. The old values are stored on the link and restored on
    unlink or proxy deletion.
  - Forwarding is the strongest mode every linked server reads: modern needs
    Velocity plus Paper, Purpur or Folia 1.13+, or Fabric/Quilt with
    FabricProxy-Lite in `mods/`; legacy needs a Spigot fork. Forge and NeoForge
    get none, because their forwarding mods are not configured.
- **Bedrock Dedicated Server and Geyser:**
  - `Loader::is_bedrock()` gates the native server: no Java, JVM or Minecraft
    arguments, RCON, tick probe, wake on join, world map, Worlds tab or
    content from the platforms (`store::java_instance` refuses installs). It
    cannot switch to Java software or back, and a proxy cannot link it.
  - `obsidian-loaders/src/bedrock.rs` reads the newest release from Mojang's
    download links API (Linux and Windows x86-64 only; `/loaders` hides it
    elsewhere) and unpacks the zip over the server folder, keeping
    `server.properties`, `allowlist.json`, `permissions.json` and `config/`.
    minecraft.net sends `Content-MD5`, which `http::transfer` verifies when no
    checksum is published. `launch.json` gains `program`, which the runner
    starts instead of Java, with `LD_LIBRARY_PATH` set to the folder on Linux.
  - The game port is held over TCP and UDP (`claim_new`, `claim_game`), and
    `server-portv6` gets its own UDP allocation (`bedrock-v6`). Both keys are
    rewritten before every launch, like the RCON keys of Java servers.
    `bedrock/properties.rs` edits values in place so the documenting comments
    survive.
  - Readiness is the `Server started.` line or a RakNet unconnected pong
    (`bedrock/raknet.rs`). Backups use `save hold`, `save query` until
    `Data saved. Files are now ready to be copied.`, and `save resume`; the
    files are copied whole, not truncated to the lengths `save query` lists.
  - Players are gamertags in `allowlist.json`. `permissions.json` keys
    operators by Xbox user id, taken from the allow list or from the
    `Player connected: name, xuid: …` lines the roster records, then the
    panel sends `allowlist reload` or `permission reload`. There are no bans.
  - Geyser on a Java server or proxy (`geyser.rs`, `GeyserFlavor`) gets a UDP
    extra port recorded in `geyser_bridges` and passed at launch as
    `-DgeyserUdpPort`, which Geyser applies over its config. A hand-made UDP
    extra port named Geyser is adopted. `ContentManager::setup_geyser`
    installs Geyser and Floodgate from Modrinth; plugin builds fall back to
    the newest one for the loader when none lists the game version. A linked
    server with Floodgate gets the proxy's `floodgate/key.pem` in
    `write_link_config` before every start.
- **Archives and large downloads:**
  - `obsidian_common::unpack` is the only extractor. `Unpacker` checks entry
    count, total size and free disk (keeping `disk::reserve` free), writes
    each entry beside its target and renames it in, and removes what it created
    when dropped unfinished. Pass a `ByteProgress` to make it report and stop on
    cancel; `obsidian-content`'s `archive::on_task` does that for creation tasks.
  - Content downloads that can be large go through `http::download_to`
    (streamed to a part file, checksummed, then renamed). `http::download` holds
    the whole body in memory, so keep it for icons and single jars.
  - File-manager extraction is the `file_extract` task. The editor's save route
    has its own JSON limit (`WRITE_TEXT_BODY_LIMIT`), because escaping can make a
    2 MiB file several times larger.
- **Frontend and browser tests:**
  - Unit tests are Vitest `src/**/*.test.ts` (`vitest.config.ts`, node environment). Keep them on pure modules.
  - Browser tests are Playwright in `e2e/`. `e2e/support/panel.ts` starts the debug binary on a free port with a temp data dir, `OBSIDIAN_EMBEDDED_UI=1` (debug builds otherwise proxy to Vite on 3000) and a `JAVA_HOME` whose `bin/java` is a shell script that answers the version probe, prints `Done (`, and replies to `list`, `save-all` and `stop`. Inherited `OBSIDIAN_*` vars are dropped.
  - `server.spec.ts` creates a server, which accepts the EULA, so it is skipped unless `MINECRAFT_EULA=true`. CI passes the repository variable. Never run it with that set unless Drew agrees.
  - The console is `getByRole("log", { name: "Server console" })`; toasts are also `role="log"`.
- **Per-server databases:** `crates/obsidian-databases` creates MySQL and MariaDB
  databases on hosts an administrator configures.
  - Host admin passwords and database passwords are sealed with `SecretBox`.
  - MySQL can't bind identifiers or `IDENTIFIED BY`, so the SQL is built only
    from generated parts: `s{instance}_{name}`, `u{instance}_{random}` and
    alphanumeric passwords.
  - `OBSIDIAN_DATABASE_HOST` is synced on every boot as the `managed` host,
    which is read-only in the UI.
  - Deleting a server drops its databases through
    `InstanceManager::set_delete_hook`. A failing host never blocks the
    deletion; administrators get a notification instead.
  - Backups run `mariadb-dump` or `mysqldump` (when on `PATH`) into
    `.obsidian/databases/<name>.sql` before the snapshot. Anyone with
    `files.read` can see those dumps.
  - Anyone with `files.write` can edit a dump, so "Load dump" runs the client
    as the database's own account with `--binary-mode` (no `\!`, `source` or
    `tee`) and `--local-infile=0`. Never import with the host admin account.
- **Worlds:** `crates/obsidian-worlds` owns the Worlds tab.
  - A world is a top-level folder with a `level.dat`. `name_nether` and `name_the_end` (Bukkit layout) belong to it and move, download and delete with it.
  - Every change holds `Operation::World` and can back up the whole server first. Folders are moved into `.obsidian-world-trash` before deletion and imports unpack into `.obsidian-world-import`, so a failure never leaves half a world under a real name. Scans skip `.obsidian-world-*`.
  - World names from a request must pass `scan::is_world` or `scan::is_plain`, because `level-name` and path parameters could otherwise reach another instance's folder.
  - Uploads use their own `world-uploads` sessions (`UploadMeta::world`), and `worlds/import` consumes them.
  - Any change of the loaded world calls `WorldMapService::forget_world`, which discards `obsidian-map/` before the next build, because region modification times cannot tell an old world's render from a new one.
- **Clones and templates:** `crates/obsidian-templates`.
  - A clone copies the folder with reflinks (`reflink-copy`). Templates are snapshots in their own chunk store,
    `<backups>/templates/`, which relocation carries along. Both leave out what `filter.rs` lists: `.obsidian/`, logs, crash
    reports, `obsidian-map/`, the worlds unless asked, and in templates the player lists.
  - The source holds `Operation::Copy`, which like a backup lets the server run; world saves pause only when worlds
    are copied. The new server holds `Operation::Restore` until its files are in place.
  - `InstanceManager::adopt_copied_files` drops the copied `rcon.password` (a clone owner with only `files.read`
    must not reach the source's RCON), rewrites the managed properties and moves web map ports that clash
    or sit outside the owner's port range (`move_map_port`). Map configs that cannot be
    edited here (BlueMap) keep their port, and the clash is returned as a note that the clone and create dialogs show.
  - Content rows travel as `PortableContent`, without staged or previous builds. Template metadata is in
    `server_templates`, and the save flushes the database at once because the files are already on disk.

- **Server isolation (Landlock):** `crates/obsidian-sandbox`, `obsidian-instances/src/sandbox.rs`, `src-actix/routes/isolation.rs`.
  - The runner starts `<panel exe> sandbox-exec --rw=… --ro=… --bind-tcp=… -- <java>` when `RunnerConfig::sandbox` is set (Linux only). `sandbox-exec` is dispatched in `lib.rs` before logging or a runtime start, so no thread escapes the ruleset, then it `exec`s; the PID the runner reports stays Java's.
  - The panel sets the spec in `InstanceManager::confine` when `sandbox_applies()` (Linux, `OBSIDIAN_SANDBOX` not `off`, Landlock ABI 2+). ABI 1 is treated as none, because it refuses every rename between folders; the ruleset asks for `Refer` as a soft requirement, so such a kernel gets no ruleset at all.
  - Rules: rw on the instance folder and `data/runners/<id>.tmp` (emptied at every start, `-Djava.io.tmpdir` and `TMPDIR`), rw `/dev/{null,zero,random,urandom,shm}`, ro on the Java home (the canonical `<home>/bin/java` when `<home>` has a `release`, `lib/modules` or `rt.jar` marker and holds neither server folder; otherwise only the executable, because `~/.local/bin/java` would open `~/.local`, the tray build's data dir), `/usr`, `/lib*`, `/bin`, `/etc`, `/proc`, `/sys`, `/nix/store`, plus the canonical targets of `/etc/resolv.conf` and a few other linked files. TCP bind is limited to the instance's `port_allocations` rows plus its game and RCON ports, and port 0 (any free port): Netty binds `[::1]:0` to learn whether IPv6 works, and when that is refused it gives an IPv4 socket the IPv6 wildcard, so Fabric, NeoForge and new Forge servers could not listen at all; `listen_ports` calls `maps()` and `stored_extra_ports()` first so a newly installed web map's port, or an extra port whose clash cleared, is recorded. A real Java 25 runtime was checked under `sandbox-exec` by hand: temp files, moves into the folder and the allowed port work, other writes and ports are refused, and the JVM prints no warning about `/tmp/hsperfdata`. Mods that listen on other TCP ports need an extra port.
  - Loader jars and libraries all live inside the instance folder (Forge `@libraries/…` args files included); installers, install scripts and BuildTools run in the panel, unconfined.
  - `RunnerInfo::sandboxed` tells the panel whether a runner confined its server. `RunnerVersion::isolation_pending` (and `restart_suggested`) is set for an unconfined runner while the panel isolates, which `RunnerNotice` shows. No protocol bump: old runners decode as unconfined.
  - `Support::current()` probes the ABI with a raw `landlock_create_ruleset` version call; this host (7.3) reports ABI 11, while landlock 0.4.8 knows up to V10. Tests: `obsidian-sandbox/tests/confinement.rs` and `obsidian-runner/tests/sandboxed.rs` use custom harnesses so the test binary can act as both `sandbox-exec` and the confined child.

- **Update checking:** `src-actix/updates/`, in every build. Only `install.rs` (`self_update`, `POST /updates/apply`, `restart_soon`) is behind the `updater` feature.
  - `Feed` (`feed.rs`) is one process-wide cache of the repository's GitHub releases: all pages of 100, no drafts or pre-releases, sorted by `semver`, bodies rendered with `obsidian_content::render::markdown`. A check sends the first page's `ETag`; routes use a list younger than 6 h, a failed check keeps the last good list, and GitHub is not asked again for 5 minutes.
  - `check.rs` checks 30 s after boot and every 6 h, and notifies admins once per version (`update_notified_version` setting). Hosted panels get no notification.
  - `GET /updates`, `/updates/releases` and `/updates/versions` take any signed-in user; only an administrator's `refresh=true` asks GitHub, at most once a minute. `method` is `managed` when hosted, else `docker`, `install` or `manual` by cargo feature.
  - The `update_check` setting (`OBSIDIAN_UPDATE_CHECK`, default on) stops every request to GitHub. Debug builds read `OBSIDIAN_DEV_RELEASES_URL` to point the feed at a fixture; release builds ignore it.
  - Frontend: `src/pages/changelog/`, the rail's `VersionLink` and `components/updates/InstallUpdate.tsx`. `showsUpdate` decides who sees "Update available". The version nav's scroll area is a child of the sticky `<nav>`, because OverlayScrollbars sets `position: relative` on the element it attaches to.
- **Language picker:** hidden for 1.0 by `LANGUAGE_PICKER_ENABLED` in `src/i18n/index.ts`. While it is off, the app runs English only: the other locales are bundled but not registered, and the language detector is not used, so a choice saved in `obsidian.language` survives for when it returns. Only about 10 of 203 components use `t()`, so translate every page before turning it on.
- **Hosting contract:** `crates/obsidian-hosting-api` holds the types the
  `obsidian-host` agent and hosted panels share. `docs/hosting-architecture.md`
  records the design.
  - Slugs: deserialising checks DNS syntax only; `parse_new` adds the reserved
    list and the `rustrict` filter. Use `parse_new` for every new or renamed
    name, so a growing list never breaks names already stored.
  - Account slugs are capped at 58, so `acct-{account}` stays one DNS label.
    The domain is capped at 130, so every server host fits in 253.
  - Account containers may run an older panel than the agent: new fields must
    be `#[serde(default)]`, and enums the panel reads keep a `#[serde(other)]
    Unknown`.
  - The agent runs on the host network and reaches containers by IP. Account
    containers share `obsidian-hosting` with inter-container traffic off.
- **Hosting edge (`crates/obsidian-router`):** the agent's 25565 router, the
  HTTPS proxy and the port-80 redirect. All three read one `Routes`
  (`arc-swap`), which the agent replaces whole with `Routes::store`.
  - `RouteTableBuilder::account` expands a `RouteSet` into full host names
    (slug and every alias) pointing at the container IP, plus the panel host at
    `CONTAINER_PANEL_PORT`. Lookups are exact on the lower-case name.
  - A connection reads the table once, when it picks its backend, so a swap
    never cuts a running game or WebSocket.
  - The Minecraft router replays every byte it read, Forge `\0FML…\0` markers
    included, after the PROXY v2 header (`ppp`). A mixed IPv4/IPv6 pair is
    written as IPv6 (mapped), because v2 has no mixed form.
  - The HTTPS edge is the first proxy, so it drops client `Forwarded`,
    `X-Forwarded-*` and `X-Real-IP` and sets its own, which the panel trusts
    only from `OBSIDIAN_TRUSTED_PROXIES`. HTTP/2 requests go to the panel as
    HTTP/1.1 with a `Host` header and joined `Cookie` headers. WebSockets use
    HTTP/1.1 upgrades only (no extended CONNECT), which browsers fall back to.
  - ALPN picks HTTP/1.1 or HTTP/2. Never switch to hyper-util's `auto`
    builder: its protocol sniff has no timeout, so a client that sends nothing
    after the TLS handshake would hold its slot forever.
  - Limits count per IPv4 address and per IPv6 /64, and an upgraded tunnel
    keeps its slot. `splice` gives the other direction 15 s after one side
    closes, so a vanished client cannot hold a slot.
  - TLS uses the aws-lc-rs provider explicitly (`crypto_provider`), because
    the workspace compiles ring too and the process default would panic.
- **Built-in HTTPS (ACME):** `src-actix/https/`.
  - `settings::resolve`, called from `Config::load`, keeps `config.acme` and
    `https_port` only when a domain is set and `hosted_domain` is not, and
    fills `public_url` with the HTTPS origin, so cookies, CSRF and passkeys
    follow it with no further code.
  - Actix puts `h2` and `http/1.1` in front of the `ServerConfig`'s ALPN list,
    so the config carries only `acme-tls/1`. The renewal loop starts after the
    TLS bind, because Let's Encrypt checks the challenge through it.
  - `ObservedCache` wraps rustls-acme's `DirCache` (`data/acme`, mode 0700) to
    read each certificate's validity for `/api/v1/settings/https`.
  - `redirect::plain_http` is always in the middleware stack and acts only
    while `Data<HttpsRedirect>` is registered. `GET /api/v1/health` stays on
    plain HTTP. `is_https` trusts `app_config().secure()`.
  - rustls is built with both the ring and aws-lc-rs providers in this tree,
    so `ServerConfig::builder()` and `ClientConfig::builder()` panic, since
    nothing installs a process default. Use `builder_with_provider` or
    rustls-acme's ready-made configs.
  - `https::tests` serves a stored self-signed certificate over TLS through a
    real Actix listener, with no network. Use it instead of live ACME runs.
- **Host agent (`crates/obsidian-host`):** the `obsidian-host` binary. The
  registry (`registry/`, its own SQLite and migrations) is the desired state;
  `Host::apply` makes Docker match it, so every billing call can be repeated.
  - Lock `slug:{name}` before `id:{n}` (`Host::lock`), never the other way.
  - A container's settings minus secrets are hashed into the
    `obsidian.host.fingerprint` label. Start-up reconcile uses
    `Recreate::Never`, so an agent update never restarts customers' servers.
  - A panel token is issued on every container create and only its SHA-256
    is stored. Admin bootstrap variables go only into the first create.
  - DNS deletes only records commented `managed by obsidian-host`. The record
    limit is `cloudflare.record_limit`, because the API does not report it.
    A pass with no host address refuses to run, so a failed address lookup
    cannot delete every account's records.
  - `Host::refresh_routes` holds a lock from the registry read to the table
    store; without it a slower rebuild could replace a newer table.
  - A delete that keeps the volume notes it on the name's hold, so a repeated
    delete with `remove_volume` still removes it.
  - The port pool must miss the panel's in-container ports (1421, 2022 and
    `RCON_PORTS`), because published ports keep their number inside.
  - instant-acme only speaks HTTPS by default, so `acme_tests.rs` passes a
    plain hyper-util client through `AcmeClient::with_http` to a wiremock CA
    that signs the CSR with rcgen.
  - Docker-daemon tests are `#[ignore]` and need `busybox:latest` locally.
  - The image is `packaging/host/Dockerfile`, with the placeholder
    `tiers.toml` baked in at `/etc/obsidian-host/`. `release.yml` publishes it
    as `ghcr.io/<owner>/obsidian-host` (`docker-host` jobs), and CI builds it
    and runs `check-config` with an environment-only config. A missing
    `host.toml` is fine, because figment skips absent files.
  - The crate stays at version 0.0.0: `stamp-version.sh` stamps only the panel.
  - The README env tables list the `OBSIDIAN_HOST_*` names by hand. figment
    reads every `HostConfig` field, so a new field needs no code for its
    variable, only a README row.

- **Hosted mode (panel side):** on when `OBSIDIAN_HOSTED_DOMAIN` and
  `OBSIDIAN_HOSTED_ACCOUNT` are both set. `src-actix/hosting.rs` reads the
  agent's variables raw (figment would turn an all-digit account or token into
  a number) and derives the public URL `https://{account}.{domain}`.
  - `InstanceManager::hosting()` is the switch. `refuse_when_hosted(what)`
    answers 403 for UPnP, the public URL, the backup folder, port ranges,
    service tokens, server suspension and agent-supplied SMTP. `UpnpManager::disabled()`
    never maps.
  - Every server has a unique `instances.slug`. `obsidian-db/src/slugs.rs`
    backfills NULL rows on every open, because SQL cannot slugify. A rename keeps
    the old slug in `instance_slug_aliases` for 7 days; it still blocks other
    servers and is pushed to the agent as an alias. New or renamed slugs go
    through `ServerSlug::parse_new`.
  - `hosting/routes.rs` pushes the whole `RouteSet` on create, rename, port or
    software change, deletion, proxy link changes and sleep changes (call
    `request_route_sync` from any new path that changes how a server is
    reached), plus every 5 minutes. Servers linked behind a proxy and Bedrock
    servers are left out.
  - Ports follow `ports/reach.rs`: Java game and map ports are reached by name,
    so any container port works except published ones; extra ports, Geyser and
    Bedrock game ports must be published ports of the right protocol.
  - PROXY protocol v2 is written before each launch for Paper/Purpur/Folia
    1.19+ (`proxies.proxy-protocol`) and Velocity (`haproxy-protocol`) unless
    the server is linked behind a proxy. `Live::proxy_protocol` makes the
    panel's own pings send the header, and the sleep listener accepts it only in
    hosted mode, since anyone could forge an address with it elsewhere.
  - Memory: `OBSIDIAN_MEMORY_LIMIT_MB` plus `users`/`instances.memory_limit_mb`
    (`limits.rs`). A single heap may not exceed any of them; running servers
    (on start) or running and auto-start servers (on settings change) may not
    add up past the panel or owner limit.
  - Disk: `obsidian_common::quota` scopes (panel `OBSIDIAN_DISK_QUOTA_GB`, per
    user, per server, backups included) are measured every 2 minutes by
    `hosting::spawn_quotas` and checked by `ensure_room`, `SpaceBudget`,
    `SpaceGuard`, the unpacker, uploads and SFTP writes. Call
    `crate::hosting::refresh()` after anything that changes which folders a
    limit covers.
- **Hosted mode (frontend):** `/health` carries `hosted` and `hosting`
  (`account_host`, `managed`, `published_ports`).
  - `src/components/hosting/visibility.ts` decides what to hide. Gate new
    UPnP, firewall, public URL, backup folder, port range, provisioning,
    suspension or data path UI on `useVisibility()`, never on `hosted` alone.
  - Never send a setting the backend refuses when hosted: the settings PUT
    answers 403 for any `public_url` (even unchanged) or `upnp_default: true`,
    so the forms leave those keys out.
  - Join addresses come from the backend (`InstanceView.join_address`,
    `route`). Show them with `JoinAddressChip` or `ServerAddress`, which copy
    through `CopyButton`'s render-prop children. `address.ts` mirrors the
    slug rules for instant feedback only; `SlugField` still asks
    `/instances/slug-check`, which also applies the reserved list and the
    profanity filter.
  - Java servers have no port field when hosted (`showsGamePort`), and the
    create body sends `port: null` and no `upnp_enabled`. Bedrock, Geyser and
    extra ports list the account's published ports instead.

---

# Obsidian — Project Specification

Obsidian is a self-hostable **Minecraft server panel**: a webserver with an open
API and a web UI for creating, running, and managing Minecraft server instances.
The name refers to obsidian, the block nether portals are built from, which is
why the brand colour is **purple**.

It is free to distribute. Drew also runs a small hosting company that sells VPSs
running Obsidian, so headless, env-var-driven provisioning matters as much as
the desktop experience.

This is a **rewrite**. The original panel's history is in this repo at the
`v1-final` tag. Study it for domain knowledge, but do **not** copy its
structure. The previous attempts were abandoned because of:

- 1–2k-line files (`backup_manager.rs`, `ServerFiles.tsx`, `filesystem_endpoint.rs`).
- A ~2.5k-line HeroUI v2-compat shim layered over HeroUI v3.
- SQL DDL duplicated across sqlite/mysql/postgres, with no migrations.
- Java downloads reimplemented instead of using `piston-mc`.
- Server-process logic duplicated in two places, plus a GNU `screen` dependency.
- Realtime split across SSE and a separate WebSocket.
- Coarse, global-only permission flags.

## 1. Product & Distribution

- **One binary, three ways to run it:**
  1. **Docker image**, configured entirely through `OBSIDIAN_*` env vars.
  2. **Standalone binary** for Windows, macOS, and Linux. It shows a system tray
     icon (`tray-icon`) that opens the panel in the default browser.
  3. **OS service**: Windows Service, launchd, or systemd via `service-manager`,
     installed with `obsidian service install`.
- **Hosting model:** one Obsidian panel per customer VPS. There is no
  multi-node / node-agent system. Everything the setup wizard asks for must also
  be settable through env vars, so VPS images provision headlessly.
- **Minecraft servers run raw** as native Java processes. Never run Minecraft
  inside Docker. Inside the Docker image, the servers are plain processes in the
  same container.
- **Open API:** REST under `/api/v1`, an OpenAPI 3.1 spec generated with
  `utoipa`, and docs served at `/api/docs` (Scalar). Personal API tokens are
  limited to the permissions of the user who created them, and can be narrowed
  further to some permissions, servers, IP ranges and an expiry date.
- **piston-mc** (Drew's crate) handles all Mojang downloads:
  - `manifest_v2::ManifestV2::fetch()` → `.version(id)` → `VersionManifest::download_server(..)` for vanilla jars.
  - `java::JavaManifest::fetch()` → per-platform `Runtimes` → `JavaRuntime::install(..)` for Java.
  - It does **not** cover mod loaders. Those live in `obsidian-loaders`.

## 2. Repository Layout

`src-actix/` is a **thin** binary: HTTP routes, middleware, the WebSocket hub,
the CLI entry point (`serve`, `runner`, `service`, `reset-password`), and the
tray. No business logic lives there.

Workspace crates in `crates/`:

| Crate                 | Responsibility                                                                                                                     |
|-----------------------|------------------------------------------------------------------------------------------------------------------------------------|
| `obsidian-common`     | Shared types: data paths, `Loader` enum, `EventBus`, `TaskRegistry`, common errors                                                 |
| `obsidian-db`         | sqlx SQLite pool, `sqlx::migrate!` migrations, in-memory DB + flusher, repositories                                                |
| `obsidian-auth`       | Users, argon2id, sessions, TOTP (`totp-rs`), trusted IPs, invites, password reset, the permission model                            |
| `obsidian-java`       | Java runtimes via piston-mc, plus detection of Java already installed on the system                                                |
| `obsidian-loaders`    | One `ServerLoader` trait. Implementations: Vanilla (piston-mc), Fabric, Quilt, Forge, NeoForge, Paper/Folia/Velocity/Waterfall (PaperMC Fill), Purpur, BungeeCord, Bedrock Dedicated Server, Spigot/CraftBukkit (BuildTools), Custom Jar |
| `obsidian-content`    | One `ContentPlatform` trait. Implementations: Modrinth, CurseForge, Hangar, Spiget. Covers mods, plugins, and modpacks             |
| `obsidian-runner`     | The detached per-instance supervisor process (§5)                                                                                  |
| `obsidian-instances`  | Instance lifecycle, config, `server.properties`, runner IPC client, event bus                                                      |
| `obsidian-backups`    | Content-addressed incremental backup store (§7)                                                                                    |
| `obsidian-scheduler`  | User-friendly schedules and event triggers (§8)                                                                                    |
| `obsidian-net`        | UPnP port forwarding (`igd-next`)                                                                                                  |
| `obsidian-rcon`       | Minecraft RCON client and reconnecting link, shared by the world map and the tick probe                                            |
| `obsidian-sftp`       | Embedded SFTP server (`russh` + `russh-sftp`)                                                                                      |
| `obsidian-migration`  | Server software migration: compatibility scan, guarded upgrade with optional backup, rollback                                      |
| `obsidian-activity`   | Per-server activity log: who did what and when, filters, age-based pruning                                                       |
| `obsidian-worlds`     | World management: list, upload, download, reset with a seed, create, switch and delete worlds, each with an optional backup first |
| `obsidian-metrics`    | Performance history on disk (`metrics.db`) with downsampled tiers, and the Prometheus/OpenMetrics text for `/api/v1/metrics`       |
| `obsidian-webhooks`   | Discord, Slack, Teams, Mattermost and JSON webhooks for server, backup and player events, with templates and delivery history      |
| `obsidian-templates`  | Server clones with or without worlds, and templates any user can be given to create servers from                         |
| `obsidian-hosting-api`| Contract between the `obsidian-host` agent and hosted panels: slugs, host names, routes, tiers, API paths, env names              |
| `obsidian-router`     | The host agent's edge: Minecraft hostname router (25565, PROXY v2), HTTPS reverse proxy with WebSockets, port-80 redirect    |
| `obsidian-sandbox`    | Landlock isolation for servers: the `sandbox-exec` CLI, the rules a server gets, and what the running kernel supports        |
| `obsidian-host`       | The host agent binary: account registry, Docker containers (bollard), Cloudflare DNS, ACME wildcard certificate, billing and panel APIs, the edge   |

Other folders in the monorepo are not part of the panel build:

- `installer/`: the Qt online installer (C++, CMake).
- `website/`: the product website (its own Vite app and `package.json`).
- `legacy/backups/`, `legacy/scheduler/`: the first `obsidian-backups` and
  `obsidian-scheduler` crates, as published on crates.io. The workspace crates
  of the same names replace them. Cargo, Docker, Vite, Tailwind and the
  line-count check all exclude `legacy/`, which is kept read-only.

The frontend lives in `src/` (Vite root at the repo root) and builds into
`target/wwwroot`. Actix embeds it with `include_dir`. In debug builds,
`vite-actix` proxies to the Vite dev server.

**Hard rules:**

- No source file may exceed **750 lines**. Split modules before they grow past
  that.
- One SQL dialect: SQLite only.
- No duplicate implementations. Java always comes through piston-mc, every
  loader implements `ServerLoader`, and every content source implements
  `ContentPlatform`.
- One realtime channel (§9).
- Use HeroUI v3 directly. Never write a v2-compat shim.

## 3. Database (SQLite + sqlx)

### Storage model

- **No WAL journaling.** The live database is **in-memory**, opened through a
  shared in-process memdb URI (`file:/obsidian?vfs=memdb`) so every pooled
  connection sees the same data.
- **On boot:** if `data/obsidian.db` exists, load it into memory with the
  SQLite backup API (`libsqlite3-sys`, via the connection's raw handle). Then
  run migrations.
- **Persistence:** a **single writer task** dumps the database every **30
  seconds**, but only when a dirty flag is set. It runs
  `VACUUM INTO 'obsidian.db.tmp'`, fsyncs, then atomically renames the file to
  `obsidian.db`.
- The writer also flushes on graceful shutdown and on SIGTERM/Ctrl-C, so
  `docker stop` is safe.
- **Known risk:** a hard crash or power loss loses up to 30 s of writes. Keep
  anything that must not be lost (for example backup snapshot manifests) on
  disk in its own store; the DB only indexes it.
- Migrations live in `crates/obsidian-db/migrations/*.sql` and are applied on
  boot.

### Tables

- **Instances**
  - `instances`: owner_id, name, loader, mc_version, loader_version,
    java_runtime_id, jvm_args, memory_min/max, port, upnp_enabled, auto_start,
    icon path, directory, created_at, updated_at.
  - `instance_members`: instance_id, user_id, role, permission overrides
    (bitset). This drives sharing.
- **Installed Minecraft versions**
  - `minecraft_versions`: loader, mc_version, loader_version, jar/cache path,
    installed_at.
- **Java versions**
  - `java_runtimes`: source (`piston` | `system`), component (e.g.
    `java-runtime-delta`), version, path, arch, installed_at.
- **Mods and plugins**
  - `mods`: Drew's schema, extended so plugins can share the table:

```sql
CREATE TABLE IF NOT EXISTS mods
(
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    filename    TEXT    NOT NULL,
    project_id  TEXT    DEFAULT NULL, -- CurseForge project id or Modrinth slug; NULL for manual uploads
    version_id  TEXT    DEFAULT NULL, -- NULL for manual uploads
    icon        BLOB    DEFAULT NULL, -- PNG icon extracted from the jar or fetched from the platform
    platform    INTEGER DEFAULT NULL, -- 0 = CurseForge, 1 = Modrinth, 2 = Hangar, 3 = Spiget, NULL = manual upload
    kind        INTEGER NOT NULL DEFAULT 0, -- 0 = mod, 1 = plugin
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_mods_instance ON mods (instance_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_mods_instance_file ON mods (instance_id, filename);
```

- **Users and auth**
  - `users`: username, email, password_hash (argon2id), is_admin,
    instance_limit, totp_secret (encrypted at rest), totp_enabled, created_at.
  - `user_recovery_codes`: hashed TOTP recovery codes.
  - `user_trusted_ips`: user_id, ip, first_seen, last_seen, user_agent. This
    backs the "authorized IPs" system.
  - `sessions`, `api_tokens` (hashed), `invites` (hashed token, expiry,
    created_by).
  - `password_resets`: hashed token, expiry, used_at.
  - `email_verification_codes`: codes for new-IP verification when SMTP is set.
  - `security_events`: logins, new IPs, MFA changes.
- **Other**
  - `backup_snapshots`, `backup_policies`, `schedules`, `schedule_runs`,
    `notifications`, `settings` (key/value).

## 4. Authentication & Users

- **Account creation:** the setup wizard creates the first admin. After that,
  accounts come only from **one-time invite links** or are created by an admin.
  There is no open signup.
- **Global roles:** `Admin` and `User`. Admins set a per-user limit on how many
  instances that user may create.
- **Passwords:** argon2id. Sessions are an HttpOnly, Secure, SameSite=Lax
  cookie, with CSRF protection on mutating requests.
- **MFA:** TOTP (authenticator apps) plus single-use recovery codes.
- **Authorized IPs (new-IP verification):** when a login comes from an IP not
  in `user_trusted_ips`:
  1. If TOTP is enabled, require the TOTP code.
  2. Else, if SMTP is configured, require an emailed 6-digit code.
  3. Else, **allow the login and notify**: record the IP and send an in-panel
     security notification to the user and to admins.

  On success the IP is remembered as trusted. Users can view and revoke their
  trusted IPs.
- **Password reset:** an emailed reset link. It is enabled only when SMTP is
  configured, either in the setup wizard (self-hosted) or through
  `OBSIDIAN_SMTP_*` env vars (VPS). For lockout recovery there is a CLI command:
  `obsidian reset-password <username>`.
- **Instance sharing:** instances have an owner. Owners share them with other
  users through **preset roles that expand to granular permissions**, which the
  owner can then tweak per member.
  - Roles: `Viewer`, `Operator`, `Moderator`, `Admin`, `Co-owner`.
  - Permissions (`group.action`):
    - `console.read`, `console.send`
    - `power.start`, `power.stop`, `power.restart`, `power.kill`
    - `files.read`, `files.write`, `files.delete`, `files.sftp`
    - `content.install`, `content.remove`
    - `backups.create`, `backups.restore`, `backups.download`, `backups.delete`
    - `schedules.manage`, `players.manage`, `settings.edit`, `members.manage`
  - Permissions are stored as a bitset. The role is kept only for display.
  - Every endpoint, WebSocket topic, and SFTP operation is checked against these
    permissions.

## 5. Instance Process Model (detach + reattach)

Minecraft servers must **keep running when the panel restarts or updates**.
GNU `screen` is not allowed.

- The panel spawns `obsidian runner --instance <id>`, the same binary in
  supervisor mode, as a **detached** process: `setsid` on Unix,
  `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP` on Windows.
- The runner:
  - Launches Java and owns the server's stdin/stdout.
  - Keeps a ring buffer of recent console output.
  - Writes a pidfile.
  - Serves a local IPC endpoint (Unix domain socket / Windows named pipe, via
    the `interprocess` crate) for console streaming, commands, and status.
- On boot, the panel scans pidfiles and IPC endpoints and **reattaches** to
  every live runner. A stale pidfile marks the instance as crashed.
- Graceful stop sends `stop`, waits for a configurable timeout, then kills.
- Instances with `auto_start` are started when the panel boots and no runner is
  alive for them, for example after a host reboot.
- Stats come from:
  - `sysinfo` on the Java PID: CPU, RAM.
  - Server List Ping: players, MOTD.
  - Log parsing: TPS (where the loader reports it), crash detection.

## 6. Instances & Content

- **Instance creation wizard:** server type → Minecraft version → loader
  version → Java. Java is picked automatically from the version manifest's
  `java_version` and can be overridden.
  - Alternatively, **search CurseForge or Modrinth for a modpack** and create
    the instance from it, auto-selecting the right loader.
- **Supported server types:** Vanilla, Fabric, Quilt, Forge, NeoForge, Paper,
  Purpur, Folia, Spigot, CraftBukkit, and Custom Jar, plus the proxies Velocity,
  Waterfall and BungeeCord. A proxy is linked to game servers on the same panel
  from its Network tab, which sets up player-info forwarding on both sides.
  Bedrock Dedicated Server runs natively on Linux and Windows x86-64, and Java
  servers and proxies can let Bedrock players in through a guided Geyser and
  Floodgate setup.
- **Spigot/CraftBukkit** are compiled with **BuildTools** using a piston-mc Java
  runtime. The resulting jar is cached for reuse, and progress is streamed as a
  task. Never download Spigot/CraftBukkit from third-party mirrors.
- **Content sources:**
  - Mods: Modrinth, CurseForge.
  - Plugins: Modrinth, Hangar (PaperMC), CurseForge (Bukkit), Spiget
    (SpigotMC). Premium or external-download Spiget resources are shown as
    unavailable for automatic install.
- **Project pages:** every Discover result opens a platform page with the
  rendered README, gallery, changelog and versions. Modrinth and CurseForge
  provide the full page; Hangar and Spiget show what their APIs return.
  **Quick add** installs the newest build that fits the target instance with
  its required dependencies. Descriptions and changelogs are sanitized on the
  server before they reach the browser.
- **CurseForge API key:** injected at **build time** through an env var for
  official builds. Never commit the key to the repo. Source builds without a key
  must disable CurseForge features cleanly.
- **Mod icons:** extracted from the jar (`fabric.mod.json`,
  `quilt.mod.json`, `META-INF/mods.toml`, `neoforge.mods.toml`, `plugin.yml`,
  `paper-plugin.yml`) or fetched from the platform, then stored as a PNG BLOB.
- **Instance pages:**
  - **Console** (primary): live output with ANSI colours, command input with
    history and autocomplete.
  - **Content**: one tab with two sections. *Mods & plugins* lists installed
    content with updates, enable/disable and removal, and browses and installs.
    *Files* is a complete file browser with a Monaco editor, chunked and
    resumable uploads of any size, multi-select, zip/unzip, rename, move, and
    delete. The `files` tab redirects to `content?section=files`.
  - **Worlds**: upload, download, reset with a seed, create, switch and delete
    worlds, each with an optional backup first.
  - **Clone** and **Save as template** beside the power controls, for anyone with
    `files.read`. A clone is a new server of the caller's, with or without the
    worlds. Templates are private or shared with every user, and the New server
    page creates servers from them.
  - **Backups**, **Schedules**.
  - **Players**: ops, whitelist, bans.
  - **Properties**: a `server.properties` form editor with descriptions.
  - **Settings**: Java, memory, JVM args, port, UPnP, members/sharing.
- **Server icon:** the user uploads an image of **any size**. An in-browser
  crop/edit tool (`react-easy-crop`) produces a square crop. The backend
  resizes it to **64×64** with the `image` crate (Lanczos3) and writes
  `server-icon.png` into the instance directory.
- **UPnP:** a per-instance toggle that fully port-forwards the server port
  through `igd-next`. It renews the lease while the server runs, removes the
  mapping on stop, and shows mapping status and the external IP in the UI.
- **SFTP:** a built-in SFTP server. Users authenticate with their panel
  credentials or an API token. Each accessible instance appears as a top-level
  folder. Access requires `files.sftp`, and reads and writes are gated by
  `files.*`.

## 7. Backups (full incremental, content-addressed)

- **Storage:** restic-style.
  - Files are split into chunks with **FastCDC**, hashed with **BLAKE3**,
    compressed with **zstd**, and stored once in a per-instance chunk store.
  - Each backup is a snapshot manifest (a tree of files to chunk hashes). Every
    backup is incremental, and every snapshot can be restored on its own.
- **Consistency:** while the server is running, send `save-off` and
  `save-all flush` before reading files, and `save-on` afterwards.
- **Retention:** tiered (keep N hourly / daily / weekly / monthly). Pruning is
  mark-and-sweep garbage collection of unreferenced chunks.
- **Restore options:**
  - Full instance.
  - A single file or folder.
  - Download a snapshot as a zip.
- **Other:**
  - `.gitignore`-style exclude patterns.
  - The UI shows snapshot sizes, total store size, and the dedup ratio.
  - Backups are triggered from the scheduler (§8) or manually.

## 8. Scheduler (user friendly, **not** cron)

- Schedules are stored as structured JSON, never as cron strings. Supported
  kinds:
  - Every N minutes or hours.
  - Daily at a time.
  - Weekly on chosen weekdays at a time.
  - Monthly on a day.
  - One-off at a date/time.
  - Event triggers: on start, on stop, on crash, server empty for N minutes,
    player joined.
- Times are timezone-aware (`chrono-tz`), using the panel's configured timezone.
- **Actions** are a chainable list of steps, with optional delays and a
  "only if running" condition:
  - Backup.
  - Restart with in-game countdown broadcasts (e.g. 5m / 1m / 10s).
  - Send a command.
  - Start, stop.
  - Update content.
- **UI:**
  - A plain-English preview, e.g. "Every Mon & Wed at 4:00 AM".
  - The next few run times.
  - Run history with results.

## 9. API & Realtime

- REST lives under `/api/v1`. Every route is annotated for `utoipa`.
- There is exactly **one** WebSocket, `/api/v1/ws`, multiplexed by topic:
  - `instance.{id}.console`, `instance.{id}.status`, `instance.{id}.stats`.
  - `tasks`, `notifications`, `backups`.
- Subscriptions are permission-checked per topic. Do not add SSE endpoints.
- Long-running operations are tracked as **tasks** with progress published on
  `tasks`. These include downloads, Java installs, loader installs, BuildTools
  runs, modpack installs, and backups/restores.

## 10. Configuration

- Precedence: built-in defaults → `config.toml` in the data dir → `OBSIDIAN_*`
  env vars.
- Dev runs: `.cargo/config.toml` sets `OBSIDIAN_DATA_DIR` (via `[env]`, relative to the workspace root) to
  `target/dev-env`, so `cargo run` and `just dev` never touch an installed panel's data. An exported
  `OBSIDIAN_DATA_DIR` still wins.
- Env vars cover:
  - Port and bind address.
  - Data dir.
  - Public URL.
  - `OBSIDIAN_SMTP_*` (host, port, user, password, from, TLS).
  - Admin bootstrap, for headless VPS provisioning.
  - The CurseForge key, build time only.
- **First-run setup wizard** (styled like the login page):
  1. Create the admin account.
  2. Optional SMTP settings. These unlock password resets and emailed
     verification codes.
  3. Defaults: data paths, default Java, timezone.
  4. Default UPnP behaviour.

## 11. Design System — "Obsidian"

Obsidian uses the **Lodestone launcher's design language**
(https://lodestonelauncher.com, `Drew-Chase/lodestone-minecraft-launcher`). The
one change is that the **primary colour is nether-portal purple instead of
green**.

The source of truth is Lodestone's reference bundle,
`res/reference-images/Lodestone Launcher (standalone).html`, together with the
PNG mockups in the same folder:

- `01-login.png`
- `02-library.png`
- `04-instance.png`
- `instance-*.png`
- `settings-*.png`

Port those designs to HeroUI v3 tokens and Tailwind v4 in `src/css/index.css`.

### Tokens

- **Theme:** dark only.
- **Surfaces** (Lodestone's own plum "Obsidian" surface set):
  - `--bg-0: #0A0609` (canvas)
  - `--bg-1: #110B12` (rail/titlebar)
  - `--bg-2: #190F18` (panels)
  - `--bg-3: #231623` (inputs/menus)
  - `--bg-4: #2F1E30` (hover/popovers)
  - `--line: rgba(255,255,255,.07)`
  - `--line-strong: rgba(255,255,255,.12)`
- **Ink:** white at 100 / 92 / 68 / 45 / 28 % (`--ink-0` … `--ink-4`).
- **Accent (portal purple):**
  - `--accent: #B24BFF`
  - `--accent-dim: #8A2BE2`
  - `--accent-deep: #3B0A66`
  - `--accent-glow: rgba(178,75,255,.35)`
  - `--accent-tint`: accent at 12 %
  - Text on accent: `#1A0629`
- **Secondary glow:** ember orange `#FF6B3A` (nether lava). It takes the role
  Lodestone's violet had as the second aurora colour.
- **Status colours:** green `#4ADE80` for success, running and online (this is
  the `--success` token), amber `#FFB545`, red `#FF5A7A`. Cyan is not a status
  colour; informational chips use the secondary tone.
- **HeroUI mapping:** wire these into the HeroUI v3 variables (`--accent`,
  `--accent-foreground`, `--background`, `--surface`, etc.) as un-layered
  `:root` overrides.
- **Typography:**
  - **Inter** for body and UI text.
  - **JetBrains Mono** for uppercase eyebrows, versions, chips, paths, and
    status lines.
  - A bold **serif display** face for login and hero headlines, matching the
    Lodestone mockup.
- **Radii:** 8 / 12 / 18 / 24 px. Buttons and inputs are 12, panels 18, the
  login card 20.
- **Icons:** Lucide, via Iconify `lucide:*`.

### Motifs

- Glass cards: a `bg-2` → `bg-1` gradient, a 1px hairline border, a deep
  shadow, and a soft accent glow in one corner.
- Buttons are flat: primary is solid accent with `--accent-hover` on hover
  and a slight press scale; ghost is transparent with a hairline border. No
  gradients, inset highlights, lifts, or glow shadows.
- Uppercase mono chips with pulse dots, e.g. `● RUNNING`, `FABRIC 0.16.9`,
  `MC 1.21.4`, `87 MODS`.
- Procedural pixel-art landscape banners for instances.
- A faint 64px grid with a radial mask on hero areas.
- Animations: `pulse-ring`, `shimmer` (progress), `aurora-float`,
  `tick-in`, `blink-cursor`. Respect `prefers-reduced-motion`.
- Scrollbars are custom and identical in every browser, drawn by
  OverlayScrollbars (never native `::-webkit-scrollbar` or `scrollbar-color`):
  - A 4px thumb on a transparent 14px track, slightly brighter than the
    background.
  - It animates to 6px and brightens over 0.15s **only while the pointer is
    over the track**. Hovering the content does nothing.
  - Keep at least 5px between the thumb and content. The scrollbar overlays
    content, so a scroll area flush against its edge needs right padding
    (`pr-4`).
- Smooth wheel scrolling uses Lenis on the main scroller and the Discover lists.

### Login (Drew's favourite — replicate Lodestone's, in purple)

- **Background:** a full-bleed blurred scene with:
  - A purple aurora blob top-left (600px, `blur(80px)`, opacity .55).
  - An ember-orange blob bottom-right (500px), both on an 18s `aurora-float`
    loop with the second blob delayed by -9s.
  - Drifting purple "portal particle" specks.
  - A 3px dot-dust overlay (`mix-blend-mode: overlay`).
  - A vignette.
- **Top-left:** a language picker chip.
- **Centre card:** glass, 20px radius, with an accent glow in the top-right
  corner. Contents:
  - The Obsidian logo tile with a purple halo, next to the "Obsidian" wordmark
    over the mono line `SERVER PANEL · v{version}`.
  - The headline "Welcome back, **{word}**", with the last word in accent
    purple, then a muted subtitle.
  - Username and password fields, then a full-width primary "Sign in" button.
  - TOTP and verification-code steps that swap in inside the same card.
  - A "Forgot password?" link, shown only when SMTP is configured.
  - Footer: "Not affiliated with Mojang or Microsoft".
- **Bottom status bar** (mono):
  - Left: `● PANEL ONLINE · {n} INSTANCES RUNNING`, with a pulsing ring.
  - Right: version/build.

### App shell

- A 68px icon rail. From top to bottom:
  - Logo tile.
  - Dashboard, Instances, Discover (modpacks/mods/plugins), Tasks/Downloads.
  - Users (admin only).
  - Settings.
  - Account avatar.

  The active item has an accent-tint fill and an accent icon.
- **Page header:** title and muted subtitle on the left; a 240px search field,
  ghost icon buttons, and a primary CTA on the right.
- **Instance page:** modelled on Lodestone's `04-instance.png`:
  - Banner art with back and actions buttons.
  - The server icon.
  - Status, loader, version, and mod-count chips.
  - The large instance name and a mono line `path · size · last backup`.
  - Start / Stop / Restart controls.
  - Underline tabs: Console, Content, Files, Backups, Schedules, Players,
    Properties, Settings.

### Frontend organisation

- `src/pages/<area>/…` holds pages, and `src/components/{ui,layout,instance,files,…}`
  holds components.
- Server state goes through **TanStack Query**. A single `WebSocketProvider`
  handles subscriptions. No god-providers.
- Use HeroUI v3 compound components and `onPress` directly.

## 12. Competitive Landscape (research notes)

- **Panels studied:** Pterodactyl/Pelican, Crafty Controller, MCSManager, AMP,
  PufferPanel, Multicraft, and the hosts Aternos, Exaroton, Apex, Shockbyte,
  BisectHosting, PebbleHost.
- **Table stakes:** console, file manager, power controls, resource graphs,
  backups, schedules, subusers, version switching, `server.properties` editor,
  TOTP, SFTP, an API.
- **Where Obsidian should beat them:**
  - Modpack installs that reliably work, with clear errors.
  - Deduplicated incremental backups with single-file restore.
  - A human-friendly scheduler.
  - Crash-log hints, e.g. "mod X requires Y".
  - Preset sharing roles.
  - A one-binary install that idles light. Pterodactyl needs 10–15 setup steps
    and 1.5–2 GB RAM.
- **Post-v1 ideas:**
  - Auto-start on player join (a lightweight lobby listener).
  - Auto-stop when the server is empty.
  - A Discord bot.
  - S3 / cloud backup targets.
  - mclo.gs-style log sharing.
  - A provisioning/billing API for the hosting company.

## 13. Milestones

1. **Foundation:** workspace crates, `obsidian-db` (memdb + 30s flusher +
   migrations), config, logging, the WebSocket hub, design tokens, the app
   shell.
2. **Auth:** setup wizard, login page, sessions, TOTP, trusted IPs, invites,
   SMTP, password reset, CLI reset.
3. **Runtime:** `obsidian-java`, `obsidian-loaders`, `obsidian-runner`,
   instance CRUD, console, power controls, stats.
4. **Files:** file browser, chunked uploads, SFTP, server icon cropper.
5. **Content:** mods/plugins/modpacks from Modrinth, CurseForge, Hangar, Spiget.
6. **Backups + Scheduler.**
7. **Sharing & ops:** roles/permissions UI, UPnP, OpenAPI docs, packaging
   (Docker image, tray binary, service installers).

## 14. CI, Releases & Updates (GitHub Actions)

- **`.github/workflows/ci.yml`** (push / PR): `cargo clippy --workspace -- -D warnings`,
  `cargo test --workspace`, `pnpm tsc --noEmit`, and the frontend build, on
  Linux, Windows, and macOS. It also runs `cargo audit` and `pnpm audit`, the
  Vitest unit tests (`pnpm test`), the 750-line limit (`just lines`), and the
  Playwright browser tests (`pnpm run test:e2e`) on Linux.
  Exceptions live in `.cargo/audit.toml`, each with its reason.
- **`.github/workflows/release.yml`** (on `v*` tags) builds and publishes:
  - **Windows:** x86_64 `.msi` installer (`cargo-wix`).
  - **macOS:** universal or per-arch `.dmg` (`cargo-bundle` + `hdiutil`).
  - **Linux:** x86_64 and aarch64 `.tar.gz` binaries plus an `install.sh`
    installer script (downloads the latest release, installs the binary and an
    optional systemd unit).
  - **Docker:** multi-arch (amd64/arm64) image pushed to
    `ghcr.io/<owner>/obsidian-server-panel` tagged with the version and
    `latest`.
  - Nothing is published until `ci.yml` and `packaging/smoke-test.mjs` pass on
    every platform. The smoke test finishes setup and runs a vanilla server, and
    in the Docker image it also builds Spigot. It needs the repository variable
    `MINECRAFT_EULA` set to `true`.
  - A **GitHub Release** for the tag with every artifact and checksums
    attached.
- **Update checking:** every build, Docker included, reads the repository's
  GitHub releases and shows them on the `/changelog` page. Administrators see
  "Update available" on the version number in the rail and get one
  notification per new version.
- **Automatic updates:** desktop/standalone builds (Windows, macOS, Linux)
  can update in place with the `self_update` crate (the `updater` feature).
  Because servers run under detached runners (§5), updating the panel never
  stops running Minecraft servers. **Docker builds never self-update**; they
  check for releases like every build, show the `docker compose` commands,
  and are updated by pulling a new image.
