# CLAUDE.md

Guidance for AI coding agents and developers working in SENTINEL: an independent, local-first, cross-platform security control for AI agents. First supported agent: Claude Code.

**Current state: working prototype (see [STATUS.md](STATUS.md)).** The decision path runs and is tested. On macOS, SENTINEL starts Claude Code in operating system limits built from the contract; that is tested in CI on macOS, and the run with real Claude is manual. Sessions started by hand are simulated. Linux and Windows have no session limits, and no other platform is verified as protected. Do not describe any capability as working until its tests pass (see [TESTING.md](TESTING.md)).

## Ownership

| Area | Owner | Notes |
|------|-------|-------|
| `crates/`, `integrations/`, `policies/`, `apps/desktop/src-tauri/`, `tests/security/`, `docs/architecture/`, `docs/threat-model/` | Developer 1 (`wcwesleychanwc-cmd`) | Owns authoritative security decisions |
| `apps/desktop/src/`, `tests/ui/`, `docs/user-guide/`, `demo/` | Developer 2 (`ZechenFeng`) | Frontend, UX, user docs, demo |
| `packages/shared-types/`, `INTERFACES.md`, API/event schemas, `README.md`, release requirements | Both | Changes need both developers' approval via PR |

Neither developer modifies the other's area without coordination.

## Required workflow

1. Read [STATUS.md](STATUS.md), [TASKS.md](TASKS.md) and [partn.md](partn.md) (requests between developers) first.
2. Work on exactly one task ID (for example `P0-D1-02`). Do not start untracked work.
3. Branch from `develop`: `feat/d1-<topic>`, `feat/d2-<topic>`, `fix/<topic>`, or `docs/<topic>`. Open PRs into `develop`.
4. Update `STATUS.md` and `TASKS.md` in the same PR.
5. Keep commits small and reviewable, using Conventional Commits (see [CONTRIBUTING.md](CONTRIBUTING.md)).
6. The frontend/backend contract is [INTERFACES.md](INTERFACES.md). Change it only through a shared-interface PR.

## Requests between developers (partn.md)

[partn.md](partn.md) is the shared board for asking the other developer for help. Read it at the start of every session.

- Developer 1 (`wcwesleychanwc-cmd`, lead and main backend) marks own requests `Developer1`. Developer 2 (`ZechenFeng`, main frontend) marks theirs `Developer2`.
- Each request is `R<number>`, with **From**, **To**, **Status** and **Notes**. Status is `open`, `accepted`, `declined` or `done`.
- Either developer may mark a request `done` once it is resolved.
- Read the other developer's Notes, side notes and disclosures before acting on a request.
- Either developer may write requests for the other. The receiver accepts or declines. Developer 1 has the final say on security decisions.
- Declining should be rare and needs a valid written reason. The other developer may oppose a denial in Notes if they judge the reason unreasonable.
- Number a new request with the next unused `R<number>`, including numbers already used in open PRs.
- [partn.md](partn.md) is the source of truth for these rules; if this list and partn.md disagree, partn.md wins.
- Never delete the other developer's notes.

## Security invariants

- **Deny by default.** No matching allow rule, no approved contract, or no active session means deny.
- **The Rust backend is the sole authority for decisions.** The UI and local models never decide.
- **Fail closed.** Errors, timeouts, parse failures and unknown inputs result in deny or stop, never allow.
- **Mock and simulated data are labelled.** Every such object carries `provenance: "mock" | "simulated"`, is visibly labelled, and never renders as verified protection.
- **No protection claim without an enforcement test.** A platform is protected only when its cell in the [TESTING.md](TESTING.md) matrix is verified with a linked passing test.
- **Never commit** secrets, API keys, auth files, private user data, local databases, production security logs or model weights.
- **Never log** raw secret values or raw prompts in events, audit records or evidence reports.

## Testing

- Every change ships with a test or a recorded run that proves it works.
- Rust: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`.
- TypeScript: typecheck, lint and test. Exact scripts are pinned in P0 (`P0-D1-04`).
- Use synthetic fixtures only.
- CI passing is not platform protection. See [TESTING.md](TESTING.md).

## Token conservation

- Do not rediscover context. Read [INTERFACES.md](INTERFACES.md) and [ARCHITECTURE.md](ARCHITECTURE.md) instead of reading Rust internals.
- Prefer deterministic tests over AI review.
- Use cheap models for discovery, docs and localized edits. Use strong models for hard security and integration decisions.
- Avoid unnecessary subagents. Never run parallel agents on the same files.

## Scope

- No unrelated refactoring, formatting sweeps or drive-by cleanups.
- Do not create empty crates, placeholder source files or empty directories. Directories are created only when they hold real content (see [ARCHITECTURE.md](ARCHITECTURE.md)).
