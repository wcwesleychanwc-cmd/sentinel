# Contributing

Read [CLAUDE.md](CLAUDE.md) for ownership, invariants and workflow. Read [STATUS.md](STATUS.md) and [TASKS.md](TASKS.md) before starting.

## Prerequisites

Versions are **to be pinned in P0** (`P0-D1-04`). Until then, install the latest stable of each and expect changes.

- Rust stable (`rustup`)
- Node LTS
- pnpm
- Tauri 2 prerequisites for your operating system. Follow the official Tauri 2 prerequisites page for your OS.

## Setup (Developer 2)

```sh
git clone https://github.com/wcwesleychanwc-cmd/sentinel.git
cd sentinel
git checkout develop
git checkout -b feat/d2-<topic>
```

Build and check commands are added in `P0-D1-04`. Until then there is nothing to build.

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

- **Security-sensitive changes** (`crates/`, `integrations/`, `policies/`, `apps/desktop/src-tauri/`, `tests/security/`): the other developer reviews before merge. Developer 1 has final say on security decisions.
- **Shared interfaces** (`packages/shared-types/`, `INTERFACES.md`, API and event schemas, `README.md`, release requirements): both developers approve via PR.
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
