# Security policy

## Reporting a vulnerability

Please do not open a public issue for a security problem. Report it privately
through GitHub: open the
[Security tab](https://github.com/Drew-Chase/obsidian-server-panel/security/advisories/new)
of the repository and choose **Report a vulnerability**.

Include the version (`obsidian --version`), how you run the panel (Docker,
service or desktop), and the steps to reproduce the problem. A proof of concept
helps, but is not required.

You can expect an acknowledgement within a few days. Fixes ship in a new
release, and the advisory is published once users have had time to update. If
you want to be credited, say so in the report.

Never include real passwords, `secret.key` or a copy of your database in a
report.

## Supported versions

Only the latest release receives security fixes. Obsidian is updated by
installing the newest release, or by pulling the newest Docker image, so older
versions are not patched.

| Version        | Supported |
|----------------|-----------|
| Latest release | Yes       |
| Older releases | No        |

## Hardening your panel

- Serve the panel over HTTPS. See
  [Running behind a reverse proxy](README.md#running-behind-a-reverse-proxy) and
  [HTTPS](README.md#https).
- Open only the ports you need. See [Ports](README.md#ports). Never expose the
  RCON range `25600-25699`.
- Turn on two-factor login for every admin account.
- Keep `secret.key` and the data directory readable only by the account that
  runs the panel.

## Trust model

- **The panel's OS account.** The panel runs as one account (`obsidian` for the
  service and the Docker image). The database, `secret.key`, backups and every
  server's folder belong to it. Anyone who can act as that account outside the
  panel can do everything the panel can.
- **Administrators** are fully trusted. They choose server software, JVM
  arguments and install scripts, and can read every server's files.
- **Other users** are trusted with what their server permissions grant.
  Uploaded jars, JVM arguments and Minecraft arguments are code they choose, so
  `files.write` or `settings.edit` on a server lets a user run their own code
  as that server.
- **Minecraft servers, mods and plugins** are untrusted third-party code. On
  Linux each server is confined with Landlock before Java starts (see below).
- **Hosted accounts** each get their own panel container, so the container
  separates accounts, and Landlock separates the servers of one account.

### Server isolation

The runner starts every server through `obsidian sandbox-exec`, which applies
Landlock to itself and then runs Java. The server and every process it starts
keep these rules and cannot gain privileges:

- It writes only to its own folder, its own temporary folder
  (`data/runners/<id>.tmp`, passed as `-Djava.io.tmpdir` and `TMPDIR`) and
  `/dev/null`, `/dev/zero`, `/dev/random`, `/dev/urandom` and `/dev/shm`.
- It reads only its Java runtime, `/usr`, `/lib*`, `/bin`, `/etc`, `/proc`,
  `/sys` and `/nix/store`. The panel database, `secret.key`, backups and other
  servers' folders are out of reach. Landlock also keeps it from reading the
  memory or environment of processes outside its sandbox.
- On Linux 6.7 and later the only TCP ports it can ask for by number are the
  ones the panel gave it: game, RCON, web map and extra ports. A plugin that
  needs another port needs an extra port in the server's settings.
- On Linux 6.12 and later it cannot signal processes outside its sandbox, such
  as the panel or other servers, or reach abstract UNIX sockets outside it.
- On Linux 7.1 and later it cannot connect to UNIX sockets outside its folder,
  such as other servers' supervisor sockets in `data/runners/`.

What isolation does not cover:

- Windows, macOS, and Linux kernels older than 5.19 or without Landlock turned
  on run servers unconfined, and so does a container whose seccomp profile
  blocks Landlock. The server's Settings tab says so, and so does the boot log.
- Before Linux 7.1 a server can connect to another server's supervisor socket
  and send it console commands, and before Linux 6.12 it can signal other
  processes of the panel's account. Use a newer kernel, or a separate account or
  container, for servers you do not trust.
- A server may still ask the kernel for any free port (port 0), which Minecraft's
  network library needs to start. The kernel picks that port from its ephemeral
  range, 32768 to 60999 by default, so a server could end up listening on a
  free port in that range. Keep server ports below it, as the panel's own
  choices are.
- Outgoing connections are not limited. A server can reach the panel's API,
  which still needs a login, and other servers' ports, whose RCON needs a
  password kept in that server's own folder.
- `/proc` and `/etc` stay readable, so a server can see other processes'
  command lines and the host's configuration.
- CPU, memory and disk use are not limited per server.
- Symbolic links inside a server's folder are not followed into the sandbox,
  because the server could create them. A world linked to another disk is
  refused; move it into the folder.
- Install scripts of imported servers, loader installers and BuildTools run as
  the panel, outside the sandbox. Install scripts run only after someone
  acknowledges them in the panel.
- A server started before isolation was available keeps running unconfined
  until it restarts. The instance page suggests the restart.

`OBSIDIAN_SANDBOX=off` turns isolation off for servers started afterwards.
