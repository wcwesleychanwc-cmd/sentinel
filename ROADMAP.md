# Roadmap

Task-level detail lives in [TASKS.md](TASKS.md). Current position lives in [STATUS.md](STATUS.md). Phases run in order, but D1 and D2 work within a phase can overlap once their dependencies are met. Developer 2 builds against the MockTransport until the backend exists (see [INTERFACES.md](INTERFACES.md)).

## Deadline

- **Submission deadline:** December 27, 2026, 9 AM Pacific. Build window December 20 to 26. Source: the team's master development spec. The official rules page (https://forgehacks-december-2026.devpost.com/rules) was not independently verified; recheck it before submitting.
- **Target schedule** (dates are targets; a phase still exits only on its exit criteria):

| Date | Phases |
|------|--------|
| Dec 20 | P0 exit, P1 |
| Dec 21 | P2, start P4 |
| Dec 22 | P3, finish P4, `P6-D1-03` (local AI) |
| Dec 23 | P5, P6 |
| Dec 24 | P7 (stop adding features) |
| Dec 25 | Release candidate, performance measurements |
| Dec 26 | P8, submit before Dec 27 9 AM Pacific |
- **Feature-cut order** (first cut first):
  1. Optional cloud providers (`P6-D1-04`, `P6-D2-03`). Local AI stays.
  2. Windows native isolation. Fall back to WSL2. If WSL2 is also unverified, ship advisory-only, labelled as such.
  3. Agents beyond Claude Code, and MCP gateway breadth beyond the Claude Code path.
  4. Live Lens charts and non-essential visualizations.
  5. Non-essential UX polish and settings beyond the minimum.
  - **Keep last:** deny-by-default authorization (P2, P3), local AI proposals (`P6-D1-03`), Blast Radius (P5), and honest evidence with provenance and limitations (P6). Cutting these requires both developers' agreement.

## P0: Foundation and repository

- **Goal:** repository, governance, foundation docs, toolchain pinned and licence-checked.
- **D1:** `P0-D1-01` repository (done). `P0-D1-02` foundation docs (in progress). `P0-D1-03` toolchain and licence verification. `P0-D1-04` pin versions and check commands. `P0-D1-05` CI baseline and develop protection.
- **D2:** `P0-D2-01` accept invitation and confirm clone. `P0-D2-02` review INTERFACES.md draft. `P0-D2-03` licence checks for frontend libraries.
- **Depends on:** nothing. `P0-D2-02` depends on `P0-D1-02`.
- **Exit:** foundation docs merged to develop. Pinned toolchain and check commands recorded in CONTRIBUTING.md. CI runs on PRs into develop. Both developers can clone and work on a branch.

## P1: Shared interfaces and mock transport

