# Tasks

Work one task ID per branch. Update this file in the same PR. Status values: `todo`, `in-progress`, `blocked`, `done`. `todo` with **Not in this release** means dropped before the December 27 deadline. Phase plan: [ROADMAP.md](ROADMAP.md). Owners: D1 = Developer 1 (backend and security), D2 = Developer 2 (frontend and UX).

**Workload split (2026-12-20):** Developer 1 takes backend and heavy work, Developer 2 takes lightweight frontend work and light reviews. Raise any D2 overrun on [partn.md](partn.md).

**Reading the last column (2026-12-24):** it links the test or record that meets the criterion.

## P0: Foundation and repository

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P0-D1-01 | Create repository: Apache-2.0, `main` and `develop`, `main` protected against force-push and deletion | D1 | none | done | Repository exists on GitHub with the licence file, both branches, and protection on `main` | - |
| P0-D1-02 | Foundation documentation set (CLAUDE.md, ARCHITECTURE.md, INTERFACES.md, and the rest) | D1 | P0-D1-01 | done | All files present, relative links resolve, no unverified capability claimed | `STATUS.md` (link check recorded) |
| P0-D1-03 | Verify toolchain and licences for Cedar, Tauri 2 and the official MCP SDK, plus Rust stable and Node LTS | D1 | none | done | Throwaway spike builds each component with the pinned toolchain. Results and licences recorded in PR and THIRD_PARTY_NOTICES.md. No dependency added before this | #2 |
| P0-D1-04 | Pin toolchain versions and check commands (fmt, clippy, test, typecheck, lint) | D1 | P0-D1-03 | done | Versions and commands written into CONTRIBUTING.md. Commands run successfully on a clean clone | - |
| P0-D1-05 | CI baseline: required checks on PRs into `develop`, and `develop` protected against force-push and deletion | D1 | P0-D1-04 | done | A failing check blocks merge. Force-push to `develop` is rejected. Recorded in STATUS.md | - |
| P0-D1-06 | Threat model: assets, attackers, trust boundaries, STRIDE threats mapped to mitigations and SEC tests | D1 | P0-D1-02 | done | `docs/threat-model/THREAT_MODEL.md` exists, links each threat to a test or task, and states residual risks. Revisited after `P3-D1-01` and `P4-D1-02` | `docs/threat-model/THREAT_MODEL.md` v4 (2026-12-23) |
| P0-D2-01 | Accept collaborator invitation and confirm clone, checkout of `develop`, and branch creation | D2 | none | done | Developer 2 can clone, check out `develop`, and push a `feat/d2-` branch. STATUS.md updated | - |
| P0-D2-02 | Review INTERFACES.md v0.1.0 draft and record concerns | D2 | P0-D1-02 | done | Each concern recorded as a comment or change request on the draft PR. Output feeds P1-D1-01 | - |
| P0-D2-03 | Verify licences for React Flow, Recharts, Tailwind and accessible UI primitives | D2 | none | done | Each library's licence and version recorded in THIRD_PARTY_NOTICES.md in the PR that adds it. No dependency added before this | - |

