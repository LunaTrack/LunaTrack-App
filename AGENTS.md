# Agent Notes

This repository is the PC application for facial_v2: a Tauri 2 desktop app with a Rust backend (`src-tauri/`) and a SvelteKit + Svelte 5 + TypeScript frontend (`src/`, static SPA via `adapter-static`). Package manager is `pnpm`.

## Project layout

- `src/` — SvelteKit frontend (SPA mode; no SSR, `src/routes/+layout.ts` disables it).
- `src-tauri/` — Rust crate (`facial_v2_pc_lib` + binary). Tauri commands live in the lib; `main.rs` stays a thin entry point.
- `src-tauri/capabilities/` — Tauri permission sets. Grant the minimum a feature needs.
- `static/` — static frontend assets.

## Common commands

- `pnpm tauri dev` — run the app with hot reload (starts `pnpm dev` on port 1420).
- `pnpm check` — `svelte-check` type check of the frontend.
- `pnpm build` — static frontend build into `build/`.
- `cargo check --workspace` / `cargo clippy --workspace` / `cargo test --workspace` — run from the repository root (Cargo workspace; build output goes to the root `target/`).

Before declaring a change done, run `pnpm check` for frontend changes and `cargo check` (plus `cargo clippy` and `cargo test` when logic changed) for Rust changes. For changes that cross the Tauri command boundary, check both sides.

## Formatting and style

- Frontend formatting follows `.prettierrc` (4 spaces, no semicolons, single quotes, no trailing commas, print width 130, LF). Do not reformat unrelated code.
- Rust follows `rustfmt` defaults and must be `clippy`-clean; run `cargo fmt` before committing Rust changes.
- Use TypeScript strictly: no `any` without a justifying comment; prefer explicit types on Tauri `invoke` calls and keep them in sync with the Rust command signatures and `serde` types.
- Use Svelte 5 runes (`$state`, `$derived`, `$effect`, `$props`) rather than legacy store/`$:` syntax.
- Rust: return `Result` from Tauri commands with a serializable error type; do not `unwrap`/`expect` on I/O, device, or user-supplied data paths.
- Match surrounding code in naming, comment density, and idiom.

## Windows shell and tool execution

The MSYS2 UCRT64 `bin` directory is on `PATH`. Invoke ordinary tools directly by command name so they resolve from the configured environment. Do not wrap every command in a shell invocation.

Use `bash -lc` only for exceptional cases that require MSYS2/POSIX shell semantics, such as running a `.sh` script, using shell built-ins or POSIX pipelines, or invoking a tool that is available only inside the MSYS2 shell. When using `bash -lc`, use MSYS-style paths such as `/c/path/to/files`; use native Windows paths for ordinary commands and Windows-native tools.

## Git integration

When integrating a feature or refactor branch into `main`, use an explicit non-fast-forward merge (`git merge --no-ff`) even when fast-forwarding is possible. Do not use `--ff-only` for planned feature-to-main integration; preserving the merge commit keeps the branch boundary visible for review and recovery.

## Portability rules

- Project-included code MUST NOT contain absolute filesystem paths. Always use relative paths, repository-root-relative paths, configuration values, or another portable path-resolution mechanism (for example Tauri path APIs) in code that another person may execute. Absolute paths are permitted only in scripts used directly and locally by the current developer, and must not be copied into reusable project code, committed configuration, tests, build logic, or documentation intended for other developers.
- Do not hard-code machine-specific values such as serial port names, user directories, or IP addresses; make them configuration or user input.

## Dependencies and generated files

- Add dependencies deliberately and keep the lockfiles (`pnpm-lock.yaml`, root `Cargo.lock`) committed and consistent with the manifests.
- Do not commit build output or caches (`build/`, `.svelte-kit/`, `node_modules/`, `target/`, `src-tauri/target/`, `src-tauri/gen/schemas/`).
- Never commit secrets or `.env` files; only `.env.example` is tracked.

## Branch naming and shared policy changes

Use `main` as the integration branch, `feature/` for features, `refactor/` for refactors, `bugfix/` for ordinary bug fixes, `hotfix/` for urgent fixes, and `experimental/` for exploratory redesigns that may be abandoned or later integrated. Do not use `codex/` as the default branch prefix in this repository. Create application and shared changes on a dedicated feature branch.

Make repository-wide policy changes, including updates to these agent instructions, directly on `main` as separate commits, then merge `main` into affected development branches. Preserve feature integration boundaries with `git merge --no-ff`.
