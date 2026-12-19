# Changelog

All notable changes are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

Release notes for each version are also published on the
[releases page](https://github.com/Drew-Chase/obsidian-server-panel/releases).

## [Unreleased]

### Added

- Single sign-on through OpenID Connect. Administrators connect a provider under Settings, Single sign-on, or with `OBSIDIAN_OIDC_*`, and choose whether it creates accounts and how it matches existing ones.
- Passkey sign-in. Users add passkeys under Settings, Account, once the public URL is HTTPS on a domain name.
- Built-in HTTPS. Set `OBSIDIAN_ACME_DOMAIN` and the panel gets and renews a Let's Encrypt certificate, serves HTTPS on port 443 and redirects its plain port. Settings, HTTPS shows the certificate.
- `SECURITY.md`, `CONTRIBUTING.md` and this changelog.
- README sections on upgrading, supported versions, firewall ports and HTTPS.

### Fixed

- The README listed two different RCON port ranges. RCON uses `25600-25699`.