## P1: Shared interfaces and mock transport

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P1-D1-01 | Approve INTERFACES.md v0.2.0, resolving or explicitly deferring every open decision | D1 | P0-D2-02 | done | Both developers approve via shared-interface PR. Change log updated | - |
| P1-D1-02 | Serde models and TypeScript types in `packages/shared-types` matching INTERFACES.md | D1 | P1-D1-01 | done | Types cover every model and enum. Serialization round-trip tests pass | - |
| P1-D1-03 | Wire-shape contract tests for operations and the error envelope | D1 | P1-D1-02 | done | Tests fail when a response shape drifts from INTERFACES.md | `crates/sentinel-types/tests/wire.rs` |
| P1-D1-04 | `sentinel-core`: `get_app_status` with platform detection and capability reporting (everything `unsupported` and unverified until tests prove otherwise) | D1 | P1-D1-02 | done | Every capability listed once, none enforced or verified. Round-trips through strict wire types. RFC 3339 timestamps checked against `date -u` | #17 |
| P1-D2-01 | Transport interface and MockTransport in `apps/desktop/src` | D2 | P1-D1-02 | done | Every operation callable through MockTransport. All output has `provenance: "mock"`. Not reachable in release builds | - |
| P1-D2-02 | Synthetic fixtures in `tests/fixtures` for every model | D2 | P1-D1-02 | done | Fixtures cover every enum value and each session state. Contain no real secrets or user data | PR #18 |
| P1-D1-05 | Generate/refresh tests/fixtures from Rust types (adopts PR #18 files) | D1 | P1-D1-02 | done | Fixtures cover every model, every enum value and each session state. No real secrets or user data. MockTransport loads them | Superseded: fixtures from PR #18, strict Rust parse tests in PR #29 |
| P1-D2-03 | Navigation shell with provenance badge component | D2 | P0-D2-03, P1-D2-01 | done | Non-real data shows a distinct label. Keyboard-only navigation works. Automated accessibility checks pass | #53 |

## P2: Contracts and Cedar policy engine

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P2-D1-01 | Cedar compatibility spike with the pinned toolchain and a deterministic evaluation test | D1 | P0-D1-03 | done | Cedar builds and evaluates a fixed request set with identical results on repeated runs. Result recorded in ARCHITECTURE.md risks | - |
| P2-D1-02 | `sentinel-contracts`: contract model and validation, with `defaultEffect` fixed to deny | D1 | P1-D1-02 | done | Invalid contracts return `contract_invalid` with paths. Non-deny `defaultEffect` rejected | #10. `crates/sentinel-contracts/tests/validation.rs` (`check_create_contract_invalid_returns_contract_invalid_with_errors`), `crates/sentinel-types/tests/wire.rs` (`fail_closed_default_effect_must_be_deny`) |
| P2-D1-03 | `sentinel-policy`: evaluate ActionRequest to PolicyDecision | D1 | P2-D1-01, P2-D1-02 | done | Tests: no matching allow gives deny. Deny overrides allow. Evaluator error gives deny (SEC-01, SEC-02) | `crates/sentinel-policy/tests/evaluate.rs` |
| P2-D1-04 | `generate_proposed_contract` using deterministic templates first | D1 | P2-D1-02 | done | Output has status `proposed` and is never active. Creating an active contract requires `userConfirmed` | #33. `crates/sentinel-contracts/tests/templates.rs` (`output_is_proposed_never_active`), `crates/sentinel-contracts/tests/validation.rs` (`check_create_contract_requires_approval_before_validity`). In the app: #81, `apps/desktop/src-tauri/tests/contracts.rs` |
| P2-D2-01 | Contract editor against MockTransport | D1 | P1-D2-01 | done | Editor creates and edits inputs matching INTERFACES.md. Shows validation errors from the error envelope | #60. `apps/desktop/src/screens/ContractEditor.test.tsx` (`places backend errors next to Name and inside the right rule, and links them with aria`) |
| P2-D2-02 | Proposal review flow with explicit confirm. The diff comes from the backend (`calculate_permission_diff`); the UI only displays it | D1 | P1-D2-01, P5-D1-01 | done | Proposals cannot be applied without an explicit confirm action. Shows `proposalSource` (needs interface v0.3.0, PR #14). Verified with mock data | #83. `apps/desktop/src/screens/DraftContract.test.tsx` (`does not create until the confirm dialog's Create, then creates once with the user's confirmation`) |
| P2-D2-03 | Contract list and revoke action | D2 | P1-D2-01 | done | Revoke calls `revoke_permissions` and shows the returned state. Keyboard operable | - |

## P3: Claude Code integration and authorization hook

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P3-D1-01 | Claude Code hook coverage spike: which tool calls can be intercepted | D1 | P2-D1-03 | done | Coverage table written into `docs/architecture/claude-code-hooks.md`. Uncovered paths listed as limitations | Table and gaps in [claude-code-hooks.md](docs/architecture/claude-code-hooks.md). Live runs in [integrations/claude-code/live](integrations/claude-code/live/RESULTS-2026-12-20.md) |
| P3-D1-02 | Authorization hook: ActionRequest to decision, fail closed on error or timeout | D1 | P3-D1-01 | done | Hook denies on backend error, timeout or missing decision. Tests cover each case | #26. `integrations/claude-code/tests/hook.rs` (`no_listener_exits_2`, `silent_server_times_out_with_exit_2`, `garbage_response_exits_2`, `response_without_newline_exits_2`) |
| P3-D1-03 | Approval gate: ApprovalRequest with finite expiry and default deny | D1 | P3-D1-02 | done | Expired approval denies. Late resolution returns `approval_expired` (SEC-07) | #58. `crates/sentinel-ipc/src/authorizer.rs` (`no_decision_expires_to_deny_and_late_resolution_is_rejected`). In the app: #69, `apps/desktop/src-tauri/tests/commands.rs` (`late_resolution_is_approval_expired_and_the_hook_denied`). SEC-07: #77 |
| P3-D1-04 | Bypass-attempt security tests for covered tool paths | D1 | P3-D1-02 | done | Tests in `tests/security` pass (SEC-03). Failing bypass blocks the PR | #77. `tests/security/tests/sec03_bypass.rs`, `sec03_self_approval.rs` |
| P3-D1-05 | Helpful blocks: a denial tells the agent what the contract allows and that retrying won't help | D1 | P3-D1-02 | done | The hint is built only from allowed and ask-first rules. It never holds the request, a deny rule or a path, and never reaches the audit log | #94. `crates/sentinel-ipc/src/guidance.rs` (`a_miss_lists_only_what_the_contract_allows_for_that_kind`), `apps/desktop/src-tauri/tests/safety.rs` (`guidance_and_requested_text_stay_out_of_the_audit_log`) |
| P3-D1-06 | Outside-content lock: after an allowed web fetch or MCP call, commands and new sites need approval until the user clears it | D1 | P3-D1-03 | done | Real-hook test (SEC-11). It only turns allow into ask. Only the app can clear it | #94. `tests/security/tests/sec11_outside_content.rs`, `crates/sentinel-ipc/src/authorizer.rs` (`outside_content_lock_gates_commands_and_new_sites_until_cleared`) |
| P3-D2-01 | Approval UI: pending card, expiry countdown, approve and deny by keyboard | D2 | P1-D2-01 | done | Countdown is announced accessibly. Expired state shows as denied. Works with keyboard only | #64, #84. `apps/desktop/src/screens/Approvals.test.tsx`. Works by keyboard and shows expiry as denied. The countdown is announced at one minute and at 20 seconds, and so are the expiry and the answer. Not yet heard in a real screen reader (`P7-D2-01`) |
| P3-D2-02 | **Not in this release.** Live Lens event feed with provenance labels, using `subscribe_events` | D2 | P1-D2-01 | todo | Events render from mock stream with visible `mock` labels. Respects reduced motion | Replaced for now by the Evidence screen (`P6-D2-01`) |
| P3-D2-03 | Decision detail view showing effect, reason code, matched rule IDs and evaluator version | D2 | P1-D2-01 | done | Every decision shows all four fields. Non-real decisions carry a visible provenance label | #64, #97. `apps/desktop/src/screens/Evidence.test.tsx` (decision details open from the audit history) |

## P4: Controlled execution and isolation

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P4-D1-01 | Workspace boundary: path normalization, traversal and symlink escape denial | D1 | P3-D1-02 | in-progress | Tests for `../`, absolute escapes and symlink escapes pass (SEC-04, SEC-05) | #25. `crates/sentinel-sandbox/tests/boundary.rs`; #77, `tests/security/tests/sec04_path_traversal.rs`, `sec05_symlink_escape.rs`. Missing: a link swapped in after the check still escapes (`sec05_swap_after_check_cannot_reach_outside`, ignored). Closing it needs OS isolation |
| P4-D1-02 | **Not in this release.** Per-platform isolation spikes (macOS, Linux, Windows native, WSL2) | D1 | P0-D1-03 | todo | Results recorded. Enforcement cells stay Unverified until tests pass | Research only, in [os-isolation.md](docs/architecture/os-isolation.md). The spikes were not run |
| P4-D1-03 | Session state machine and environment and secret scrubbing | D1 | P4-D1-01 | done | Transitions match INTERFACES.md. Scrubbing test passes (SEC-06). No secret values in events | #30, #31. `crates/sentinel-sessions/tests/state_machine.rs` (`every_pair_matches_the_table`), `crates/sentinel-sandbox/tests/env.rs` (`apply_gives_child_only_kept_vars`); #77, `tests/security/tests/sec06_env_and_secrets.rs`; #75, `apps/desktop/src-tauri/tests/audit.rs`. Library only: the app still uses a simulated session and launches nothing |
| P4-D2-01 | **Not in this release.** Session UX: start and stop, state badges, enforcement level labels | D2 | P1-D2-01 | todo | Each state has a distinct label. `enforced` shows only when verified | No session is launched yet, so there is nothing to show |
| P4-D2-02 | **Not in this release.** Permission and failure state UI | D2 | P4-D2-01 | todo | Failed and fail-closed states are shown clearly with the error envelope message | Depends on `P4-D2-01`. Each screen shows its own backend errors |

## P5: Blast Radius and Live Lens

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P5-D1-01 | `calculate_permission_diff` and PermissionGraph builder | D1 | P2-D1-02 | done | Graph matches expected added, removed and unchanged sets in tests | #28. `crates/sentinel-contracts/tests/diff.rs` (`one_added_and_one_removed`, `identical_rules_are_all_unchanged`). In the app: #81 |
| P5-D1-02 | `revoke_permissions` with audit event and session stop | D1 | P5-D1-01, P3-D1-02 | done | Revoked rules deny the next ActionRequest (SEC-08). Audit event written | #76. `apps/desktop/src-tauri/tests/revoke.rs` (`sec08_revoked_rule_denies_the_next_request_with_reason_revoked`, `a_revoke_is_audited_with_ids_only_and_a_whole_revoke_also_logs_the_session_stop`); `crates/sentinel-ipc` authorizer tests |
| P5-D1-03 | Safety drill: judge a fixed attack list against the current contract, and close gaps with deny or ask-first rules | D1 | P2-D1-03 | done | Uses the decision code itself. Runs nothing, opens no approval, writes no decision. Tightening leaves no attack allowed for any template | #94. `crates/sentinel-ipc/src/drill.rs` (`every_template_can_be_tightened_until_no_attack_is_allowed`, `the_drill_changes_nothing_and_ignores_the_outside_content_lock`), `apps/desktop/src-tauri/tests/safety.rs` |
| P5-D1-04 | Rule usage from the audit log, to remove rules the agent never used | D1 | P6-D1-01, P5-D1-02 | done | Counts only allowed decisions of the asked contract | #94. `crates/sentinel-audit/tests/audit.rs` (`rule_usage_counts_allowed_decisions_of_one_contract`), `apps/desktop/src-tauri/tests/safety.rs` (`rule_usage_counts_allowed_hook_requests_and_not_the_drill`) |
| P5-D2-01 | Blast Radius as a list of added, removed and unchanged permissions from the backend `PermissionGraph`. A React Flow graph is a stretch goal | D2 | P1-D2-01 | done | The list shows exactly the backend's nodes and change flags. Keyboard-only navigation works | #71. `apps/desktop/src/components/BlastRadius.test.tsx`. Keyboard: manual run in [STATUS.md](STATUS.md) |
| P5-D2-02 | **Not in this release.** Live Lens summary table (counts of allowed, denied and approval decisions). Charts are a stretch goal | D2 | P3-D2-02 | todo | Counts match the event feed. Colour is not the only signal | Depends on `P3-D2-02`. The evidence report has the counts |
| P5-D2-03 | Screens for the drill, the lock banner and unused rules | D1 | P5-D1-03, P5-D1-04, P3-D1-06 | done | An unknown result never reads as blocked. A failed check never hides the lock. Keyboard only works | #95. `apps/desktop/src/screens/SafetyDrill.test.tsx` (`counts an unknown effect as gets through, never as blocked`), `apps/desktop/src/App.test.tsx` (`keeps the banner when a later check fails, because an error never hides a lock`). Keyboard: manual run in [STATUS.md](STATUS.md) |

## P6: Audit, evidence and AI proposals

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P6-D1-01 | `sentinel-audit`: SQLite event log and paged `get_audit_history` | D1 | P3-D1-02 | done | Pages are stable. Cursor errors return `invalid_argument`. Database is never committed | #27. `crates/sentinel-audit/tests/audit.rs` (`paging_over_120_events_is_stable_and_has_no_duplicates`, `invalid_cursor_is_rejected`), `.gitignore`. In the app: #75, `apps/desktop/src-tauri/tests/audit.rs` |
| P6-D1-02 | `export_evidence_report` with redaction and provenance labels | D1 | P6-D1-01 | done | Export refused unless `redacted` is true. Limitations listed. No secret values in output | #75. `crates/sentinel-audit/tests/report.rs`, `apps/desktop/src-tauri/tests/audit.rs` (planted secret absent from the database files and both formats). Every report the backend builds is redacted. The backend also refuses to write one that is not, but no test covers that refusal, because no report like that can be built today |
| P6-D1-03 | Ollama client for contract proposals, advisory only, loopback endpoint by default. **Required** | D1 | P2-D1-04 | done | A real local model produces a valid proposal that passes `validate_contract` and has `proposalSource: local_model`. Output never changes a decision. Protection works with the model off. Malformed output is rejected | #14, #74. `integrations/ollama/tests/ollama.rs`, against fake servers. Real run by Developer 2 with two models in LM Studio: 3 of 6 task runs gave a valid draft, and the rest were rejected (partn.md R22) |
| P6-D1-04 | **Not in this release.** Optional cloud providers (Anthropic, OpenAI, Gemini) for proposals, keys in the OS keychain | D1 | P6-D1-03 | todo | Off by default. Enabling needs consent. Key never returned, logged, exported or stored outside the keychain (tests grep events, logs and exports). Never used without `engine: cloud_model`. Licence of any keychain or HTTP crate recorded first | Replaced by drafting with the user's own Claude Code or Codex sign-in, which needs no key: #81, `integrations/ai-accounts/tests/accounts.rs` |
| P6-D2-01 | Evidence export and audit history UI | D2 | P1-D2-01 | done | Export shows generated file path. Mock reports carry a visible label | #73. `apps/desktop/src/screens/Evidence.test.tsx` (`exports in the chosen format and shows the path, counts, limitations and provenance as-is`) |
| P6-D2-02 | Local model settings UI using `configure_local_model` | D2 | P1-D2-01 | done | Settings show `advisory` authority and current state. Required | #90. `apps/desktop/src/screens/Settings.test.tsx`. Advisory authority is stated in plain words: "only drafts contracts and never decides" |
| P6-D2-03 | **Not in this release.** Cloud provider settings UI: key entry, consent and clear key. AI accounts replace it. The proposal engine picker is in P2-D2-02 | D2 | P1-D2-01 | todo | The key field is write-only and never shown again. Consent text names the provider and says intent text is sent. Proposals show their `proposalSource` label | - |

## P7: Cross-platform validation and hardening

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P7-D1-01 | **Not in this release.** Enforcement tests per platform, updating TESTING.md matrix | D1 | P4-D1-02 | todo | A cell becomes Verified only with a linked passing test | Needs OS isolation (`P4-D1-02`). Every cell stays Unverified |
| P7-D1-02 | Full security regression suite (SEC-01 to SEC-10) in CI and on native runs | D1 | P7-D1-01 | in-progress | All SEC tests pass. Results linked from TESTING.md | #77 and #94. `tests/security`; SEC-08 is in `apps/desktop/src-tauri/tests/revoke.rs`. Missing: one ignored SEC-05 test that fails (see `P4-D1-01`), and runs on platforms other than macOS and Linux |
| P7-D2-01 | Usability and accessibility testing: keyboard-only, screen reader, reduced motion | D2 | P5-D2-01, P4-D2-02 | todo | Findings recorded with severity. Blocking issues fixed before P8 | Automated accessibility checks run on every screen, and one keyboard-only run is in [STATUS.md](STATUS.md). Missing: screen reader, reduced motion and usability findings |
| P7-D2-02 | Interface refresh: light and dark themes, Status overview, quick navigation, filters | D2 | P1-D2-01 | done | Both themes meet the contrast targets in DESIGN.md. Mock and simulated data stay labelled. No shortcut can approve or change a permission | `apps/desktop/src/theme.test.tsx`, `apps/desktop/src/components/Activity.test.tsx` |

## P8: Demo, docs and submission

| ID | Description | Owner | Depends on | Status | Acceptance criteria | PR |
|----|-------------|-------|------------|--------|---------------------|----|
| P8-D1-01 | Final architecture and threat-model docs, then develop to main release | D1 | P7-D1-02 | in-progress | Docs state only verified capabilities. Release from `develop` to `main` tagged | #78, #96. Missing: the merge, then the tagged release to `main` |
| P8-D2-01 | User guide and demo script | D2 | P7-D2-01 | in-progress | Guide matches the shipped UI. Demo runs from a clean checkout | #96. Missing: Developer 2's review, and a demo run from a clean checkout |
| P8-D2-02 | Submission: demo video (3 minutes or less), screenshots and the Devpost form, due before Dec 27, 2026, 9 AM Pacific | D2 | P7-D2-01, P8-D1-02 | todo | Video shows the problem and the working demo. Both developers listed on Devpost | Screenshots and the diagram are in `docs/images/`. Missing: the video and the form |
| P8-D1-02 | Submission technical content: README, written description (problem, technical approach, how AI is used, impact), architecture diagram | D1 | P7-D1-02 | done | Matches the Devpost requirements in partn.md R6. States only verified capabilities | #79, #96. [docs/submission.md](docs/submission.md), [architecture.png](docs/images/architecture.png) |
