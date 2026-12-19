# Contributing

Thanks for helping with Obsidian. Open an issue before starting a large change,
so the approach can be agreed first.

## Setup

You need Rust (stable), Node.js 22, pnpm and
[`just`](https://github.com/casey/just). See
[Building from source](README.md#building-from-source) for the full list.

```bash
just dev
```

`just dev` keeps its data in `target/dev-env`, so it never touches an installed
panel. It needs port 3000 free for Vite.

## Before you open a pull request

```bash
just ci
```

This runs clippy with warnings denied, the Rust tests, the TypeScript type
check, the frontend build and the line limit.

## Rules

- Keep every source file under 750 lines. Split modules before they grow.
- Do not run `cargo fmt`. The repository uses tabs and has no `rustfmt.toml`, so
  it would rewrite most files. Match the surrounding style.
- Comment only the non-obvious reason for code, never what it does.
- Use a maintained library instead of writing your own.
- SQLite is the only database. Add migrations to
  `crates/obsidian-db/migrations` with the next free number.
- Every REST route is annotated for OpenAPI and checked against the per-instance
  permissions.
- The frontend uses HeroUI v3 components directly, TanStack Query for server
  state and the single WebSocket provider for live data.
- Write commit messages as a short imperative sentence describing the change a
  user sees.

## Security issues

Report them privately, as described in [SECURITY.md](SECURITY.md).