- **Goal:** the frontend can be built and reviewed against the agreed contract without a backend.
- **D1:** `P1-D1-01` approve INTERFACES.md v0.2.0 with open decisions resolved or deferred. `P1-D1-02` serde models and TypeScript types in `packages/shared-types`. `P1-D1-03` wire-shape contract tests. `P1-D1-05` refresh fixtures from Rust types.
- **D2:** `P1-D2-01` Transport interface and MockTransport. `P1-D2-02` synthetic fixtures for every model (done, PR #18). `P1-D2-03` navigation shell with provenance labels.
- **Depends on:** P0 exit. `P1-D1-02` is needed by `P1-D2-01` and `P1-D2-02`.
- **Exit:** every operation in INTERFACES.md is callable through MockTransport. All mock output is labelled. Wire-shape tests pass.

## P2: Contracts and Cedar policy engine

- **Goal:** deterministic, deny-by-default evaluation of contracts against action requests.
- **D1:** `P2-D1-01` Cedar compatibility spike. `P2-D1-02` contract model and validation. `P2-D1-03` policy evaluation to PolicyDecision. `P2-D1-04` proposed-contract generation (deterministic first).
- **D2:** `P2-D2-01` contract editor against MockTransport. `P2-D2-02` validation feedback and proposal review (explicit confirm). `P2-D2-03` contract list and revoke action.
- **Depends on:** `P2-D1-01` needs `P0-D1-03`. Editor work needs `P1-D2-01`.
- **Exit:** a test suite shows no matching allow yields deny, deny overrides allow, and evaluator errors fail closed. A proposal cannot become active without explicit confirmation.

## P3: Claude Code integration and authorization hook

- **Goal:** supported Claude Code actions pass through SENTINEL authorization before they run.
- **D1:** `P3-D1-01` hook coverage spike. `P3-D1-02` authorization hook, fail closed. `P3-D1-03` approval gate with expiry. `P3-D1-04` bypass-attempt security tests.
- **D2:** `P3-D2-01` approval UI with keyboard operation. `P3-D2-02` Live Lens event feed with provenance labels. `P3-D2-03` decision detail view.
- **Depends on:** `P2-D1-03`. D2 work needs `P1-D2-01`.
- **Exit:** the hook denies by default and on error or timeout. Approval requests expire to deny. Bypass tests pass for the covered tool paths. Uncovered paths are listed as limitations.

## P4: Controlled execution and isolation

- **Goal:** protected sessions with workspace boundaries, scrubbed environment and a verified state machine. Enforcement stays Unverified until tested.
- **D1:** `P4-D1-01` workspace boundary (traversal and symlink tests). `P4-D1-02` per-platform isolation spikes. `P4-D1-03` session state machine and secret scrubbing.
- **D2:** `P4-D2-01` session UX with state and enforcement labels. `P4-D2-02` permission and failure states.
- **Depends on:** `P3-D1-02` for `P4-D1-01`. `P4-D1-02` needs `P0-D1-03`.
- **Exit:** path and symlink escape tests pass. Secret scrubbing test passes. Each platform's enforcement cells are recorded in the TESTING.md matrix with the actual result.

## P5: Blast Radius and Live Lens

- **Goal:** users can see what an agent can reach, and watch decisions as they happen.
- **D1:** `P5-D1-01` permission diff and PermissionGraph builder. `P5-D1-02` revoke with audit event and session stop.
- **D2:** `P5-D2-01` Blast Radius view (React Flow) with a keyboard-accessible list alternative. `P5-D2-02` Live Lens charts (Recharts) with a table alternative.
- **Depends on:** `P2-D1-02` for the graph. `P3-D2-02` for charts.
- **Exit:** the graph matches the backend diff in tests. Revocation takes effect on the next action. Both views work with keyboard only.

## P6: Audit, evidence and AI proposals

- **Goal:** local security history, honest evidence reports, and AI contract proposals. Local AI is required for the product (judging scores "AI Use"), always advisory, and never required for protection. Cloud providers are optional, off by default, and use the user's own key.
- **D1:** `P6-D1-01` SQLite event log and paged history. `P6-D1-02` evidence export with redaction. `P6-D1-03` Ollama client (advisory, loopback default). `P6-D1-04` optional cloud providers with keychain-stored keys.
- **D2:** `P6-D2-01` evidence and history UI. `P6-D2-02` local model settings.
- **Depends on:** `P3-D1-02` for events. `P6-D1-03` needs `P2-D1-04`.
- **Exit:** exported reports contain no secret values, list limitations, and label any non-real data. Protection works with every AI engine disabled. A real local model produces a valid, reviewable proposal. No API key appears in logs, events, exports or the repository.

## P7: Cross-platform validation and hardening

- **Goal:** protection claims backed by tests on each platform, and a completed usability and accessibility pass.
- **D1:** `P7-D1-01` enforcement tests per platform. `P7-D1-02` full security regression suite (SEC-01 to SEC-10 in TESTING.md).
- **D2:** `P7-D2-01` usability and accessibility testing.
- **Depends on:** `P4-D1-02` for `P7-D1-01`. `P5-D2-01` and `P4-D2-02` for `P7-D2-01`.
- **Exit:** a matrix cell changes to Verified only with a linked passing test. Keyboard-only and reduced-motion checks are recorded.

## P8: Demo, docs and submission

- **Goal:** a reproducible demo, user documentation and a verified milestone on main.
- **D1:** `P8-D1-01` final architecture and threat-model docs, and develop to main release. `P8-D1-02` submission technical content.
- **D2:** `P8-D2-01` user guide and demo script. `P8-D2-02` submission package.
- **Depends on:** `P7-D1-02` and `P7-D2-01`.
- **Exit:** the demo runs from a clean checkout. Documentation states only verified capabilities. Submission is complete before December 27, 2026, 9 AM Pacific.
