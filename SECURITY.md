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
