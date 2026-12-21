# Status

Last updated: 2026-12-20. Update this file in every PR that changes project state.

**Current phase:** P0, Foundation and repository. **Nothing is enforced yet.** No capability below is verified.

**Workload split (2026-12-20):** Developer 1 takes backend and heavy work; Developer 2 takes lightweight frontend work. See [TASKS.md](TASKS.md).
CI: generated TS drift check; detect gates removed; actions pinned by SHA; develop requires 1 approving review and secrets-scan.

## Completed

- Repository created on GitHub, with Apache-2.0 licence (`LICENSE`).
- `main` and `develop` exist. `main` is protected against force-push and deletion (`P0-D1-01`, done).
- Foundation documentation in progress on branch `docs/foundation` (`P0-D1-02`).
- Session state machine (`P4-D1-03`, in progress): `crates/sentinel-sessions` follows the INTERFACES.md ProtectedSession transitions, with tests. Environment and secret scrubbing not started. Nothing enforced; no session runs yet.
- Approval gate backend logic (`P3-D1-03`, in progress): `crates/sentinel-sessions` `ApprovalQueue` with a finite expiry (120 s default, 600 s max), default deny and `approval_expired` for late resolutions, with tests. The hook wait, the approval UI and bypass tests are not started. Nothing enforced.
- Approval wait wired (`P3-D1-03`, in progress on `feat/d1-approval-gate`): `Authorizer` blocks a `require_approval` call until the backend resolves it or the 120 s window ends (deny on expiry or error), the hook waits up to 130 s, and the dev server takes `approve <id>` or `deny <id>` on stdin. The socket cannot resolve approvals. Dev server only; nothing enforced.
- Desktop shell (`P3-D1-03`, in progress on `feat/d1-tauri-shell`): `apps/desktop/src-tauri` (Tauri 2, no plugins) hosts the hook server from `SENTINEL_CONTRACT` and `SENTINEL_WORKSPACE` and serves `get_app_status`, `list_approvals` and `resolve_approval`; other operations return `transport_unavailable`. Simulated session, Unix only, tests in `apps/desktop/src-tauri/tests`. Nothing enforced.
- Dependency spike passed (`P0-D1-03`): Cedar 4.16.0, rmcp 3.16.0, rusqlite 0.44.0, Tokio 1.54.2 and Serde build and run on Rust 1.99.1. Tauri 2.13.1 passes `cargo check` only. Versions and licences in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). No dependency added yet.
- `develop` protected (`P0-D1-05`), 2026-12-20: required checks `rust-fmt`, `rust-clippy`, `rust-test`, `interfaces-md`, `frontend-typecheck`, `frontend-lint`, `frontend-test`. Force-push and deletion are disabled. Admins can still override. Verified: a force-push and a delete on a branch with identical rules were rejected, and a test PR with a failing `rust-fmt` was blocked from merging (PR #6, closed).
- Audit log (`P6-D1-01`, in progress on `feat/d1-audit-log`): `crates/sentinel-audit` stores events append-only in SQLite (WAL) and pages `get_audit_history` newest first with a cursor. 11 tests pass. Not yet wired to the backend IPC.
- Cedar check (`P2-D1-01`): `crates/sentinel-policy` added with cedar-policy 4.16.0, and 8 tests pass. Deterministic over repeated runs. Finding: a forbid that errors is skipped by Cedar, so the evaluator must deny on any error (`P2-D1-03`). See ARCHITECTURE.md risks.
- Policy evaluator (`P2-D1-03`): `sentinel-policy::evaluate` is a pure library function with plain-Rust rule matching (Cedar dropped, see ARCHITECTURE.md risks). 34 tests in `crates/sentinel-policy/tests/evaluate.rs` pass. Deny and require_approval rules on files match case-insensitively (NFC plus lowercase); allow rules stay byte-exact. Network requests must carry a port. A real request is denied against a non-real session or contract. Unicode format characters are rejected. Nothing calls it at runtime yet, so nothing is enforced.
- Shared interfaces v0.4.0 (proposed, `P2-D1-03` follow-up): deny and `require_approval` file rules accept `**` segments and `*` in a segment, allow rules unchanged. INTERFACES.md also documents network rules and PermissionGraph ids. Needs approval from both developers.
- Decision bypass fixes (`fix/d1-decision-bypasses`): shell programs match by bare name only (no paths, quotes or Unicode whitespace); non-ASCII file paths are denied (long-s `ſ` folded past deny rules on macOS); Glob/Grep roots hit deny and approval rules below them, and Glob patterns with `..` or a leading `/` are denied; ambiguous MCP names (`files___x`, `a__b__c`) are denied. Each has a test that failed before the fix. Nothing enforced yet.
- Authorization hook (`P3-D1-02`, in progress): `integrations/claude-code` (binary `sentinel-hook`) and `crates/sentinel-ipc` (wire types, `Authorizer`) with tests that run the built binary against a test socket server and fail closed on every error path. Not wired into a running app, not live-tested with Claude Code, Windows always denies. Nothing is enforced.
- Authorization hook (`P3-D1-02`, in progress): `integrations/claude-code` (binary `sentinel-hook`) and `crates/sentinel-ipc` (wire types, `Authorizer`) with tests that run the built binary against a test socket server and fail closed on every error path. Not wired into a running app; Windows always denies. Nothing is enforced.
- Deadline confirmed by Developer 2 from the Devpost rules (partn.md R6): submissions close December 27, 2026, 12:00 PM ET (9:00 AM PT). The video must be 3 minutes or less, and the repository needs a clear README.
- INTERFACES.md v0.2.0 approved by both developers (PR #7, `P1-D1-01`). The shared types match it (`P1-D1-02`).
- `get_app_status` backend logic (`P1-D1-04`): `crates/sentinel-core` reports schema version, platform, and every capability as `unsupported` and unverified. Not yet exposed through Tauri (needs the `apps/desktop` scaffold).
- Threat model draft v1 (`P0-D1-06`): 17 threats; 14 mapped to SEC tests. Hook and OS isolation rows updated from documentation research (`docs/architecture/claude-code-hooks.md`, `docs/architecture/os-isolation.md`). Live hook tests and OS spikes have not run, so nothing is enforced yet.
- First live Claude Code run (`P3-D1-01`, macOS, Claude Code 2.1.352) against the dev-only server (`crates/sentinel-ipc/examples/dev_server.rs`): allow, deny, require_approval (denied), shell chaining and backend-down cases all behaved as designed; the synthetic secret never reached the model. One manual run, simulated session, not protection. See [integrations/claude-code/live/RESULTS-2026-12-20.md](integrations/claude-code/live/RESULTS-2026-12-20.md).
- Docs research for `P3-D1-01` (hook coverage) and `P4-D1-02` (OS isolation) is done. Both stay `in-progress` until live hook tests and per-platform spikes run.
- Toolchain pinned (`P0-D1-04`): Rust 1.99.1, Node 26.13.1, pnpm 12.30.1. Check commands are in [CONTRIBUTING.md](CONTRIBUTING.md) and pass on a clean clone (macOS).
- Permission diff and PermissionGraph builder (`P5-D1-01`, in progress, branch `feat/d1-permission-diff` on top of #10): `calculate_permission_diff` in `sentinel-contracts`, 8 tests pass. Not yet exposed as an operation.
- Synthetic fixtures (`P1-D2-02`): 12 files in `tests/fixtures/`, one per model with a `provenance` field. All objects are `mock` (SecurityEvent is `simulated`). They cover every value of every enum that a model can hold, and one ProtectedSession per SessionState. All 12 strict-parse with `sentinel-types` and round-trip identically (checked locally on Windows; the committed Rust test is `P1-D1-03`). Not coverable in models: `Resolution`, and the ErrorCodes `approval_required`, `approval_expired` and `local_model_unavailable`, which only appear in requests and error envelopes.
- MockTransport (`P1-D2-01`): `apps/desktop` frontend package (Vite 8.4.4, Vitest 5.1.2, TypeScript 7.1.2; no UI framework yet). `src/transport/index.ts` is the only place a transport is chosen: the mock loads by dynamic `import()` only in dev builds or `VITE_SENTINEL_MOCK=1` demo builds, and is never a fallback. Otherwise every call rejects with `transport_unavailable` until the real Tauri transport exists. MockTransport implements all 17 operations from `tests/fixtures`, returns only `mock`/`simulated` data, and makes no policy decisions. The package `test` script runs 31 Vitest tests, then a release build and a bundle check that fails if the mock marker is in `dist` or `VITE_SENTINEL_MOCK` is set. Verified on Windows 11, Node 26.13.1: the release build passes the check, and a demo build is correctly rejected.
- Navigation shell and provenance badge (`P1-D2-03`, in-progress on `feat/d2-nav-shell`): React 19.3.1 in `apps/desktop` (`App.tsx` with seven sections, each a placeholder "Not built yet."; skip link, landmarks, keyboard-operable nav with `aria-current`; `ProvenanceBadge` labels "Mock data", "Simulated" and "Real data" (R11 wording); mock banner and demo title). 44 Vitest tests pass (15 new for the shell and badge, including an axe-core check; 29 transport tests). `typecheck` and `test` pass, which includes `vite build` and the release-bundle check. `build:demo` passes. The package has no `lint` script yet, so the lint step passes without checking anything. Nothing is enforced.
- Contract list and revoke (`P2-D2-03`, in-progress on `feat/d2-contracts`): `src/screens/Contracts.tsx` lists contracts from `listContracts` with a status filter, provenance badge, "Proposed — not authorized" wording and rules as text. Revoke contract and revoke rule open a `react-aria-components` 1.23.0 alert dialog (Cancel, Escape, focus return) and show the backend's `revokePermissions` result only after it resolves. Errors show the envelope code and message. 14 new Vitest tests (13 Contracts, 1 App) with axe checks, the package reports 59 passing. `typecheck`, `test` (including `vite build` and the release-bundle check, OK) and `build:demo` pass. Against the mock; nothing is enforced; lint checks nothing yet (R15).
- Contract editor UI (`P2-D2-01`, in-progress on `feat/d2-contract-editor`): `src/screens/ContractEditor.tsx`, opened by "New contract" on the Contracts screen. Agent select from `listAgents`, name, intent, and rules (effect, action, resource, description, enabled). "Check with backend" places errors next to the field or rule they belong to. Create sits behind a confirm dialog and calls `createContract` with `userConfirmed: true` only after the backend resolves; the success notice uses the backend's copy. The logic stays in Developer 1's `src/contracts/editor.ts`. The dev-only `editor-preview.html` and `src/contracts/preview.ts` are removed. 15 new Vitest tests (including axe on the editor and confirm dialog, and one end-to-end create on MockTransport); the package reports 94 passing. `typecheck`, `test` (including `vite build` and the release-bundle check, OK) and `build:demo` pass. No lint script yet (R15). Against the mock; nothing is enforced.
- Frontend lint (R15, on `feat/d2-oxlint`): oxlint 1.98.0 in `apps/desktop` (`.oxlintrc.json`: typescript, react, jsx-a11y and import plugins, correctness rules as errors; `lint` runs with `--deny-warnings`), so CI `frontend-lint` now checks the frontend. It found 6 items, all fixed with no disables: an unused import, a `role="img"` badge (now plain visible text), three `role="status"` elements (now `<output>`), and a `setState` inside an effect. A planted bad file makes `lint` exit 1. ESLint was dropped because typescript-eslint doesn't support TS 7.1.2.
- Approval UI (`P3-D2-01`, in-progress on `feat/d2-approvals`): `src/screens/Approvals.tsx` lists `listApprovals` as "Waiting for you" and "Resolved" groups, with status text, provenance badge, and a one-per-second "Time left" countdown. Approve and Deny call `resolveApproval` and show the backend's status only after it answers. A closed window hides the buttons and says "Expired — the action is denied." (display only). The mock re-times pending approvals to open now. 11 Vitest tests, including the real MockTransport and axe. Against the mock; nothing is enforced. The countdown itself is not announced; only the expiry text appears when the window closes.
- Decision detail (`P3-D2-03`, in-progress on `feat/d2-approvals`): `src/components/DecisionDetail.tsx` shows one `PolicyDecision`: effect as text (unknown or missing effects read as "Denied (unknown effect)"), reason code and reason verbatim, matched rules, contract, approval id, evaluator version, decided time and provenance label. 28 Vitest tests over every fixture decision, including axe. Not mounted in any section: no Transport operation returns a PolicyDecision yet. Nothing is enforced.
- Demo script and quickstart (`P8-D2-01`, drafts on `docs/d2-demo-guide`): `demo/demo-script.md` (3-minute script that marks which parts are the simulated dev-server session, which are mock UI, and that evidence export isn't built yet) and `docs/user-guide/quickstart.md`. No protection claims; every TESTING.md enforcement cell is still Unverified.
- Developer 2 can clone, check out `develop` and push `feat/d2-` branches (`P0-D2-01`, done).
- Shared wire types built against the INTERFACES.md v0.1.0 draft (`P1-D1-02`, in progress): `crates/sentinel-types` (serde) generates TypeScript into `packages/shared-types` with ts-rs, plus a hand-written `Transport` interface. 17 wire tests pass (round trips, fail-closed rejection of unknown values and fields, exact enum strings). Value rules such as `redacted` must be true, the 200-item audit page limit and conditionally required fields are not checked at the wire layer; they belong to the backend in P2.
- `P4-D1-01` in progress on `feat/d1-workspace-boundary`: `sentinel-sandbox` path, network and shell normalization with symlink and traversal denial. Tests only. Nothing enforced: nothing calls it yet, and the check is TOCTOU-limited until `P4-D1-02`.
- `fix/d1-sandbox-shell` (hardens the `P4-D1-01` shell normalizer): `normalize_shell` rejects chained, substituted, path-qualified and non-space/tab-whitespace commands and returns the first token unchanged, so an allow-`git` rule no longer matches `git status && curl x` or `/tmp/evil/git`. 9 crate tests pass. Nothing enforced: nothing calls it yet.
- `P4-D1-03` (environment part) in progress on `feat/d1-env-scrub`: `sentinel-sandbox` env scrubbing library done (SEC-06 tests pass), not yet applied to a launched session. The session state machine is not started.
- `feat/d1-wire-sandbox` (stacked on the two fixes above): `Authorizer` now takes a `sentinel_sandbox::Workspace` and normalizes hook resources with the sandbox (symlink and `..` escapes denied). MCP names pass through to the evaluator; delete and secret kinds stay denied. Tests only; still nothing enforced.
- `fix/d1-search-root-globs` (stacked on #37 and #49): Grep and Glob search roots now also hit a deny or approval glob rule whose literal prefix is above the root (`/ws/**/.env` vs Grep `/ws/src`), via `sentinel_policy::search_root_verdict` in the authorizer. `evaluate` stays tool-agnostic. Tests only; still nothing enforced.
- Developer 1: P2-D2-01 foundation: framework-free contract editor logic in apps/desktop/src/contracts/editor.ts (draft state, request builders, backend error mapping, validate-then-create with explicit confirm). UI components are left to Developer 2.

## Blockers

| Blocker | Effect | Owner | Status |
|---------|--------|-------|--------|
| Developer 2 collaborator invitation not yet accepted | Developer 2 cannot push branches (`P0-D2-01`) | D2 | resolved |

## Interface changes

- [INTERFACES.md](INTERFACES.md) v0.2.0 is approved and merged (PR #7).
- INTERFACES.md v0.3.0 (local AI required, optional cloud providers): interface v0.3.0 drafted in PR #14, awaiting Developer 2 approval (partn.md R7).

## Capability status

| Capability | Implemented | Verified |
|------------|-------------|----------|
| Intent to proposed contract | No | No |
| Deny-by-default authorization | No | No |
| Claude Code authorization hook | No | No |
| MCP gateway | No | No |
| Controlled execution and isolation, macOS | No | No |
| Controlled execution and isolation, Linux | No | No |
| Controlled execution and isolation, Windows native | No | No |
| Controlled execution and isolation, Windows WSL2 | No | No |
| Blast Radius | No | No |
| Audit and evidence | No | No |
| Local AI (Ollama), required feature | No | No |
| Optional cloud providers (Anthropic, OpenAI, Gemini) | No | No |
| Application UI | No | No |

Platform enforcement status is tracked in the matrix in [TESTING.md](TESTING.md). Every cell is Unverified.

## Next tasks

- **Developer 1:** `P2-D1-02` is in open PR #10, not merged. `sentinel-contracts` validates contracts with field paths, rejects Unicode format characters in resources, names and descriptions, and gates `create_contract` on `userConfirmed`. 30 crate tests pass. `defaultEffect` rejection is tested in the `sentinel-types` wire tests. No enforcement is claimed. Developer 2 can start `P1-D2-01` against `packages/shared-types`, and review INTERFACES.md v0.2.0 (PR #7).
- **Developer 1:** `P1-D1-03` is in progress on `test/d1-wire-fixtures`, stacked on the fixtures PR (#18). It adds a strict-parse and round-trip test for every fixture, and wire tests for operations and the error envelope.
- **Developer 1:** `refactor/d1-single-grammar` makes `sentinel-policy::pattern` the single resource grammar and `sentinel-contracts` calls it, so a contract that passes validation can no longer be rejected by the evaluator (`*.0.1` drift fixed). No enforcement is claimed.
- **Developer 1:** `P2-D1-02` (contracts; needs the resource pattern syntax decision). Developer 2 can start `P1-D2-01` against `packages/shared-types`, and review INTERFACES.md v0.2.0 (PR #7).
- Developer 1: `P2-D1-04` template proposals are in progress on `feat/d1-template-proposals`, stacked on PR #10. Deterministic templates give `proposed` contracts only, and the intent is not stored. Templates deny reads of the root `.env` (nested secret files are not denied, since glob patterns are not valid resource syntax). npm and pnpm require approval. 15 new tests pass. No local model is used yet, and nothing is enforced.
- **Developer 2:** `P0-D2-01` (accept invitation and confirm clone). Then `P0-D2-02` (review INTERFACES.md draft). Then `P0-D2-03` (frontend licence checks).
- **Developer 2:** `P0-D2-03` licence check done: frontend candidates recorded in THIRD_PARTY_NOTICES.md (Verified candidates). React Aria Components chosen for accessible primitives, and axe-core (MPL-2.0, dev only) for automated accessibility checks. Nothing installed yet. Next: `P1-D2-03` navigation shell once #21 merges (R11).
