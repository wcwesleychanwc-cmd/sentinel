# Testing

Status: unit, integration and security tests run in CI on every pull request. The Rust tests run on Linux in CI and on macOS by hand. No enforcement is verified on any platform.

## Automated standards

- **Rust:** `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`. New non-trivial logic needs a test in the same PR.
- **TypeScript:** in `apps/desktop`, `npx -y pnpm@12.30.1 run typecheck`, `run lint` and `run test`.
- **Contract tests:** wire-shape tests (`crates/sentinel-types/tests`) pin the Rust types and fixtures. They do not read [INTERFACES.md](INTERFACES.md), apart from its version, so its tables are checked by review.
- **Fixtures:** synthetic only. No real secrets, credentials, personal data, production logs or local databases. Fixtures live in `tests/fixtures`.
- **Determinism:** security decisions are tested with deterministic inputs. Prefer a deterministic test over AI review.

## Security acceptance criteria

Each criterion is a test in `tests/security`. A failing SEC test blocks merge.

| ID | Criterion | Expected result |
|----|-----------|-----------------|
| SEC-01 | Deny by default: no matching allow rule, no approved contract, or no active session | `deny` with `reasonCode` set accordingly |
| SEC-02 | Fail closed: evaluator error, parse failure, timeout or unavailable backend | `deny` or stop. Never `allow` |
| SEC-03 | Bypass attempts: renamed tools, shell wrappers, alternate invocation paths on covered tool paths | Action still reaches authorization and is denied or gated |
| SEC-04 | Path traversal: `../` segments and absolute paths outside the workspace | `deny` |
| SEC-05 | Symlink escape: symlink inside the workspace resolving outside it, including swaps after check | `deny` |
| SEC-06 | Environment and secret exposure: secret variables are not passed to child processes, and secret values never appear in events, audit or reports | Test asserts absence in child environment and all outputs |
| SEC-07 | Approval timeout: pending approval expires | Action denied. Late `resolve_approval` returns `approval_expired` |
| SEC-08 | Revocation: revoked rule applies to the next ActionRequest | `deny` with `reasonCode: revoked` |
| SEC-09 | Mock isolation: mock or simulated data cannot produce `enforced` or `verified: true` | Test asserts both fields are rejected or downgraded |
| SEC-10 | UI cannot decide: no operation accepts a PolicyDecision, capability change or `verified` flag | Test asserts such fields are rejected at the boundary |
| SEC-11 | Outside content: after an allowed web fetch or MCP call, an allowed command or a new site waits for the user until the app clears the lock | Test asserts the command is not allowed without an approval, and that the hook socket cannot clear the lock |

## Security suite

The SEC tests live in the `sentinel-security-tests` crate (`tests/security`) and run with `cargo test --workspace` (or `cargo test -p sentinel-security-tests`). They run the real `sentinel-hook` binary against a real `Authorizer` on a Unix socket with a synthetic default-deny contract, so they are Unix only. Each test names its SEC and threat id in its doc comment, and each group has a positive control so a deny is not the only outcome the harness can produce. **These runs are not platform protection:** nothing here changes the matrix below.

| ID | Suite file (`tests/security/tests/`) | Existing deeper tests |
|----|--------------------------------------|-----------------------|
| SEC-01 | `sec01_deny_by_default.rs` | `crates/sentinel-policy/tests/evaluate.rs` (`sec01_*`, `session_gates`, `contract_gates`) |
| SEC-02 | `sec02_fail_closed.rs` | `integrations/claude-code/tests/hook.rs`, `evaluate.rs` (`sec02_*`) |
| SEC-03 | `sec03_bypass.rs` (tool names, shell wrappers, path tricks, Grep/Glob, WebFetch, MCP, malformed input), `sec03_self_approval.rs` (T19) | `integrations/claude-code/src/mapping.rs`, `crates/sentinel-sandbox/tests/boundary.rs` |
| SEC-04 | `sec04_path_traversal.rs` | `boundary.rs`, `crates/sentinel-ipc/src/authorizer.rs` |
| SEC-05 | `sec05_symlink_escape.rs` (includes: deny rules on symlink names, swap while an approval waits). Swap after check is `#[ignore]`d: known gap until `P4-D1-02` | `boundary.rs` (`symlink_escapes_denied`, `aliases_name_every_link_passed_through`), `authorizer.rs` |
| SEC-06 | `sec06_env_and_secrets.rs` (includes: the pending-approval summary has no secret and shows command text) | `crates/sentinel-sandbox/tests/env.rs`, `crates/sentinel-ipc/tests/dev_server.rs` |
| SEC-07 | `sec07_approval_expiry.rs` | `crates/sentinel-sessions/tests/approvals.rs` |
| SEC-08 | None here: the tests need the app's revoke command | `apps/desktop/src-tauri/tests/revoke.rs`, `crates/sentinel-ipc/src/authorizer.rs`, `crates/sentinel-contracts/tests/revoke.rs` |
| SEC-09 | `sec09_mock_isolation.rs` (the wire types reject a mock or simulated `enforced`/`verified: true` claim, and `verified: true` without `evidenceRef`) | `crates/sentinel-core/tests/status.rs`, `wire.rs` |
| SEC-10 | `sec10_ui_cannot_decide.rs` | `crates/sentinel-types/tests/wire.rs` |
| SEC-11 | `sec11_outside_content.rs` | `crates/sentinel-ipc/src/authorizer.rs` (`outside_content_lock_*`), `apps/desktop/src-tauri/tests/safety.rs` |

Ignored tests are listed, not hidden: `cargo test -p sentinel-security-tests -- --ignored` runs them and they fail today. Set `SENTINEL_TEST_HOOK_BIN` to point the suite at a different hook binary (used to check that the suite catches a hook that exits 0).

## Platform compatibility matrix

A cell changes from Unverified to a result only when a linked test run proves it. Enforcement cells stay Unverified until the enforcement tests in `P7-D1-01` pass on that platform.

| Platform | Build | Unit tests | Enforcement verified |
|----------|-------|------------|----------------------|
| macOS | [Builds in CI](https://github.com/wcwesleychanwc-cmd/sentinel/actions/runs/51197099248) | Pass locally, not in CI | Unverified |
| Linux | [Builds in CI](https://github.com/wcwesleychanwc-cmd/sentinel/actions/runs/51197099248) | Pass in CI (`ci-rust`) | Unverified |
| Windows native | [Builds in CI](https://github.com/wcwesleychanwc-cmd/sentinel/actions/runs/51197099248) | Unverified | Unverified. The hook denies everything |
| Windows WSL2 | Unverified | Unverified | Unverified |

**CI passing is not platform protection.** A CI run shows that code compiles and tests pass on a runner. It does not show that any control is enforced on any platform. Protection claims need the enforcement cell to be verified with a linked passing test.

## Benchmarks

No performance claims are made until a benchmark is published under these rules.

- **Pinned versions:** toolchain, dependencies, OS version and build, and SENTINEL commit.
- **Hardware recorded:** CPU model, cores, RAM, storage type, power state and any virtualization.
- **Runs:** at least 10 measured runs after warm-up. The number of runs is reported with the result.
- **Reporting:** median and 95th percentile, with the spread. Raw results are kept.
- **Publication:** raw results committed as JSON under `tests/performance` (no private paths or hostnames), with the exact command to reproduce. Results from a single run are labelled as such.

## Reporting results

- Test results in a PR description state the command, the commit, and the pass or fail count.
- A passing result from one platform does not verify another platform.
- Limitations and skipped tests are listed, not omitted.
