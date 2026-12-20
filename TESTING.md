# Testing

Status: **Proposed.** No test suite exists yet. Commands below are the intended standard and are pinned in `P0-D1-04`.

## Automated standards

- **Rust:** `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`. New non-trivial logic needs a test in the same PR.
- **TypeScript:** typecheck, lint and unit tests, with exact commands pinned in `P0-D1-04`.
- **Contract tests:** wire-shape tests (`P1-D1-03`) fail when responses drift from [INTERFACES.md](INTERFACES.md).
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

## Platform compatibility matrix

A cell changes from Unverified to a result only when a linked test run proves it. Enforcement cells stay Unverified until the enforcement tests in `P7-D1-01` pass on that platform.

| Platform | Build | Unit tests | Enforcement verified |
|----------|-------|------------|----------------------|
| macOS | Unverified | Unverified | Unverified |
| Linux | Unverified | Unverified | Unverified |
| Windows native | Unverified | Unverified | Unverified |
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
