# Status

Last updated: 2026-12-20. Update this file in every PR that changes project state.

**Current phase:** P0, Foundation and repository. **Nothing is enforced yet.** No capability below is verified.

## Completed

- Repository created on GitHub, with Apache-2.0 licence (`LICENSE`).
- `main` and `develop` exist. `main` is protected against force-push and deletion (`P0-D1-01`, done).
- Foundation documentation in progress on branch `docs/foundation` (`P0-D1-02`).
- Dependency spike passed (`P0-D1-03`): Cedar 4.16.0, rmcp 3.16.0, rusqlite 0.44.0, Tokio 1.54.2 and Serde build and run on Rust 1.99.1. Tauri 2.13.1 passes `cargo check` only. Versions and licences in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). No dependency added yet.
- `develop` protected (`P0-D1-05`), 2026-12-20: required checks `rust-fmt`, `rust-clippy`, `rust-test`, `interfaces-md`, `frontend-typecheck`, `frontend-lint`, `frontend-test`. Force-push and deletion are disabled. Admins can still override. Verified: a force-push and a delete on a branch with identical rules were rejected, and a test PR with a failing `rust-fmt` was blocked from merging (PR #6, closed).
- Cedar check (`P2-D1-01`): `crates/sentinel-policy` added with cedar-policy 4.16.0, and 8 tests pass. Deterministic over repeated runs. Finding: a forbid that errors is skipped by Cedar, so the evaluator must deny on any error (`P2-D1-03`). See ARCHITECTURE.md risks.
- Deadline confirmed by Developer 2 from the Devpost rules (partn.md R6): submissions close December 27, 2026, 12:00 PM ET (9:00 AM PT). The video must be 3 minutes or less, and the repository needs a clear README.
- INTERFACES.md v0.2.0 approved by both developers (PR #7, `P1-D1-01`). The shared types match it (`P1-D1-02`).
- Toolchain pinned (`P0-D1-04`): Rust 1.99.1, Node 26.13.1, pnpm 12.30.1. Check commands are in [CONTRIBUTING.md](CONTRIBUTING.md) and pass on a clean clone (macOS).
- Synthetic fixtures (`P1-D2-02`): 12 files in `tests/fixtures/`, one per model with a `provenance` field. All objects are `mock` (SecurityEvent is `simulated`). They cover every value of every enum that a model can hold, and one ProtectedSession per SessionState. All 12 strict-parse with `sentinel-types` and round-trip identically (checked locally on Windows; the committed Rust test is `P1-D1-03`). Not coverable in models: `Resolution`, and the ErrorCodes `approval_required`, `approval_expired` and `local_model_unavailable`, which only appear in requests and error envelopes.
- MockTransport (`P1-D2-01`): `apps/desktop` frontend package (Vite 8.4.4, Vitest 5.1.2, TypeScript 7.1.2; no UI framework yet). `src/transport/index.ts` is the only place a transport is chosen: the mock loads by dynamic `import()` only in dev builds or `VITE_SENTINEL_MOCK=1` demo builds, and is never a fallback. Otherwise every call rejects with `transport_unavailable` until the real Tauri transport exists. MockTransport implements all 17 operations from `tests/fixtures`, returns only `mock`/`simulated` data, and makes no policy decisions. The package `test` script runs 31 Vitest tests, then a release build and a bundle check that fails if the mock marker is in `dist` or `VITE_SENTINEL_MOCK` is set. Verified on Windows 11, Node 26.13.1: the release build passes the check, and a demo build is correctly rejected.
- Developer 2 can clone, check out `develop` and push `feat/d2-` branches (`P0-D2-01`, done).
- Shared wire types built against the INTERFACES.md v0.1.0 draft (`P1-D1-02`, in progress): `crates/sentinel-types` (serde) generates TypeScript into `packages/shared-types` with ts-rs, plus a hand-written `Transport` interface. 17 wire tests pass (round trips, fail-closed rejection of unknown values and fields, exact enum strings). Value rules such as `redacted` must be true, the 200-item audit page limit and conditionally required fields are not checked at the wire layer; they belong to the backend in P2.

## Blockers

| Blocker | Effect | Owner | Status |
|---------|--------|-------|--------|
| Developer 2 collaborator invitation not yet accepted | Developer 2 cannot push branches (`P0-D2-01`) | D2 | resolved |

## Interface changes

- None merged.
- [INTERFACES.md](INTERFACES.md) is at v0.1.0, a draft not yet approved by both developers.

## Capability status

| Capability | Implemented | Verified |
|------------|-------------|----------|
| Intent to proposed contract | No | No |
| Deny-by-default authorization (Cedar) | No | No |
| Claude Code authorization hook | No | No |
| MCP gateway | No | No |
| Controlled execution and isolation, macOS | No | No |
| Controlled execution and isolation, Linux | No | No |
| Controlled execution and isolation, Windows native | No | No |
| Controlled execution and isolation, Windows WSL2 | No | No |
| Blast Radius | No | No |
| Audit and evidence | No | No |
| Local AI (Ollama) | No | No |
| Application UI | No | No |

Platform enforcement status is tracked in the matrix in [TESTING.md](TESTING.md). Every cell is Unverified.

## Next tasks

- **Developer 1:** `P2-D1-02` (contracts; needs the resource pattern syntax decision). Developer 2 can start `P1-D2-01` against `packages/shared-types`, and review INTERFACES.md v0.2.0 (PR #7).
- **Developer 2:** `P0-D2-01` (accept invitation and confirm clone). Then `P0-D2-02` (review INTERFACES.md draft). Then `P0-D2-03` (frontend licence checks).
