# Contributing

Read [CLAUDE.md](CLAUDE.md) for ownership, invariants and workflow. Read [STATUS.md](STATUS.md) and [TASKS.md](TASKS.md) before starting.

## Prerequisites

Pinned in `P0-D1-04`.

- Rust 1.99.1 with `rustfmt` and `clippy`. `rust-toolchain.toml` selects this automatically under `rustup`.
- Node 26.13.1 (`.node-version`).
- pnpm 12.30.1 (`packageManager` in `package.json`). If pnpm is not installed, prefix commands with `npx -y pnpm@12.30.1` instead of `pnpm`.
- Tauri 2 prerequisites for your operating system, from the official Tauri 2 prerequisites page. Needed once `apps/desktop/src-tauri` exists.
- **Windows:** the Rust MSVC toolchain needs Visual Studio Build Tools with the "Desktop development with C++" workload. In Git Bash, Microsoft's `link.exe` must come before `/usr/bin` on `PATH`; otherwise run cargo from PowerShell. If corepack fails with `Cannot find matching keyid`, use `npx -y pnpm@12.30.1` or a newer Node. (Reported by Developer 2, partn.md R5.)

## Setup (Developer 2)

```sh
git clone https://github.com/wcwesleychanwc-cmd/sentinel.git
cd sentinel
git checkout develop
git checkout -b feat/d2-<topic>
pnpm install
```

## Checks

Run before opening a PR. CI runs the same commands.

```sh
# Rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# TypeScript
pnpm install --frozen-lockfile
pnpm -r --if-present run typecheck
pnpm -r --if-present run lint
pnpm -r --if-present run test
```

`cargo test` also regenerates `packages/shared-types/src/generated/` from `crates/sentinel-types`. Commit the regenerated files. Never edit them by hand.

## Branches

- `main`: stable, verified builds. Protected against force-push and deletion. Updated only from `develop` for verified milestones.
- `develop`: integration branch.
- `feat/d1-<topic>`, `feat/d2-<topic>`: feature work by developer.
- `fix/<topic>`: bug fixes.
- `docs/<topic>`: documentation.

Branches are short-lived. Open PRs into `develop`.

## Commits

Use [Conventional Commits](https://www.conventionalcommits.org/): `type(scope): summary`.

- Types: `feat`, `fix`, `docs`, `test`, `refactor`, `chore`, `ci`.
- Examples: `feat(ui): add approval countdown`, `fix(policy): deny when evaluator errors`, `docs: add testing matrix`.
- Keep commits small and reviewable. Do not mix unrelated changes.

## Pull requests

- Reference one task ID in the title or description (for example `P2-D1-03`).
- Update `STATUS.md` and `TASKS.md` in the same PR.
- Describe the test command and result.
- Do not claim a capability works unless a test shows it.

## Ownership

Ownership is listed in [CLAUDE.md](CLAUDE.md). Do not modify the other developer's area without coordinating first.

## Review policy

- **Security-sensitive changes** (`crates/`, `integrations/`, `policies/`, `apps/desktop/src-tauri/`, `tests/security/`): owned by Developer 1, who is responsible for their correctness. Developer 1 has final say on security decisions. Each such PR includes the security tests and an independent review note (a second-model or tool review) in the PR description. Security-sensitive changes must also pass the security tests named in TESTING.md; an AI or tool review alone is not enough. Developer 2 does a **light review** only: read the PR's "For Developer 2" section, confirm checks are green, and flag anything that affects the UI. Developer 2 is not expected to review Rust line by line.
- **Shared interfaces** (`packages/shared-types/`, `INTERFACES.md`, API and event schemas, `README.md`, release requirements): both developers approve via PR. The PR includes a short "What changes for the UI" summary, so Developer 2 can approve from that.
- **Routine changes:** no required approval. Merge when checks pass and the other developer has been told.

## Shared interface changes

1. Open a PR that changes `INTERFACES.md` and any matching `packages/shared-types` code, with a Change log entry.
2. Follow the semver rules in [INTERFACES.md](INTERFACES.md). Breaking changes are a major bump.
3. Both developers approve before merge.
4. Update the other developer's mock fixtures in the same PR, or open a linked task.

## Working against the mock transport

Until the backend exists, the frontend runs against MockTransport (`P1-D2-01`).

- Every response has `provenance: "mock"` (or `"simulated"` for simulated event streams).
- Mock data is labelled in the UI. Do not add a mock path that looks like real output.
- Fixtures live in `tests/fixtures`, are synthetic, and contain no real secrets or personal data.
- MockTransport must not be reachable in release builds.

## Never commit

Secrets, API keys, tokens, auth files, private user data, local databases, production security logs, model weights. If one is committed by mistake, tell the other developer immediately and rotate any exposed secret.
