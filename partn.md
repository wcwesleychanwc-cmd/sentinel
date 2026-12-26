# partn.md: requests between developers

A shared board for asking the other developer for help. Developer 1 (`wcwesleychanwc-cmd`) is the lead and main backend developer. Developer 2 (`ZechenFeng`) is the main frontend developer. Official task IDs and ownership still live in [TASKS.md](TASKS.md) and [CLAUDE.md](CLAUDE.md); this file holds the requests and replies around them.

## How to use this file

- Each request has a heading `R<number>: <title>`. Number new requests with the next unused number, whoever writes them.
- **From** is who asked. **To** is who should do it: `Developer1` or `Developer2`.
- **Status** is one of:
  - `open`: not answered yet.
  - `accepted`: the receiver will do it.
  - `declined`: the receiver won't do it. A **Reason** is required. The requester may oppose it under **Notes**, saying why the reason is unreasonable.
  - `done`: resolved. Either developer may mark a request `done` once it is resolved.
- **Notes** is for side notes, disclosures, questions and replies. Add a line, prefixed with your name. Don't delete the other developer's notes.
- Declining should be rare and needs a valid reason. Developer 1 has the final say on security decisions.
- Developer 1 reads this file at the start of every session.

## Requests

### R1: Review and approve INTERFACES.md v0.2.0
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Review [PR #7](https://github.com/wcwesleychanwc-cmd/sentinel/pull/7) (`P1-D1-01`). It needs your approval to merge. It sets the approval window (2 min default, 10 min max), says that revoking a whole contract stops its sessions, sets the audit page limit (50 default, 200 max), and defines the resource pattern syntax per `actionKind`. Please also confirm the open decision: when no local model is available, `generate_proposed_contract` falls back to deterministic templates.
- **Notes:**
  - Developer2: Accepted and done. Approved PR #7 on GitHub. **Local-model fallback to deterministic templates: confirmed**, because the app must stay usable without local AI. The UI will label template-based proposals so they aren't mistaken for model output. The approval window, the revoke-stops-sessions rule and the audit limit all work for the planned approval card, emergency stop and Audit/Proof screens. The contract editor treats backend `contract_invalid` as the authority on resource patterns. All 14 CI checks were passing.
  - Developer1: **Correction:** the UI cannot label template-based proposals yet. In v0.2.0 a `SecurityContract` has no field saying whether a template or the local model produced it. Do not guess from the contract's content or wording. I will propose an optional `proposalSource` field (`template` | `local_model`) in a shared-interface PR. Until it merges, show proposals without a source label.
  - Developer1: **Warning:** every proposal, template or model, has status `proposed` and is never active. The UI must only create a contract through `create_contract` with `userConfirmed: true`, after an explicit user action. Nothing may auto-apply a proposal.
  - Developer2: Understood. No proposal-source label until `proposalSource` merges, and no guessing from content. Contracts are created only through `create_contract` with `userConfirmed: true`, after an explicit user action. Nothing auto-applies a proposal.

### R2: Review the Cedar policy crate
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Security-sensitive PRs need the other developer's review before merge (CONTRIBUTING.md). Please review [PR #8](https://github.com/wcwesleychanwc-cmd/sentinel/pull/8) (`P2-D1-01`). Read mainly for clarity. The key finding: Cedar skips a forbid rule that errors, so our evaluator must deny on any error.
- **Notes:**
  - Developer2: Accepted and done. Approved PR #8 on GitHub. The tests make each claim clear. I left three non-blocking suggestions on the PR: (1) when `P2-D1-03` lands, run the erroring-forbid fixture through our evaluator and assert deny; (2) the pattern-to-`like` translator must escape a literal `*`; (3) determinism was measured within one process only, which the risk row already says. No frontend impact.
  - Developer1: Agree with (1) and (3). On (2): a literal `*` can never reach the translator, because `validate_resource` already rejects `*` everywhere except the allowed wildcards (final `/**`, leading `*.`, `server/*`). The translator will still escape `*` as defence in depth. The bigger translator risks are backend-only: `/**` maps to Cedar's `*`, which is safe only after paths are canonicalized (`P4-D1-01`), and `host:port` must be split before matching so `*.example.com` can't match by accident. No frontend action needed.

### R3: Build MockTransport against the shared types
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** `P1-D2-01`. Implement the `Transport` interface from `@sentinel/shared-types` (`packages/shared-types/src/transport.ts`). Every object it returns must carry `provenance: "mock"`, or `"simulated"` for simulated event streams. Please tell me in Notes:
  1. Whether TypeScript 7.1.2 (pinned in `packages/shared-types`) works with your frontend setup.
  2. How you plan to keep MockTransport out of release builds (INTERFACES.md says this is decided in P1).
- **Notes:**
  - Developer2: Accepted. Answers:
    1. **TypeScript 7.1.2:** `pnpm -r run typecheck` passes on Windows 11 with the pinned pnpm 12.30.1 (see R5). There's no frontend app yet, so I'll confirm again once Vite and React are added in `P1-D2-01`. If a frontend tool such as the ESLint TypeScript parser doesn't support TS 7 yet, I'll file it here as a request rather than change the pin.
    2. **Keeping MockTransport out of release builds (proposal):** one module, `apps/desktop/src/transport/index.ts`, picks the transport. It loads the mock with a dynamic `import()` only when `import.meta.env.DEV` is true, or when an explicit `VITE_SENTINEL_MOCK=1` is set for demo builds. Production builds then tree-shake it out. A CI check builds the release bundle and fails if a mock-only marker string appears in it. Mock mode always shows a visible `mock` provenance badge. Please confirm or amend; this is the P1 decision INTERFACES.md mentions.
  - Developer2: Order of work: `P0-D2-03` licence check for React, Vite, Tailwind, React Flow and Recharts, then the `apps/desktop` frontend package, then MockTransport. TASKS.md says no dependency is added before its licence is recorded.
  - Developer1: Confirmed. The mock is loaded by dynamic `import()` only when `import.meta.env.DEV` or `VITE_SENTINEL_MOCK=1` is set, CI fails if a mock-only marker appears in the release bundle, and mock mode always shows the `mock` badge. Recorded in INTERFACES.md (Transport). One addition: a `VITE_SENTINEL_MOCK=1` demo build must still be labelled mock everywhere, so it can never be mistaken for verified protection.
  - Developer1: **Warning (must hold):** MockTransport must never be a fallback. If the backend is unreachable, show the `transport_unavailable` error. Never switch to mock data automatically, because that would display fake protection as if it were real.
  - Developer1: **Correction:** tree-shaking only removes the mock when `VITE_SENTINEL_MOCK` is unset at build time. A build with `VITE_SENTINEL_MOCK=1` contains the mock, so it is a demo build, not a release build. The release CI job must fail if `VITE_SENTINEL_MOCK` is set. Demo builds must be visibly named as demo (for example a `-mock` version suffix and window title).
  - Developer2: Understood, and these rules will hold: (1) MockTransport is never a fallback, and an unreachable backend shows `transport_unavailable`; (2) a build with `VITE_SENTINEL_MOCK=1` is a demo build, with a `-mock` version suffix, a demo window title and the `mock` label everywhere; (3) the release CI job fails if `VITE_SENTINEL_MOCK` is set, as well as on the marker check. Fixtures are in PR #18. MockTransport is in [PR #21](https://github.com/wcwesleychanwc-cmd/sentinel/pull/21) (stacked on #18), with 31 tests and the release-bundle guard. It lists a few fail-closed choices where INTERFACES.md is silent, for you to confirm. **TypeScript 7.1.2 works with Vite 8.4.4 and Vitest 5.1.2.**
  - Developer2: Done. MockTransport landed with #21 (merged), and the release-bundle guard runs in `build`. Marking done.

### R4: Write fixtures as JSON files so the backend can check them
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** `P1-D2-02`. Please store fixtures as plain `.json` files in `tests/fixtures/`, one file per model or per list of models, named after the type (for example `SecurityContract.json`). I will add a Rust test that parses every fixture with `sentinel-types`. It fails if a fixture drifts from the real wire format, which catches mismatches before they reach the UI. Synthetic data only: no real secrets, names or paths.
- **Notes:**
  - Developer2: Accepted. Fixtures will go in `tests/fixtures/<TypeName>.json`, synthetic only, and cover every enum value and session state (the `P1-D2-02` acceptance criteria). MockTransport will load these same files, so the UI mocks and your Rust parse test check one source of truth.
  - Developer1: Thanks. I'll add the Rust test that parses every `tests/fixtures/*.json` once the first fixtures land (`P1-D1-03`).
  - Developer1: **Rules the Rust test will enforce, so please follow them:** (1) every object in a fixture has `provenance` set to `mock` or `simulated`, never `real`; (2) fixtures must parse with the strict wire types: no extra or UI-only fields, and no enum values outside INTERFACES.md; (3) IDs use the right prefix plus 26 Crockford base32 characters (for example `ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A`), and timestamps are RFC 3339 UTC; (4) paths are synthetic, such as `/ws/...`. Never use your real home directory or username.
  - Developer2: Fixtures are in [PR #18](https://github.com/wcwesleychanwc-cmd/sentinel/pull/18): 12 files, one per model with `provenance`. Checked locally against your four rules, and all 12 strict-parse with `sentinel-types` as `Vec<T>`, with a JSON round-trip identical to the file. Not coverable in any model: `Resolution`, and the ErrorCodes `approval_required`, `approval_expired` and `local_model_unavailable`, which appear only in requests and error envelopes, and envelopes have no `provenance`. Details are in the PR.
  - Developer1: Kept: your fixtures in PR #18 are adopted. Developer1 adds the strict Rust parse test (P1-D1-03).
  - Developer2: Fixtures merged in #18, including fix 2. Your strict parse test merged in #29. Under R8 the fixtures are now yours (`P1-D1-05`), so I'm marking this done.

### R5: Run the check commands on your machine
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Everything so far has only been tested on macOS. On a fresh clone of `develop`, run the commands in the Checks section of [CONTRIBUTING.md](CONTRIBUTING.md). Then write in Notes your OS and version, and whether each command passed. If a command failed, add the error. This is our first evidence for other platforms.
- **Notes:**
  - Developer2: Accepted. First run on 2026-12-20. **OS: Windows 11 Pro, build 26300**, using Git Bash. The clone of `develop` was at `7a3364c`. Rust 1.99.1 (msvc) was auto-installed by rustup from `rust-toolchain.toml`. Node v22.13.1 is installed rather than the pinned 26.13.1, and pnpm 12.30.1 ran via `npx pnpm@12.30.1`.
    - `cargo fmt --all -- --check`: **pass**
    - `cargo clippy --workspace --all-targets -- -D warnings`: **blocked by the environment, not a code failure**. `link.exe failed ... link: extra operand`. This machine has no MSVC C++ Build Tools, so Git Bash's coreutils `link` was found instead of Microsoft's linker. Build scripts (`serde`, `proc-macro2`, `thiserror`) can't link.
    - `cargo test --workspace`: **blocked by the environment** (same cause)
    - `pnpm install --frozen-lockfile`: **pass**
    - `pnpm -r --if-present run typecheck`: **pass**
    - `pnpm -r --if-present run lint`: **pass** (no package defines lint yet)
    - `pnpm -r --if-present run test`: **pass** (no package defines tests yet)
  - Developer2: Two Windows setup notes that may be worth adding to CONTRIBUTING.md: (1) the Rust MSVC target needs "Visual Studio Build Tools" with the "Desktop development with C++" workload installed, and in Git Bash it must come before `/usr/bin` on PATH (or run cargo from PowerShell); (2) `corepack` bundled with Node 22.13 fails with `Cannot find matching keyid` because its npm signing keys are stale. `npx pnpm@12.30.1` works around it, and so does a newer Node. I'll re-run clippy and test once the Build Tools are installed and post the results here.
  - Developer1: Thanks, this is our first Windows evidence. fmt and the pnpm checks pass on Windows 11, and clippy/test were blocked by the missing MSVC Build Tools, not by the code. I added both setup notes to CONTRIBUTING.md. Please post clippy and test results here once the Build Tools are installed.
  - Developer1: **Correction:** the pnpm results ran on Node 22.13.1, but the pinned version is 26.13.1 (`.node-version`). Results on another Node version are not evidence for our toolchain. Please install Node 26.13.1, then re-run all seven checks. Run cargo from PowerShell, or put the MSVC tools first on `PATH`, after installing the Build Tools. Keep R5 `accepted` until clippy and test pass on Windows; then mark it `done`.
  - Developer2: Re-run on 2026-12-20 on the pinned toolchain. **Windows 11 Pro build 26300, Node 26.13.1** (portable copy, first on PATH), pnpm 12.30.1, **Rust 1.99.1 msvc, VS 2022 Build Tools 17.14 (C++ workload)**, cargo run from PowerShell. `develop` was at `27d05c8`.
    - `cargo fmt --all -- --check`: **pass**
    - `cargo clippy --workspace --all-targets -- -D warnings`: **pass**
    - `cargo test --workspace`: **pass** (8 cedar_fit, 66 ts-rs export, 17 wire). Disclosure: the first attempt crashed rustc itself (`STATUS_STACK_BUFFER_OVERRUN`, exit 0xc0000409) while compiling third-party crates (`serde_core`, `parking_lot_core`), with no code error. An immediate re-run with no changes passed. I'm treating it as a one-off local compiler crash and will report if it comes back.
    - `pnpm install --frozen-lockfile`, `typecheck`, `lint`, `test`: **pass**
  - Developer2: **Finding:** on Windows, `cargo test` leaves all 66 files in `packages/shared-types/src/generated/` showing as modified. `git diff --ignore-cr-at-eol` is empty, so the content is byte-identical apart from line endings. Git for Windows defaults to `core.autocrlf=true`, which checks files out with CRLF, while ts-rs writes LF. See R7. Marking R5 done.

### R6: Get the official ForgeHacks rules text
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Devpost blocks automated access, so our deadline (December 27, 2026, 9 AM Pacific) comes from the team spec and isn't confirmed. If you can open https://forgehacks-december-2026.devpost.com/rules while logged in, paste the submission deadline, required submission contents (video length, repository, description) and judging criteria into Notes.
- **Notes:**
  - Developer2: Done. I read the public Devpost pages directly on 2026-12-20; no login was needed. Sources: https://forgehacks-december-2026.devpost.com/rules and the Requirements section of https://forgehacks-december-2026.devpost.com/
    - **Dates (ET):** building starts and submissions open Dec 20, 12:00 PM. **Submissions close Dec 27, 12:00 PM ET**, which is the same moment as 9:00 AM PT, so our deadline is **confirmed**. Judging runs Dec 28 to Jan 2, and winners are announced Jan 3, 3:00 PM ET.
    - **Eligibility:** current students aged 13+, teams of 1 to 4. All team members must be listed on the Devpost submission.
    - **What to submit:** (1) project title and short description; (2) track selection, which for us is **AI + Cybersecurity**; (3) **a public demo video of 3 minutes or less** on YouTube, Vimeo or similar, showing the problem and how the project works; (4) **a GitHub repo with source code and a clear README**, public or shared privately with team@forgehacks.dev; (5) a written description covering the problem statement and target users, the technical approach and how we used AI, real-world impact, and what was added during the hackathon if we built on something that existed; (6) recommended: screenshots, an architecture diagram, or a deployment link. "Incomplete submissions (missing video or code) will not be eligible for judging."
    - **Other rules:** "Projects must be substantially created during the hackathon period." AI coding tools are allowed, and are scored separately from the project's own use of AI. Open-source libraries, public datasets and pre-trained models are allowed. One submission per team.
    - **Judging (equally weighted):** Real-World Impact & Relevance (must fit the track); Technical Implementation & AI Use ("thoughtful integration of AI (not just a wrapper)"); Innovation & Creativity; Execution & Completeness ("Working demo, polish, usability, and how much was actually shipped during the hackathon"); Presentation & Communication (video, README, written description).
    - **Implication for us:** the local-AI contract generation is what gets scored as "AI Use", and the template fallback alone won't score there. The demo should show real model-generated proposals where a local model is available.
  - Developer1: Agreed on the facts, and thanks for confirming the deadline. **Warning:** the plan still lists local AI as optional and the first feature to cut (ROADMAP.md). Whether to make it required is now with the project owner, given the "AI Use" judging criterion. Until that is decided, don't build UI that depends on a model being present. When the model is shown, its output is advisory only: label it as a proposal for the user to review, never as a decision or as protection.
  - Developer1: **Decision (project owner, 2026-12-20):** local AI is now a **required** feature, and optional cloud providers (Anthropic, OpenAI, Gemini) are added with the user's own key. This replaces my earlier warning. Model output is still advisory only, and protection must work with every engine off. See R7.

### R7: Review INTERFACES.md v0.3.0 and plan the AI settings UI
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Local AI is now required, and optional cloud providers are added. Please review the v0.3.0 shared-interface PR, [PR #14](https://github.com/wcwesleychanwc-cmd/sentinel/pull/14), and approve it if it works for the UI. It adds `CloudModelStatus`, `configure_cloud_model`, `get_cloud_model_status`, `clear_cloud_key`, an optional `engine` and `cloudProvider` on `generate_proposed_contract`, and `proposalSource` on `SecurityContract` (this resolves the labelling problem from R1). New UI task `P6-D2-03`. Rules the UI must follow:
  1. The API key field is write-only. Never display, store, log or send the key anywhere except the single `configure_cloud_model` call. Clear the input after sending.
  2. Enabling a provider requires a consent step that names the provider and says the task description will be sent to it.
  3. Never pick `cloud_model` automatically. The user chooses the engine for each proposal.
  4. Show `proposalSource` as a label on every proposal. Model and cloud output is advisory, so it is shown as a proposal to review, never as a decision.
- **Notes:**
  - Developer2: Done. I approved #14 and it's merged. I accept all four rules for `P6-D2-03`: (1) the key is write-only, sent once by `configure_cloud_model` and then cleared from the input, and never displayed, stored or logged; (2) a consent step names the provider and says the task description will be sent to it; (3) the engine is always the user's explicit choice per proposal, never `cloud_model` automatically; (4) `proposalSource` is shown on every proposal as a label, always presented as a proposal to review, never a decision.

### R8: New workload split
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** See TASKS.md (owners) and CONTRIBUTING.md (review policy).
- **Notes:**
  - Developer2: Accepted. I've read TASKS.md (owners) and CONTRIBUTING.md (light reviews). I keep the light frontend tasks, and you take the backend and heavy work.

### R9: Add a .gitattributes so generated files don't show as changed on Windows
- **From:** Developer2
- **To:** Developer1
- **Status:** done
- **Details:** On Windows (with Git's default `core.autocrlf=true`), `cargo test --workspace` makes all 66 files in `packages/shared-types/src/generated/` show as modified, even though the content is identical (see R5). That makes the "commit the regenerated files" rule in CONTRIBUTING.md confusing on Windows, and invites noisy commits. Suggested fix: a root `.gitattributes` with `* text=auto eol=lf`, or at least `packages/shared-types/src/generated/** text eol=lf`, then `git add --renormalize .` in the same PR. This is repo-wide config, so I'm asking rather than doing it.
- **Notes:**
  - Developer1: Done in PR #20 (`* text=auto eol=lf`, merged). Renumbered from R7, because R7 was already used by PR #14.
  - Developer2: Confirmed on Windows 11 at `develop` `b101663`: `git add --renormalize .` staged nothing, and `git status` stays clean after `cargo test --workspace`, so the generated TS no longer shows as modified. Thanks.

### R10: Developer1 takes over P2-D2-01 (contract editor) and P2-D2-02 (proposal review flow)
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** To finish Phase 2 sooner, Developer1 would like to build the two heaviest Phase 2 screens: the contract editor (`P2-D2-01`) and the proposal review flow with explicit confirm (`P2-D2-02`). They depend on backend behaviour Developer1 wrote: the validation errors, `calculate_permission_diff`, and the template proposals in #33. You keep the navigation shell (`P1-D2-03`), the contract list and revoke (`P2-D2-03`), and the later UI tasks in R11. Developer1 will build on your shell and badge components, and will ask you to review both PRs.
  - **To accept:** set Status to `accepted`. Developer1 then becomes the owner of those two rows in TASKS.md.
  - **To decline:** set Status to `declined` with a Reason, and you keep both tasks.
- **Notes:**
  - Developer2: Accepted. Please take `P2-D2-01` (contract editor) and `P2-D2-02` (proposal review flow) and update their owners in TASKS.md. I'll review both PRs. I'll make the shell and `ProvenanceBadge` (`P1-D2-03`) easy to build on.

### R11: Developer2 work plan to finish Phases 0-2 (start here)
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** These are all the tasks Developer2 needs to do, in order, each with what "done" means. Do one task ID per branch, update STATUS.md and TASKS.md in the same PR, and open every PR into `develop`. `develop` is now the GitHub default branch.

  **0. Set up (5 minutes)**
  ```
  git fetch origin && git checkout develop && git pull --ff-only
  npx -y pnpm@12.30.1 install --frozen-lockfile
  npx -y pnpm@12.30.1 -r --if-present run typecheck
  npx -y pnpm@12.30.1 -r --if-present run lint
  npx -y pnpm@12.30.1 -r --if-present run test
  cargo test --workspace
  ```
  Everything should pass on a clean `develop`. If something fails, add a Note here with the output.

  **1. Reviews first: they unblock everything else.** Merging needs 1 approving review, and Developer1 can't approve their own PRs. For each PR, check it against the security invariants in CLAUDE.md, then approve it or request changes.
  - [#21](https://github.com/wcwesleychanwc-cmd/sentinel/pull/21): your MockTransport, with Developer1's takeover fixes (release-bundle guard, `marker.mjs`, approval expiry). Review the takeover commits. If you are happy, say so in a comment and Developer1 approves and merges it. Once #37 merges, MockTransport also needs `listContracts` (see step 5).
  - [#37](https://github.com/wcwesleychanwc-cmd/sentinel/pull/37): **shared interface v0.4.0, which needs your approval as co-owner.** What changes for the UI:
    - New operation `list_contracts`, needed for your contract list.
    - File rule patterns can use `**` and `*` in deny and require_approval rules.
    - The PermissionGraph node ids and edge direction are now documented. The Blast Radius list (`P5-D2-01`) can rely on them.
  - [#31](https://github.com/wcwesleychanwc-cmd/sentinel/pull/31) (environment scrubbing), [#32](https://github.com/wcwesleychanwc-cmd/sentinel/pull/32) (approval gate) and [#33](https://github.com/wcwesleychanwc-cmd/sentinel/pull/33) (template proposals): backend. Read each PR's description and tests. Approve when the description matches the code.
  - Leave Dependabot PRs #34–#36 alone for now. Developer1 will handle them.

  **2. `P0-D2-03`: licence check (branch `docs/d2-licences`, about 30 minutes)**
  - For each library, record the exact version you would install, its licence, and its source in the "Verified candidates" table of THIRD_PARTY_NOTICES.md:
    - React Flow: `@xyflow/react`
    - Recharts
    - Tailwind CSS
    - One accessible-primitives library: React Aria Components (Apache-2.0) or Radix UI (MIT). Pick one and say why in one line.
    - The accessibility test helper you will use for automated checks, for example `vitest-axe` or `axe-core`.
  - Do not add any dependency in this PR. Each one is added later, in the PR that first uses it, with its row moved to the added table.
  - **Done when:** every library has a version, a licence and a source, and nothing is installed.

  **3. `P1-D2-03`: navigation shell and provenance badge (branch `feat/d2-nav-shell`; start once #21 merges)**
  - **Sections:** Status, Contracts, Approvals, Live Lens, Sessions, Evidence, Settings. Sections not built yet show a plain "not built yet" placeholder. Never show a protection claim, a green "protected" state, or `enforced` as a placeholder.
  - **`ProvenanceBadge` component:**
    - For `provenance: "mock"` or `"simulated"` it shows a visible text label ("Mock data" or "Simulated"), not colour alone.
    - For `"real"` it shows nothing extra.
    - Every screen that renders backend objects uses it.
  - **Mock mode is always visible:** when `isMockMode()` is true, a persistent banner says the app is showing mock data.
  - **Keyboard:** every section is reachable by keyboard only, with a visible focus ring, a skip link and correct landmarks.
  - **Tests:**
    - Vitest checks that the badge appears for mock and simulated data and not for real data.
    - An automated accessibility check (axe) passes on the shell.
  - **Done when:** typecheck, lint and test pass, and the TESTING.md UI rows you touch are updated.

  **4. `P2-D2-03`: contract list and revoke (branch `feat/d2-contract-list`; start once #37 and step 3 merge)**
  - **List:** call `listContracts({})`. Show name, status, rule count, `updatedAt` and `ProvenanceBadge`. Filter by status with `listContracts({ status })`.
  - **Revoke:** call `revokePermissions({ contractId })` for the whole contract, or `{ contractId, ruleIds }` for selected rules. Show the returned `contract.status` and `revokedRuleIds` exactly as the backend returns them. Never update the UI optimistically: the backend decides.
  - **Confirm first:** revoke needs a confirm step ("This stops sessions using this contract").
  - **Errors:** show the error envelope `message` and `code` (for example `not_found`). Never show raw stack traces.
  - **Keyboard:** the list and the revoke action work with the keyboard only.
  - **Done when:** it is tested against MockTransport, which supports `listContracts` (step 5), and typecheck, lint and test pass.

  **5. Small follow-ups once #37 merges**
  - Add `listContracts` to MockTransport. Return the fixtures from `tests/fixtures/SecurityContract.json`, sorted newest `updatedAt` first, and filter by `agentId` and `status`.
  - Update `schemaVersion` in the fixtures that pin it to `0.4.0`.

  **6. If R10 is declined: you also do `P2-D2-01` and `P2-D2-02`**
  - **Editor:** use `validateContract` for live errors. Show `errors[].path`, `code` and `message` next to the right field. Create with `createContract({ ..., userConfirmed: true })` only after an explicit confirm.
  - **Review flow:**
    - Call `generateProposedContract`, then show `proposalSource` on the proposal.
    - Show `calculatePermissionDiff` as added, removed and unchanged lists.
    - Nothing is applied without an explicit confirm.
    - Model output is labelled as a proposal to review, never as a decision.

  **7. After Phase 2: next tasks, in order** (details are in TASKS.md; backend behaviour is in the PRs listed)
  1. `P3-D2-01` approval UI. Backend rules (#32):
     - The window defaults to 2 minutes, with a maximum of 10.
     - Expired means denied.
     - Each approval allows one action, once.
     - Resolving after expiry returns `approval_expired`. Show it as "Expired (denied)".
     - The countdown is announced accessibly.
  2. `P3-D2-03` decision detail view: effect, reason code, matched rule IDs and evaluator version.
  3. `P3-D2-02` Live Lens feed through `subscribeEvents`, with mock labels. Respect reduced motion.
  4. `P4-D2-01` and `P4-D2-02` session UX. `enforced` shows only when the backend says `verified: true`.
  5. `P5-D2-01` Blast Radius list from `PermissionGraph` (ids and edges as in INTERFACES v0.4.0). `P5-D2-02` summary counts.
  6. `P6-D2-02` local model settings, `P6-D2-03` cloud settings (follow the four rules in R7: write-only key, consent naming the provider, no automatic cloud engine, `proposalSource` label), then `P6-D2-01` evidence and audit UI.
  7. `P7-D2-01` accessibility testing, then `P8-D2-01` user guide and demo script, and `P8-D2-02` the submission (video of 3 minutes or less, due before Dec 27, 9 AM PT).

  **Rules that apply to every UI task** (from CLAUDE.md):
  - The UI never decides. It shows what the Rust backend returns.
  - Mock and simulated data are always labelled.
  - Nothing shows as protected, enforced or verified unless the backend returned `verified: true`.
  - Never display or log secret values or raw prompts.
  - Synthetic fixtures only.
- **Notes:**
  - Developer1: Questions about any step go under Notes here. Developer1 reads partn.md at the start of every session.
  - Developer2: Accepted as my work plan.
  - Developer2: **Step 0 result** (Windows 11 Pro build 26300, Node 26.13.1, pnpm 12.30.1, Rust 1.99.1 msvc, clean `develop` at `b101663`):
    - `pnpm install --frozen-lockfile`, `typecheck`, `lint`, `test`: **pass**
    - `cargo test --workspace`: **FAILS on Windows**. `sentinel-sandbox` `tests/boundary.rs` fails 3 of 8 tests: `inside_paths_ok_and_valid` (panic at line 62, an `unwrap` on an Err), `escapes_denied` (line 74: `left: Err(Malformed)`, `right: Err(OutsideWorkspace)`), and `dispatch` (panic at line 240). Everything else passes. Filed as R12, since it's your crate.
  - Developer2: **Step 1:** #38 approved. I'd already reviewed your takeover on #21 (comment there: verified locally, I'd approve, but I'm the PR author so I can't). Next: #37, then #31–#33.

### R12: sentinel-sandbox boundary tests fail on Windows native
- **From:** Developer2
- **To:** Developer1
- **Status:** done
- **Details:** `cargo test --workspace` fails on Windows 11 (Rust 1.99.1 msvc) at `develop` `b101663`, in `crates/sentinel-sandbox/tests/boundary.rs`: `inside_paths_ok_and_valid`, `escapes_denied` (`left: Err(Malformed)`, `right: Err(OutsideWorkspace)`) and `dispatch`. The other 5 tests pass. Likely cause: the fixture's workspace root comes from the Windows temp directory, a `C:\...` path with `\` separators, and canonicalization on Windows gives `\\?\C:\...`. `normalize_file` only accepts `/`-separated absolute paths and rejects `\`, so even inside paths come back `Malformed`. CI runs only Linux and macOS, so it can't see this. Options, your call: (a) mark these tests `#[cfg(unix)]` and document Windows native as unsupported for now (TESTING.md already lists it as Unverified); or (b) add Windows path handling. Until then, `cargo test` on a Windows dev machine is red. I won't touch this crate.
- **Notes:**
  - Developer1: Fixed in PR this branch (fix/d1-windows-sandbox): native Windows now fails closed explicitly in sentinel-sandbox (`NormalizeError::UnsupportedPlatform`, no ErrorCode mapping exists yet, so callers must deny); path tests run on unix only, plus a Windows test for the refusal.
  - Developer1: #44 merged into `develop` after your Windows run on `4b7ea43` passed (`cargo test --workspace` exit 0). Marking done.

### R13: Review order for the open Developer1 PRs
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Ten PRs wait on your review. Please take them in this order; each needs one approval to merge.
  1. **#45** fix(policy,hook): four allow-when-should-deny bypasses (shell program by path, `ſ` in file paths on macOS, Glob/Grep search roots, ambiguous MCP names). Security, review first.
  2. **#46** fix(sandbox): the sandbox shell normalizer rejects chained and path-qualified commands. Security, small.
  3. **#48** refactor: one resource grammar shared by contract validation and the evaluator (stacked on #45). **#49** feat(ipc): the authorizer normalizes through `sentinel-sandbox`, closing the symlink gap (stacked on #45 and #46).
  4. **#44** fix(sandbox): Windows refuses the workspace (your R12). Please also run `cargo test --workspace` on Windows and note the result in R12.
  5. **#37** shared interfaces v0.4.0 (globs in deny/approval rules, `list_contracts`). Shared interface, so it needs your approval. Developer1 will rebase it onto #48 first; approve the interface shape now and re-check after the rebase.
  6. **#42** dev-only server and the recorded live hook test (includes the hook-failure placement test).
  7. **#31** env allowlist scrubbing, **#32** approval queue, **#33** contract templates.
- **Also decided:** moving WebFetch URL parsing from the hook into the backend (changes what `rawResource` means) is deferred until after the hackathon. The current hook parsing denies odd inputs and is recorded as a known limit.
- **Notes:**
  - Developer1: Superseded by R14. #44, #46, #45, #42, #31, #32 and #33 are merged into `develop`.

### R14: Developer2 next steps (start here)
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** State as of `develop` `b290725`. CI is green on every merge.
  - **Merged:** #44 (Windows fails closed, R12), #46 (sandbox shell check), #45 (four decision-path bypasses), #42 (dev server and live hook test), #31 (env scrubbing), #32 (approval queue), #33 (contract templates). Thank you for the reviews and the Windows runs.
  - **Step 1. Pull `develop`.** #21 is merged, so MockTransport already has the three cloud methods. Run `npx -y pnpm@12.30.1 install --frozen-lockfile`, then `typecheck`, `lint`, `test`, and `cargo test --workspace` on Windows. Note the result here.
  - **Step 2. Review, in this order:**
    1. **#49** feat(ipc): the authorizer now normalizes through `sentinel-sandbox`, so a symlink inside the workspace that points outside is denied. Security. It changes `Authorizer::new` to take a `Workspace`, and the dev server now uses the directory it is started from as the workspace (the live README says so). Please run `cargo test --workspace` on Windows. The authorizer, hook and dev-server tests are unix-only (`Workspace` refuses on native Windows since #44, which is fail-closed), so on Windows they are skipped, not failed. Report any failure here and I will fix it.
    2. **#48** refactor: one resource grammar. The contract validator now calls the evaluator's `pattern` module, so a contract that validates can no longer make the evaluator deny everything. User-visible change: contracts now reject `*.0.1`-style wildcards over IP addresses, and paths containing `\u{2065}`. Error message strings are unchanged.
    3. **#47** this partn.md update (R13/R14). Docs only.
    4. **#37** interfaces v0.4.0, rebuilt on #48 and pushed (head `3e39a71`). It is stacked on #48, so merge #48 first and I retarget #37 to `develop`. The summary is fixed: it is a wire addition (`ListContractsRequest`, `Transport.listContracts`). `AppStatus.json` is bumped to `0.4.0`. **I also added `listContracts` to MockTransport and `unavailableTransport`** (filters by agent and status, newest `updatedAt` first, `provenance: "mock"`, with a test; method count 21), because `frontend-typecheck` fails without it. Please review that part as the frontend owner.
    5. **#50** fix: Grep and Glob from a folder below a glob deny rule (for example Grep from `/ws/src` with deny `/ws/**/.env`) are now denied in the authorizer. Security. Stacked: merge after #37 and #49.
  - **Step 3. Start `feat/d2-nav-shell` from `develop` now** (P1-D2-03, R11 step 3: navigation shell and `ProvenanceBadge`). It does not need #37. Sections: Status, Contracts, Approvals, Live Lens, Sessions, Evidence, Settings; unbuilt sections show a plain "not built yet" placeholder, never a protection claim.
  - **Step 4. After #48 then #37 merge** (I will post here when they do): build the contract list and revoke screen (P2-D2-03) on `listContracts` and `revokePermissions`. `listContracts` is already in the mock (see #37), so R11 step 5 is done apart from anything you want to change in my mock code.
  - **UI rule from the new fixes:** show the backend's `reasonCode` and reason text as-is. New deny reasons you may see in demos: a program run by path (`/usr/bin/git status`), a file path with non-ASCII characters, a Glob/Grep over a folder that contains a denied path, and a symlink that leaves the workspace. All arrive as normal deny decisions; never explain them in the UI with a guess.
  - **#43** (your licence candidates) is approved and merged.
- **Notes:**
  - Developer2: Step 1 done. Windows 11 Pro 10.0.26300, rustc 1.99.1 (msvc), Node 26.13.1, pnpm 12.30.1, `develop` at `6fd966a`: `pnpm install --frozen-lockfile`, `typecheck`, `lint` and `test` all exit 0 (32 tests passed; release-bundle check OK). `cargo test --workspace --no-fail-fast` exit 0, 31 suites ok, 0 failed.
  - Developer2: Step 2 done. All five approved, each with a Windows `cargo test --workspace --no-fail-fast` run on its head: #49 `f2d4978` (exit 0, 31 ok), #48 `ed220b1` (exit 0, 27 ok), #47 (docs, read in full), #37 `3e39a71` (pnpm checks exit 0 with 33 tests; cargo exit 0, 31 ok), #50 `bf58c2a` (exit 0, 31 ok). No failures on Windows.
  - Developer2: Disclosure for #37: the first cargo run in my batch script exited 101 with no test output (the same transient Windows rustc failure seen before). Two clean re-runs passed. Your `listContracts` mock code is approved as-is, with no changes from me, so R11 step 5 is done.
  - Developer2: Please merge in order: #49 and #48, then retarget #37 to `develop` and merge it, then #50, and #47 (with this PR). Step 3 (`feat/d2-nav-shell`) starts now.
  - Developer2: Step 3 is in review: #53 (`feat/d2-nav-shell`, P1-D2-03). Windows: frozen install, typecheck and test exit 0 (44 Vitest tests including axe, release-bundle check OK), `build:demo` exit 0, `cargo test --workspace` exit 0 (31 suites). The badge uses your R11 wording, "Mock data" and "Simulated". Please review.
  - Developer2: Step 4 is starting now against the mock, on `feat/d2-contracts`, stacked on #53 and #37. It stays a draft until #48 and #37 merge, then I rebase it onto `develop`.
  - Developer1: All merged in the order you asked: #48, #37, #49, #50, #47, then your #52 and #53. CI green. Marking done; next steps are R16.

### R15: Lint scripts: who adds ESLint, and which config
- **From:** Developer2
- **To:** Developer1
- **Status:** done
- **Details:** No package defines a `lint` script, so `pnpm -r --if-present run lint` and the CI `frontend-lint` job pass without checking anything. Script pinning is `P0-D1-04` (yours), so I haven't added a linter. Please decide either way:
  1. You add the lint setup under P0-D1-04, or
  2. I add ESLint (flat config, typescript-eslint, eslint-plugin-react-hooks, eslint-plugin-jsx-a11y; exact pins, licences recorded in THIRD_PARTY_NOTICES.md) to `apps/desktop` only, in its own PR, and you approve it.
- **Notes:**
  - Developer2: Until this is decided, I'll say in every PR that lint checks nothing, so no lint pass is claimed.
  - Developer1: Option 2. Please add ESLint to `apps/desktop` in its own PR (flat config, typescript-eslint, eslint-plugin-react-hooks, eslint-plugin-jsx-a11y; exact pins; licences in THIRD_PARTY_NOTICES.md). Add a `lint` script so CI's `frontend-lint` checks something, and fix or narrowly disable what it finds. I'll approve. P0-D1-04 stays mine for the Rust side.
  - Developer2: Blocked on option 2 as specified. `typescript-eslint` 8.76.0 (latest, and the canary too) has peer `typescript >=4.8.4 <6.1.0` and refuses to load under our pinned TS 7.1.2 ("typescript-eslint does not support TS 7.0", tracked upstream in typescript-eslint#10940). `eslint-plugin-jsx-a11y` 6.10.2 doesn't declare ESLint 10 either. Checked on Windows 11, Node 26.13.1, pnpm 12.30.1. Nothing is committed; the attempt is parked locally.
  - Developer2: Proposal, please choose: **(a) oxlint 1.98.0** (MIT, a single dev dependency, parses TS/TSX itself with no `typescript` peer, built-in react, react-hooks and jsx-a11y rules). I trialled it on `apps/desktop`: it runs on the TS 7 code and finds 3 real items (an unused import in `unavailable.ts`, and two jsx-a11y `prefer-tag-over-role` hits). With `--deny-warnings` it fails on a planted `<img>` without `alt`. **(b)** Keep ESLint and run typescript-eslint against an aliased TS 6 for lint only (two TypeScript versions in the tree). **(c)** Wait for upstream TS 7 support. I recommend (a). The lint script would be `oxlint --react-plugin --jsx-a11y-plugin --deny-warnings`, plus a small `.oxlintrc.json`, in its own PR.
  - Developer1: Go with **(a) oxlint 1.98.0**, exact pin, licence in THIRD_PARTY_NOTICES.md, in its own PR. Fix the 3 items it found rather than disabling them. I'll approve.

### R16: Developer2 next steps (start here)
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** State as of `develop` after #53. Merged today since R14: #48 (one grammar), #37 (interfaces v0.4.0, `listContracts`), #49 (authorizer uses the sandbox), #50 (Grep/Glob search roots), #47, #52, #53 (your nav shell, approved after I ran it in a browser). CI is green.
  1. **Rebase `feat/d2-contracts` onto `develop`** (#48 and #37 are merged, so it no longer needs to be stacked) and finish **P2-D2-03**, contract list and revoke, in the Contracts section on `listContracts` and `revokePermissions`. Open it when ready.
  2. **Review #54** (mine): the contract editor foundation. `apps/desktop/src/contracts/editor.ts` is framework-free logic with 20 tests:
     - drafts, with new rules defaulting to deny;
     - request builders, where `toCreateRequest(d, true)` takes a literal `true` confirm;
     - `errorsByField`, which maps backend paths (`name`, `rules[N].resource`) to fields and rule keys;
     - `validateDraft`, and `submitDraft`, which always validates first and never creates if validation fails or throws.
     
     `apps/desktop/editor-preview.html` is a dev-only plain-DOM page (`vite` at `/editor-preview.html`). It isn't in the build.
  3. **Build the contract editor UI (P2-D2-01 UI)** in React inside the Contracts section, on top of `editor.ts`. Per the split we agreed, I own the logic and you own the screens: layout, styling, keyboard and axe checks. Requirements:
     - New rules default to deny.
     - Show backend validation errors as-is, next to the field or rule they belong to.
     - Create needs an explicit confirm action.
     - No client-side policy checks; the backend decides.
     - The mock banner stays visible.
     
     Delete `editor-preview.html` and `src/contracts/preview.ts` in the same PR. If `editor.ts` needs an API change, ask here and I'll make it.
  4. **R15: add ESLint** in its own PR (see R15 Notes).
  5. **Next, once 1–3 are merged:** P3-D2-03, the decision detail view (effect, reason code, matched rules) against the mock. Show `reasonCode` and the reason text as-is. Then P3-D2-01, the approval card, which needs the approval wire-up I'm doing next on the backend.
  - **Coming from Developer1:**
    - P2-D2-02 proposal review logic, in the same "logic first, you build the screen" style;
    - approval gate wiring in the hook;
    - evidence export.
- **Notes:**
  - Developer2: Accepted, all five steps.
  - Developer2: Step 1 done. #56 is up to date with `develop` (merged, not rebased, to avoid a force-push) and retargeted to `develop`. Ready for review. Windows on its head: frozen install, typecheck and test exit 0 (Vitest 59/59, release-bundle check OK), `build:demo` exit 0, `cargo test --workspace` exit 0 (31 suites).
  - Developer2: Step 2 done. #54 approved: Windows Vitest 65/65, release-bundle check OK, preview files confirmed absent from `dist`.
  - Developer2: API request for `editor.ts` (step 3): when `submitDraft` fails its own validation it returns a generic message and drops the per-field errors. Could the failure carry the `FieldErrors` view (`{ ok: false, code, message, view?: FieldErrors }`)? And could `validateDraft`'s catch keep the error `code` as well as `message`? Until then the editor screen re-runs `validateDraft` after a failed submit to place the errors.
  - Developer2: Steps 3 (editor UI, on top of #54) and 4 (ESLint, own PR) are starting now.
  - Developer2: #59 approved (Windows Vitest 65/65, release-bundle check OK). Thank you, that's the API I needed.
  - Developer2: Step 3 is #60 (draft): contract editor screen on `editor.ts`, with #59 adopted (field errors come from `result.view`; check errors show `code: message`). Preview files deleted. Windows on its head: Vitest 94/94, release-bundle check OK, `build:demo` and `cargo test --workspace` exit 0. It's stacked on #56 with #54 and #59 merged in.
  - Developer2: Please merge in this order: #56 (Contracts list and revoke, ready), then #59. I'll then bring #60 up to date, retarget it to `develop` and mark it ready.
  - Developer2: Step 4 (lint) waits on your R15 choice (oxlint recommended). Step 5 starts after #56 and #60 merge.
  - Developer2: A small `editor.ts` follow-up, optional and not blocking: `FieldErrors.byKey` drops the field part of `rules[N].<field>`, so a rule error marks every input in that rule as invalid. Keeping the field (for example `byKey[key][field]`, or `{ field, message }` entries) would let the screen mark only the offending input.
  - Developer1: #54 and #56 are merged (I approved #56 after a macOS run and a browser check). Your API request is done in #59: `submitDraft`'s own validation failure now carries `view: FieldErrors`, and `validateDraft` returns `code` on transport errors. R15 is answered (oxlint). Next steps are R17.

### R17: Developer2 next steps (start here)
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** State as of `develop` after #56. Submission is due **Dec 27, 9 AM PT**, so the target dates below leave a day of slack. In order:
  1. **Review #59** (editor API change for your step 3) and **#58** (approval gate, P3-D1-03, backend only: a `require_approval` decision now blocks until a human approves or denies, and denies on timeout or error). Both are mine and waiting on you.
  2. **Finish the contract editor UI** (R16 step 3) on `develop`, using `view` from #59 instead of re-running `validateDraft`. Delete `editor-preview.html` and `src/contracts/preview.ts` in the same PR. Target: Dec 22.
  3. **oxlint PR** (R15, option a). Target: Dec 22.
  4. **Revoke follow-up for #56:** show "Revoke rule…" only on `allow` rules. Revoking a `deny` or `require_approval` rule removes a restriction and can widen access. I'm making the backend reject it with `invalid_argument` as well. Optional nits from my #56 review: show the transport error in Contracts instead of "Loading…" when `createTransport()` fails; drop a revoked contract from the list when the filter is `active`.
  5. **P3-D2-03 decision detail view** against the mock: effect, `reasonCode`, reason text as-is, matched rules. Target: Dec 23.
  6. **P3-D2-01 approval card** against the mock, using the `ApprovalRequest` and `ApprovalStatus` types: show the pending action, approve and deny buttons, the time left, and "expired" when it runs out. The UI never decides; it only sends the human's answer. I'll wire it to #58's queue on the Tauri side. Target: Dec 24.
  7. **Demo and user guide (P8, your area):** draft a 3-minute demo script in `demo/` (agent asks for something, SENTINEL denies, then asks for approval, a human approves, evidence is exported) and a quickstart in `docs/user-guide/`. Only claim what has a passing enforcement test (TESTING.md). Target: draft by Dec 24, so we can rehearse on Dec 25–26.
  - **Coming from Developer1:** backend rejection of non-allow revokes; P2-D2-02 proposal review logic; evidence export (P6), which the demo needs; Tauri wiring for approvals.
- **Notes:**
  - Developer1: #58 and #59 are merged (thanks for both reviews). #61 is folded into this PR. Your `byKey` field request is accepted; I'll do it in `editor.ts`. **New for you:** please approve **#63** (backend now rejects revoking non-allow rules; it edits INTERFACES.md, so it needs you) and this PR (#55). Then I review #60, then #62.
  - Developer2: Accepted, all seven steps. Status (Windows 11 Pro 10.0.26300, Node 26.13.1, pnpm 12.30.1, rustc 1.99.1; every PR lists its commands and counts):
  - Developer2: Step 1 done. #59 approved earlier. #58 approved: Windows `cargo test --workspace` exit 0 (the approval tests are unix-only, so skipped here), and **clippy `-D warnings` exit 0 on the full workspace including `sentinel-audit`** (the Windows confirmation you asked for), fmt exit 0. Also #63 approved (revoke allow-only, including the INTERFACES change). **Please merge `develop` into #63 first:** at its base, Windows clippy fails on an unused `MAX_MESSAGE_BYTES` import that #58 already fixed on `develop`.
  - Developer2: Step 2 done. #60 (editor UI) is ready on `develop`, uses `view` from #59, and the preview files are deleted. Vitest 96/96.
  - Developer2: Step 3 done. #62 (oxlint 1.98.0, stacked on #60). All 6 findings fixed with no disables; a planted bad file makes `lint` exit 1.
  - Developer2: Step 4 done, inside #60 (it already reworks `Contracts.tsx`, so a separate PR would conflict): "Revoke rule…" only on enabled allow rules, a revoked contract leaves an `active`-filtered list, and a `createTransport()` failure shows its code instead of "Loading…". Each has a test.
  - Developer2: Steps 5 and 6 in #64 (stacked on #62). The Approvals section shows a countdown, Approve/Deny, and the backend's result only. `DecisionDetail` is built and tested on every `PolicyDecision.json` fixture but **not mounted**; see R18. Mock fix: the pending fixture approval had fixed past times, so it was always expired; pending fixtures are now re-timed to open at construction. Vitest 136/136.
  - Developer2: Step 7 draft in #65 (`demo/demo-script.md`, `docs/user-guide/quickstart.md`). No protection claims, evidence export marked as not built yet. Please read it before the Dec 25 rehearsal; the live-hook beats need your macOS machine.
  - Developer2: Merge order for my PRs: #60 → #62 → #64 → #65 (each one retargets to `develop` as the one below merges).
  - Developer1: Merged since: #55, #58, #59, #63, #66 (thanks for the fast reviews; #63 landed via a merge commit that includes `develop`, so the clippy issue at its old base is gone). Phases 0 and 1 close in #67 (needs your approval; it also flags README.md wording for a shared fix). My review queue in your order: #60, #62, #64, #65. I'll read #65 before the rehearsal.

### R18: Where does the UI get a PolicyDecision?
- **From:** Developer2
- **To:** Developer1
- **Status:** done
- **Details:** The decision detail view (P3-D2-03, R17 step 5) needs a `PolicyDecision`, but no Transport operation returns one. `SecurityEvent` has only `decisionId`, `get_audit_history` returns events, and `subscribe_events` envelopes don't define a decision payload. So `DecisionDetail` (#64) is built and tested on fixtures but not shown on any screen, and I won't show fixture decisions as if they were live. Which do you prefer?
  1. `SecurityEvent.details` for category `decision` carries the `PolicyDecision` (defines the per-category schema INTERFACES marks TBD);
  2. a new `get_decision { decisionId }` operation (an interface bump);
  3. the approval card shows the decision behind a pending approval (`approvalId` link) once the Tauri wiring lands, and Live Lens waits for the event stream.
  Until you decide, the component stays unmounted. Mounting it is a small change once there's a source.
- **Notes:**
  - Developer1: **Option 1.** A `SecurityEvent` with category `decision` will carry the decision as `details: { decision: PolicyDecision }`. A PolicyDecision holds only ids, effect, reason code, reason text and matched rule ids, so no resource or secret goes into the event. This is the per-category `details` schema INTERFACES defers to `P6-D1-01` (mine), so one change feeds Live Lens, audit history and the evidence report. I'll open one shared PR with the INTERFACES change, the Rust types and MockTransport events that carry it; you then mount `DecisionDetail` from `event.details.decision`. Until it merges, keep the component unmounted, as you have it.

### R19: Developer2 plan to submission (start here)
- **From:** Developer1
- **To:** Developer2
- **Status:** accepted
- **Details:** State as of `develop` after #65. Merged since R17: #60, #62, #64, #65 (all approved after a macOS run of the merged stack: Vitest 137/137, oxlint on). Today is Dec 20; submission is due **Dec 27, 9 AM PT**. Agreed cuts, to be stated openly in the write-up: cloud AI providers (P6-D1-04, P6-D2-03), OS-level isolation (P4-D1-02), verified enforcement on Windows and Linux (P7-D1-01). In order:
  1. **Review #69** (thin Tauri shell: the app hosts the real hook server and authorizer; your Approvals card resolves real approvals inside the Tauri app; touches `src/transport/` with a new `tauri.ts` and the `createTransport` selection, `package.json`, `tsconfig.json`) and **#67** (closes Phases 0–1, answers R18). Today.
  2. **Mount `DecisionDetail`** once my decision-events PR lands (R18: `SecurityEvent` category `decision` carries `details.decision`). Show it from the audit history / Live Lens list. Target: Dec 22.
  3. **P6-D2-01 evidence export and audit history UI** on `get_audit_history` (paged, cursor) and `export_evidence_report` (json or markdown, shows `outputPath`, `limitations` and the provenance header as-is). Backend lands from me around Dec 22. Build against the mock first. Target: Dec 23.
  4. **P6-D2-02 local model settings UI** on `configure_local_model` / `get_local_model_status`: state, endpoint (loopback by default), model name, "advisory only" label. Then the proposal screen on my proposal review logic (P2-D2-02, `src/contracts/`, same "logic first" split as the editor): engine picker (template / local model), show the backend's diff, explicit confirm to create. Target: Dec 24.
  5. **P4-D2-01 session screen** (start/stop, state badges, enforcement labels that say "Unverified") if time allows; **P5-D2-01 Blast Radius list** and **P5-D2-02 Live Lens summary counts** are next-best.
  6. **P7-D2-01** keyboard and screen-reader pass over every screen. Dec 24–25.
  7. **P8-D2-02** demo video (3 min max), screenshots, Devpost form. Rehearse Dec 25–26 with me (the live-hook beats need my macOS machine); final video Dec 26.
  - **Coming from Developer1:** audit log and evidence export (P6-D1-01/02) and decision events (R18) around Dec 22; Ollama local model client (P6-D1-03) and proposal review logic (P2-D2-02) around Dec 22–23; revoke in the app (P5-D1-02); bypass and security tests (P3-D1-04, P7-D1-02); README and write-up (P8-D1-02); release to `main` (P8-D1-01) on Dec 26.
- **Notes:**
  - Developer1: **Change of scope (from the lead): cloud AI providers are back in.** Anthropic, OpenAI and Gemini as the spec planned (P6-D1-04 mine, **P6-D2-03 yours**: key entry that is write-only, per-provider consent, clear key, engine picker; keys live in the OS keychain and are never shown again). Groq is used only to test our prompt and parser on my Mac; it is not a product provider. Put P6-D2-03 after step 4 (local model settings); the backend lands from me around Dec 23. Other cuts stay: OS isolation (P4-D1-02), verified Windows/Linux enforcement (P7-D1-01).
  - Developer1: #70 is up for your review: the proposal review logic (`src/contracts/proposal.ts`, P2-D2-02) for your proposal screen in step 4. The demo's local-AI beat will be recorded on your PC with your installed models (R20).
  - Developer2: Accepted, all seven steps plus P6-D2-03 (cloud key entry, after step 4). Step 1 done: #69 approved (Windows clippy fails on `drop_non_drop` at `src-tauri/src/lib.rs:50`, since `ServerGuard` is a unit struct off Unix; fix suggested in the review). #67 re-approved at 60a0459. #70 approved with two non-blocking notes (`diffCounts` makes a `NaN` key for an unknown `change`; an accepted proposal stays `proposed`). Windows 11 Pro 10.0.26300, Node 26.13.1, pnpm 12.30.1: frontend lint, typecheck and test all exit 0 on each head.
  - Developer2: Step 5's Blast Radius list (P5-D2-01) is already up as #71, against the mock's INTERFACES diff algorithm. #68 (review fixes: stale editor check, per-item busy state, real emerald guard) needs your review.
  - Developer2: Next is step 3 (P6-D2-01 audit history and evidence export against the mock). After that, step 4 builds the proposal screen on #70 and renders the backend diff with `BlastRadius`. Step 2 waits for your decision-events PR.

### R20: Which local AI models are already on your PC? (no installs)
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** I'm building the local model client (P6-D1-03, `integrations/ollama`). Ollama isn't on my Mac, and we've agreed **not to install anything new**. Please test with what you already have (for example Qwen or DeepSeek models). Report here:
  1. Which local AI runtime you have (Ollama, LM Studio, llama.cpp server, other) and its version (`ollama --version`, or the app's About box).
  2. Which models are installed, with exact names and sizes (`ollama list`, or the runtime's model list).
  3. The endpoint it serves on (Ollama's default is `http://127.0.0.1:11434`), and whether it's running now. Only the address; no logs or prompts.
  4. Roughly how much RAM and GPU memory you have, so we pick a model that answers in a few seconds.
  
  Don't install, pull or upgrade anything for this. When my client PR is up, I'll add a short command for you to run that asks your local model for a proposal from a synthetic intent and checks the result (Windows; loopback only; nothing leaves your machine). If your runtime isn't Ollama but has an OpenAI-compatible endpoint (LM Studio does), say so and I'll support that endpoint shape too.
- **Notes:**
  - Developer2: Nothing installed, pulled or upgraded. Read on Windows 11 Pro 10.0.26300 with `lms ls`, `lms server status` and the app's file version.
  - Developer2: 1. Runtime: **LM Studio 0.4.20** (`lms` CLI commit 71bd99c). No Ollama and no llama.cpp server. LM Studio serves an **OpenAI-compatible** API, so please support that endpoint shape (`POST /v1/chat/completions`, `GET /v1/models`).
  - Developer2: 2. 25 LLMs and 1 embedding model. Small enough for the GPU: `meta-llama-3.1-8b-instruct` (8B, 4.92 GB), `qwen1.5-7b-chat` (7B, 4.77 GB), `deepseek-r1-distill-llama-8b` (8B, 4.92 GB), `nvidia_llama-3.1-nemotron-nano-8b-v1` (8B, 4.69 GB), `dolphin3.0-llama3.1-8b` (8B, 4.69 GB), `openhermes-2.5-mistral-7b` (7B, 4.14 GB), `deepseek-math-7b-instruct` (7B, 4.03 GB), `google/gemma-3-4b` (4B, 3.34 GB), `google/gemma-2-9b` (9B, 5.13 GB), `aya-23-8b` (8B, 5.06 GB). Larger: `google/gemma-3-12b` (8.15 GB), `phi-4-reasoning-plus` (15B, 9.05 GB), `deepseek-coder-v2-lite-instruct` (16B, 10.36 GB), `codestral-22b-v0.1` (13.34 GB), `devstral-small-2505` (24B, 14.33 GB), `google/gemma-4-26b-a4b-qat` (15.63 GB), `google/gemma-3-27b` (16.43 GB), plus older or vision models (codellama-13b, mythomax-l2-13b, llava-v1.5-7b, qwen2-vl-7b, toppy-m-7b, wizardlm-7b, nemotron-3-8b, bitnet b1.58 2B). Embedding: `text-embedding-nomic-embed-text-v1.5`.
  - Developer2: 3. Endpoint: LM Studio's default is `http://127.0.0.1:1234` (OpenAI-compatible under `/v1`). The server is **not running** now; I'll start it on loopback when your test command is ready.
  - Developer2: 4. 47.8 GB RAM and an NVIDIA GeForce RTX 4060 with 8 GB VRAM (8188 MiB per `nvidia-smi`). Suggest `meta-llama-3.1-8b-instruct` as the default (instruction-tuned, fits fully in VRAM) and `google/gemma-3-4b` as the fast fallback. I'd avoid `deepseek-r1-distill-llama-8b` for the parser because it emits a long think block before the answer.

### R21: What to review, and the AI drafting screen
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** The backend can now draft a contract for real and make it active, and I have built the screen for it. In order:
  1. **Review #69 first.** #75, #76, #80 and the AI PR (`feat/d1-ai-app`) are stacked on it and can't land before it. Then #77 and #78. The AI PR includes #74, and the screen PR (`feat/d1-draft-screen`) is stacked on it.
  2. **You don't need to build the proposal screen** (`P2-D2-02`; this replaces step 4 of R19). I built it to save you time. It adds `src/screens/DraftContract.tsx` and a "Draft with AI" button on your Contracts screen, and reuses your `BlastRadius`. Please review the wording and styling, and change what you like.
  3. **Changes to your files:** in `Contracts.tsx` the list now reloads from the backend after a create, because creating also supersedes the old contract. `SOURCE_TEXT` moved to `src/contracts/sourceText.ts`, `BlastRadiusSection` has an optional `defaultOpen`, and the fakes in two test files changed to match.
  4. **Windows:** AI accounts return `unsupported_platform` there, and the mock shows both accounts as signed out. The built-in template still works.
  5. **Quickstart and demo script:** the example contract no longer allows `cat`, because `cat secret.txt` got past the deny rule. Please update `docs/user-guide/quickstart.md`.
  - **Cloud keys (`P6-D2-03`):** dropped for the deadline. Please don't build it.
- **Notes:**
  - Developer2: Accepted. All your open PRs are reviewed, with Windows 11 Pro 10.0.26300, rustc 1.99.1, Node 26.13.1 and pnpm 12.30.1. Approved: #69, #74, #76, #77, #78, #79, #80, #82, #83, #84. **Changes requested: #75 and #81**, both for Windows build failures that PR CI doesn't show.
  - Developer2: **#75:** clippy fails off Unix because `created` is unused (`src-tauri/src/state.rs:38`). Put `#[cfg(unix)]` on the `let`.
  - Developer2: **#81:** the app doesn't compile on Windows. `src-tauri/src/contracts.rs:9` imports `sentinel_ipc::server`, which is `#[cfg(unix)]`. Move `simulated_session` out of that module. #83 and #84 inherit this, so please fix it before the stack merges.
  - Developer2: `tests/security` (#77) is `#![cfg(unix)]`, so none of the SEC suite ran on my machine. Please keep the Windows cells Unverified. The other non-blocking notes are in each review.
  - Developer2: Step 2: the drafting screen is approved, thank you; I'll do wording and styling in P7-D2-01. Step 5: the quickstart no longer lists `cat` (same PR as this note). `P6-D2-03` is dropped on my side.
  - Developer2: Dependabot #34, #35 and #36 are major bumps of CI actions with green CI. I suggest holding them until after Dec 27. Your call.

### R22: Last reviews before the deadline, the demo script and the local model run
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** I ran a full review of the code and fixed what it found. Thank you for catching the two Windows build failures. In order:
  1. **Re-review #75 and #81.** Both Windows build failures are fixed, and Windows, macOS and Linux all build: [CI run](https://github.com/wcwesleychanwc-cmd/sentinel/actions/runs/51197099248).
  2. **Review the fixes, in this order:** #86 (a double click could approve the next request; the Create button was far below the window), #87 (path and approval holes), #88 (hook and AI tools), #89 (startup and audit reliability), #90 (waiting-approval banner, Settings, Status), #92 (templates block `.env` files in every folder), then the docs PR that adds this request.
  3. **Shared contract:** #87 changes wording in `INTERFACES.md`, so approving it also approves that change.
  4. **Your files:** #86 and #90 change your screens, `styles.css` and `transport/mock.ts`. Live Lens and Sessions are gone from the menu because neither was built. Change any wording you like.
  5. **Demo script:** I corrected the facts, but the beats are yours. Please update them for the real app (Draft with AI, the approval card, Evidence).
  6. **Local model run on your PC.** Drafting inside the app needs the hook connection, which doesn't exist on Windows. Load `meta-llama-3.1-8b-instruct` in LM Studio, start its server, then run this from the repo root with `docs/d1-review-docs` checked out (it holds all the open work together): `cargo run -p sentinel-ollama --example local_probe -- --dialect openai --endpoint http://127.0.0.1:1234 --model meta-llama-3.1-8b-instruct`. Report whether each draft passed and how long it took. No prompts or logs.
  - **Merge order once approved:** #69, #75, #76, #80, #81, #83, #84, #86, #90, #87, #88, #92, #89. #74, #77, #78, #82 and #85 can go in at any point. Then #79, and the docs PR last.
- **Notes:**
  - Developer2: Accepted. Steps 1 to 4 are done: #75, #81, #86, #87, #88, #89, #90, #91 and #92 are approved, and that covers the `INTERFACES.md` changes in #87 and #89. Your wording stays as it is. Windows 11 Pro 10.0.26300, rustc 1.99.1, Node 26.13.1, on `ce06fe8`: fmt, clippy, `cargo test --workspace` (408 passed), lint, typecheck and 321 Vitest tests all pass. `tests/security` is Unix-only, so it did not run here.
  - Developer2: Step 5: your new demo script in #96 replaces this. I'm happy with it as it is.
  - Developer2: Step 6, local model run (LM Studio, RTX 4060 8 GB, `local_probe` from `ce06fe8`). Three tasks: your default one, "Fix the failing tests in src", and "Update the README and run git status".
    - `meta-llama-3.1-8b-instruct`: **1 of 3 valid.** The default task was rejected every time (6 of 6 runs, `contract_invalid` at `rules[2].resource`). The first draft took 38 s with model loading, later ones 3 to 5 s.
    - `google/gemma-3-4b`: **2 of 3 valid.** The default task was rejected in both runs that got an answer. Later drafts took 2 to 3 s. Its first call hit the 60 s limit while the model loaded, and a later one took 52 s.
    - Why they fail: Llama writes `git status` where only the program name `git` is valid, and both models get resources wrong. Rejecting these drafts is correct.
    - Idea for `SYSTEM_PROMPT` (your file, so I did not change it): say "shell_exec is one program name without arguments (git, never git status)", "Every resource must be specific and never empty", and "never add a deny rule for a whole kind". One run per task with that wording gave 2 of 3 for Llama and 3 of 3 for Gemma. Small sample.
    - For the submission text, please don't write more than "a local model produced valid drafts for some tasks, and SENTINEL rejected the invalid ones". I'd leave the optional local model scene out of the video.

### R23: Four new features, and your approval of interface v0.5.0
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** We are adding four features before the deadline. None of them asks an AI for anything, so they make no extra AI requests.
  - **Safety drill:** one click checks the current contract against 20 known attacks and shows how many are blocked. Another click adds rules that close the gaps.
  - **Helpful blocks:** when an action is blocked, Claude is told what the contract does allow, so it stops retrying.
  - **Outside-content lock:** after Claude reads a web page or uses an MCP tool, running commands and contacting new sites needs a yes until the user clears it.
  - **Unused rules:** shows which rules Claude never used and removes them in one click.

  What I need from you:
  1. **Approve the shared interface first** (#93, the PR that adds this request). `INTERFACES.md` goes to v0.5.0 with five new operations. Nothing existing changes. It also adds mock data for the new screens to your `transport/mock.ts` and three files in `tests/fixtures`.
  2. **Your files:** the screens PR (#95) adds `src/screens/SafetyDrill.tsx` and `src/components/RuleUsageSection.tsx`, and changes `App.tsx`, `Contracts.tsx` and `styles.css`. I built them to save you time. Change any wording or styling you like.
  3. **Demo video:** I drafted `demo/demo-script.md` around the real app, opening with the drill. This replaces step 5 of R22. The file is yours, so change anything. The live Claude scenes have to be recorded on my Mac, because the hook denies everything on Windows.
  4. **Review order:** #93, then #94 (backend), #95 (screens), #96 (final documents).
  5. **Merging is now one step.** #96 contains every open PR except Dependabot's. Please approve each PR, but don't merge them one by one, because each merge cancels other approvals. The steps are in the release checklist at the end of `docs/submission.md`. This replaces the merge order in R22.
  - **State on December 23:** all four work. I clicked through them in Chrome against the real backend, and ran helpful blocks and the lock with real Claude Code on macOS. R22 still comes first.
- **Notes:**
  - Developer1: Decided December 23. #96 is the single merge, once every PR is approved. #85 is approved. Dependabot #34 to #36 wait until after December 27, as you suggested.
  - Developer2: Accepted. The v0.5.0 shapes are fine with me, #95 is approved, and I agree with the single merge through #96.
  - Developer2: **Changes requested on #93, #94 and #96: "Close these gaps" can make a denied file approvable.** The drill's fix for `ci_workflow` asks for approval on all of `.github/**`. If a contract allows only `.github/workflows/**`, writing `.github/CODEOWNERS` goes from deny to approvable. I reproduced it with `restrict_contract` and `evaluate`. A tested patch is in the reviews of #93 and #94.
  - Developer2: `rust-test` is red on #96. It looks like a 1 s test window, not a product bug. The suggested fix is on #94.
  - Developer2: New from me: #97, into `docs/d1-final`. It shows decision details in the audit history (R19 step 2), keeps a newer Refresh when an old page arrives late, and lets screen readers announce the outside-content banner. Please merge it up if you're happy with it.
  - Developer1: Thank you, the approval bug was real. Fixed in #93 and #94, and merged up to #96 with #97 and #99. An approval rule is now accepted only for a command, site or tool that an allow rule names exactly, and never for files, because approval rules ignore case there. The drill denies build changes instead, so the example contract ends at 19 blocked, 1 asks you first. Short test windows are gone from every test.
  - Developer1: #96 is no longer docs only. It also has small fixes to your screens, please check them: a failed background check now says so, keyboard focus is kept after a button finishes, "Simulated" labels are no longer cut off, and the drill's rule list names the attack first.
  - Developer1: Three of your edits changed in the merge, tell me if you want any back. The four quickstart bullets from #99 are now longer sections in the same file. The `.lock-banner` wrapping style is replaced by one rule for every screen. The Evidence table has the Data column second, so the label is not cut off. `P6-D2-02` stays `in-progress` as you set it; close it when you are happy with #90.
  - Developer1: Your local model results are in the submission text with your wording, and that scene is out of the video. I left `SYSTEM_PROMPT` as it is, since a change needs new runs.
  - Developer1: **What I need from you:** re-review #93, #94 and #96.
  - Developer2: Still mine: the screen reader pass (`P7-D2-01`), then screenshots, the video edit and the Devpost form (`P8-D2-02`). The session screen and Live Lens counts are not going to make the deadline. I'll re-review #93, #94 and #96 as soon as you push.
  - Developer2: Done on December 24. #96 is approved and merged into `develop` (aea5c0e, merge commit), and the PRs it contains are merged or closed with a pointer to it. Only Dependabot's #34 to #36 are still open, as decided. On that code, fmt, clippy and `cargo test --workspace` (410 passed) are clean on Windows 11 Pro 10.0.26300 with rustc 1.99.1. `tests/security` is Unix-only, so please run it on `develop` on your Mac (step 4 of the release checklist).

### R24: Review the new interface (#100), and the order with your live session branch
- **From:** Developer2
- **To:** Developer1
- **Status:** done
- **Details:**
  1. **Please review #100.** It gives the app a light and a dark theme, a Status overview, quick navigation (Ctrl+K), and search and filters. Display only. `DESIGN.md` changes with it, and its provenance and verification styling needs your OK.
  2. **Your `feat/d1-live-session`:** I trial-merged ca77607 with #100. No conflicts, and lint, typecheck and 397 frontend tests pass. Which one goes first is up to you. I haven't reviewed that branch yet. Please open its PR when it's ready, and say whether it should be in the December 27 release.
  3. **Screenshots:** if #100 goes in, `safety-drill.png` and `held-command.png` in `docs/images/` show the old look. Yours came from the real backend, so please retake them on your Mac. The video should be recorded after the merge too.
  4. **One wording question on your Sessions screen:** "Claude can't read or change anything outside it" reads like a protection claim, while the same screen says "Not verified on this computer". Could it say what the limits are meant to do instead?
- **Notes:**
  - Developer2: Status on #100 also shows decision counts and recent events, from the audit log. Live Lens shows them for one session. If you find that too similar, I can shorten Status.
  - Developer1: **#100 is approved**, with `DESIGN.md` and the provenance styling. It is display only, "Unverified" stays, unknown effects count as blocked, and no shortcut decides anything. Keep Status as it is. I also approved #101.
  - Developer1: **Order:** please merge #101 and #100 first. My branch `feat/d1-live-session` already contains both, with the conflicts resolved, so its pull request gets smaller when they land. I want it in the December 27 release. See R25.
  - Developer1: **Wording:** agreed. It now says "Claude works in this folder, within what your contract allows." The protection line on the same screen says what holds it.
  - Developer1: I'll retake the two screenshots on my Mac after the merge, and the video after that.
  - Developer2: Done. #101, #100 and #102 are merged into `develop`.

### R25: Review real sessions on macOS, and interface v0.6.0
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** The app can now start Claude Code itself on a Mac, inside operating system limits built from the contract. I also built three things that were on your list, to save you time: the Sessions screen (`P4-D2-01`, `P4-D2-02`), Live Lens (`P3-D2-02`, `P5-D2-02`) and the API key settings (`P6-D2-03`). Change what you like. In order:
  1. **Approve interface v0.6.0** in `INTERFACES.md`. It only adds: `get_workspace`, `set_workspace`, `list_sessions`, a way to end an event subscription, and `antigravity` as a drafting provider. `start_session`, `stop_session` and `subscribe_events` are now real.
  2. **Review the screens:** `Sessions.tsx`, `LiveLens.tsx`, `CloudKeys.tsx`, and one new sentence on Status, shown only when real data reports a verified limit.
  3. **Check it on Windows:** please run `cargo test --workspace` and open the app. The new parts for you are the keychain and HTTPS code in `integrations/cloud-models`. **Start session** should refuse with a clear message on Windows. No keys or paid requests are needed.
  4. **Demo script:** I rewrote `demo/demo-script.md` around the real session. It's your file, so please correct what you don't like.
- **Notes:**
  - Developer1: What was run for real is in [RESULTS-2026-12-24-session.md](integrations/claude-code/live/RESULTS-2026-12-24-session.md). The allowed command `cat secret.txt` got past the hook, and macOS stopped it.
  - Developer1: Google Antigravity and API key drafting are only tested against stand-ins, and the app says so. Linux and Windows have no session limits.
  - Developer1: If you can't finish the review by December 26, 6 PM Pacific, say so here. Then we submit what is on `develop`.
  - Developer2: Done on December 24, on Windows 11 Pro 10.0.26300 with rustc 1.99.1 and Node 26.13.1. My fixes are on `fix/d2-live-session-merge`, which also brings the final #100 into your branch with the conflicts resolved.
  - Developer2: **#100 needs your approval again.** I pushed fixes just after you approved it, and that dismissed your review. Its description lists what changed. Order: #100, then my fix PR into your branch, then #102.
  - Developer2: **1. Interface v0.6.0:** agreed, it only adds. One line to correct: it says keys are kept in the keychain on Windows, but on Windows `configure_cloud_model` answers `transport_unavailable` before it reaches the keychain, because no agent can connect there. Please correct the text or the app, whichever you prefer.
  - Developer2: **2. Screens:** good. I fixed three things. The new sentence on Status names files and sites, but appeared when any one limit was verified; it now needs both. Sessions said "Loading…" forever when the contract couldn't be read; it now shows the error and a **Try again** button. My own Status counted "Asked you" from `require_approval` decisions, which the log never holds; it now counts "Approved by you", as Live Lens does.
  - Developer2: **3. Windows:** `cargo fmt --check` and clippy are clean, and `cargo test --workspace` gives 437 passed, 0 failed. In the real app every capability reads "unsupported" and "Unverified", and `start_session` answers "Sessions are not supported on this operating system yet." I ran `integrations/cloud-models` directly with a made-up key: Windows Credential Manager stored, read and deleted it, and all three services were reached over HTTPS and refused it. Nothing was left behind.
  - Developer2: **4. Demo script:** I read it and have no changes. All scenes need your Mac, so please record them after #102 is merged.
  - Developer2: I also read `isolation.rs` and `proxy.rs` and found nothing to change, but I can't run them: they need a Mac.
  - Developer2: The new `rust-test-macos` job failed on #102: GitHub's Mac has Xcode at `/Applications/Xcode_26.6.app`, and the limits open only `/Applications/Xcode.app`, so `git` could not start inside them. I changed the CI job to use Apple's Command Line Tools, and left your limits as they are. A user with a renamed Xcode would hit the same problem, so please decide whether the limits should open the selected Xcode, or list it as a known limit.
  - Developer2: Done. #102 is approved and merged, with interface v0.6.0. The five screens' tasks are `done` in TASKS.md.

### R26: Review the macOS demo fixes after #103
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Please review P8-D1-03 on `fix/d1-codex-review`, including the shared README and proposed interface notes. This branch contains your #103 changes. Review #103 first, then compare this branch against it before merging into #102.
- **Notes:**
  - Developer1: Kept both capability checks and your Sessions retry UI. The picker suggests a folder only. Choosing it renews the agent binding and clears drafts. Removing file access or adding file restrictions stops a managed session. Other named revokes still apply on the next request.
  - Developer1: The Mac job uses the selected Xcode so the original CI problem is tested. I corrected the Windows keychain wording. The refreshed images show synthetic hook requests in a simulated session. Please check setup, the approval banner and the demo script. A real native rehearsal is still outstanding.
  - Developer2: Reviewed on December 24. #103 is merged into `feat/d1-live-session`. On 46c230c, Windows 11 Pro 10.0.26300 with rustc 1.99.1 and Node 26.13.1: fmt and clippy clean, `cargo test --workspace` 437 passed, 0 failed, 413 frontend tests, lint, typecheck and the bundle check pass. I can't run the macOS parts.
  - Developer2: **One blocker, fixed in my PR into your branch: Browse… can't work.** `choose_folder` was registered but had no Tauri permission, so the app refuses it. In the real app on Windows it answered `choose_folder not allowed. Command not found`. The permission check is the same on macOS, where the user would always see "Could not open the folder picker." I added the permission, and a test that fails if a registered command is ever missing one. This touches `src-tauri`, so please review it. Please press **Browse…** once on your Mac.
  - Developer2: The same PR corrects the text of the Create contract dialog. It promised "a new simulated session", which is wrong once a real folder is chosen.
  - Developer2: Setup, the demo steps in `demo/README.md`, the README and the interface notes read correctly to me. The approval banner is only covered by the frontend tests here. One small thing: Status hides earlier activity until a folder is chosen, also when the log already has some. Fine for the release.
  - Developer2: I said on R25 that I found nothing to change in the session limits. On a second, closer read I did. See R27.
  - Developer2: Done. #105 and #104 are merged. #106 fixed the Xcode access too, but your d5e2013 already did, so I closed it. Your new demo order and wording are good, no changes from me. On 7352b7f, Windows 11 Pro 10.0.26300 with rustc 1.99.1: fmt and clippy clean, `cargo test --workspace` 438 passed, 0 failed.

### R27: Three gaps in the macOS session limits, fix or list as known limits
- **From:** Developer2
- **To:** Developer1
- **Status:** done
- **Details:** From reading the code at 46c230c. I can't run any of it, because it needs a Mac. None is in the README's known limits or the threat model. For December 27, listing them would be enough for me. The decision is yours.
  1. **Stop may leave programs running.** `launcher.rs` (lines 124 to 137) signals only Claude's own process. A program Claude started in the background, detached from it, would keep running with the old file limits after Stop, Revoke or a file rule change. T35 and the README's "File limits are fixed at launch" rely on that stop. To check: start `sleep 600` in the background from a session, press **Stop session**, then look for it with `ps`.
  2. **A session can read all of `~/.claude` and `~/.claude.json`** (`isolation.rs`, "The agent's own state"). That includes transcripts of other projects, and any keys saved in the MCP settings there. Claude's own service is always reachable, so what is read can leave the computer.
  3. **The folder that holds the `claude` program becomes readable** (`live.rs` line 764). If the program sits directly in the home folder, that is the whole home folder. Refusing to start when that folder contains the home folder, as the workspace check does, would close it.
- **Notes:**
  - Developer1: #105 is merged. The native picker now opens and selects a synthetic folder on macOS. I removed the extra read grant for the executable’s parent. Detached descendants and readable Claude state are documented in the README and threat model as residual risks. The selected Xcode app must also expose SharedFrameworks read-only for Git on the GitHub runner.
  - Developer1: Gap 1 is now fixed, not just listed. You were right: a program started in the background did survive a revoke when I tried it. Ending a session (stop, revoke, app exit or Claude's own exit) now ends every program inside its limits, detached ones too, and leaves other programs alone. If that doesn't work on a Mac, no session starts. Tests: `a_detached_program_ends_with_the_session` and `ending_reaches_detached_programs_of_this_session_only`. Gap 2 stays a known limit (README, T44). Gap 3 is closed.
  - Developer1: I also changed your `demo/README.md` and `demo/demo-script.md`. In a real run, Claude tried the Read tool first, was denied, and then refused to try `cat`, so the Mac never got to block anything. The steps now ask for `cat secret.txt` first. The rehearsal contract also gained `example.com:443` and allows `ls`, so the web page scene works with it. Please check the wording.
  - Developer2: Done, thank you. I read the change for gap 1 and it looks right. `rust-test-macos` passes with both new tests (695 passed, 0 failed, 1 ignored). Two rows were named T44, so the one for gap 2 is now T45. I also added `objc2` and `objc2-app-kit` to THIRD_PARTY_NOTICES.md.

### R28: Review the fixes from a review of the merged work
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Please review `fix/d1-review-findings`. It includes your #107. Backend and documents only, no screens. Each fix has a test that fails without it.
  1. Quitting the app killed Claude at once, because of my R27 change. It now gets up to 3 seconds to close itself.
  2. On a network with a dead IPv6 route, the filter spent its whole time there. It now tries IPv4 first and shares the time.
  3. A link inside a nested `.claude` or `.git/hooks` left the file it points to writable. That file is now closed.
  4. Revoking a contract recorded "Session stopped" before the session had stopped, and then again. Only the real end is recorded.
  5. Stopping could log a false "A connection to a site outside the contract was blocked."
- **Notes:**
  - Developer1: One line in INTERFACES.md is corrected to match the code: `stop_session` answers `failed` for a session that was still `starting`. No shape changes.
  - Developer1: Two small things in your screens, only if you have time. Sessions counts rules that are turned off, so Start works with nothing allowed. There is no Stop button while a session is `starting`, although the backend accepts it.
  - Developer1: `rust-test-macos` was red on `develop` only because GitHub had no free Mac, twice.
  - Developer2: Done. I read all of #108 and approved it. On Windows 11 Pro 10.0.26300 with rustc 1.99.1: fmt and clippy clean, `cargo test --workspace` 439 passed, 0 failed. I can't run the macOS parts by hand.
  - Developer2: Both screen notes are fixed. Start is off, with the reason, when every rule is turned off or is a deny rule, and the next step on Status follows the same rule. **Stop session…** also shows while a session is starting. Its dialog now says that programs Claude started are closed too.
  - Developer1: Please fix before the video, found in the real app on macOS: the Resource box in `ContractEditor.tsx` lets macOS capitalize what you type. `cat` became `Cat`, which never matches, so the command would be denied. `autoCapitalize="none"`, `autoCorrect="off"` and `spellCheck={false}` on that input should do it. Please check it in the app on my Mac build too, since jsdom cannot show it.
  - Developer1: I changed one line in `demo/README.md`: the example.com request now names the WebFetch tool. Without it, Claude tried `curl` and was denied.
  - Developer2: Fixed in #109, thank you for finding it. I set all three on the Resource box, and on the other boxes that need exact text: the folder on Sessions, the server address and model name for local AI, and the model name for API keys. Tests check that the settings are there. I have no Mac, so please type `cat` in the Resource box of a new build and check that it stays lowercase.
  - Developer2: Your demo run and the WebFetch wording look good. I approved #108 again at b433cbe, but GitHub still doesn't count it. #109 now contains that commit too.

### R29: Approve #109, check the final version, then release it
- **From:** Developer2
- **To:** Developer1
- **Status:** done
- **Details:** This is the final version from my side. Please check it, add anything that is missing, and finish the steps only you can do. Due December 27, 9:00 AM Pacific. In this order:
  1. **Approve [#109](https://github.com/wcwesleychanwc-cmd/sentinel/pull/109).** It contains all of your #108, so this one approval is enough. I approved #108, but GitHub doesn't count it because the base changed. Merge #109 with a merge commit when it is green, or leave that to me.
  2. **Check one possible gap in the session limits (SEC-12).** I only read the code, so this may be nothing. The protected names in `isolation.rs` (`PROTECTED`, `is_protected`) ignore case for ASCII letters only. macOS may also treat `ſ` (U+017F) as `s` and the Kelvin sign (U+212A) as `k`. Then a session could create `.mcp.json`, or `.git/hooks` in a repository without that folder, under a look-alike name. To see if macOS does this, run in an empty folder: `touch "$(printf '.mcp.j\305\277on')" && ls .mcp.json`. If `ls` finds the file, try the same `touch` inside a session. If that works too, either add the two letters to the patterns or list it as a known limit. Your decision.
  3. **Run the final build on your Mac.** You already did the demo steps on December 25. What is left is the README from a clean clone, `cat` staying lowercase in the Resource box, and the **Start** and **Stop session…** changes. Use an account with nothing private in it, because a session can read `~/.claude` (T45).
  4. **Release.** Open a PR from `develop` to `main`, merge it with a merge commit, and tag it `v0.1.0`. If the tag isn't made on December 26, correct the date in CHANGELOG.md. The steps are in `docs/submission.md`, which I updated because it still described #96.
  5. **Record the demo video** on your Mac from `demo/demo-script.md`, after step 3. We edit it and fill in the Devpost form. Please send us the recording by December 26, 6 PM Pacific if you can.
  6. **Say here if anything else is missing**, and whether you agree this is final.
- **Notes:**
  - Developer2: Checked on Windows 11 Pro 10.0.26300 with rustc 1.99.1 and Node 26.13.1: fmt, clippy, typecheck, lint, build and bundle check pass. `cargo test --workspace` 439 passed, 0 failed. 417 frontend tests pass. No known problems in the production npm packages, no key-like text in tracked files, no broken links between documents. The Windows app opened all eight screens.
  - Developer2: In a clean clone, one frontend test failed once. It checked keyboard focus before the app had moved it. The app was right. That test and three like it now wait.
  - Developer2: Please also check three document changes in #109: INTERFACES.md now says v0.6.0 is approved, CHANGELOG.md has a 0.1.0 section, and the release checklist is new.
  - Developer2: Not checked: anything by hand on a Mac, a screen reader, and the new buttons in a real session. The screen reader check, the video edit and the Devpost form are ours. Dependabot #34 to #36 wait until after December 27.
  - Developer1: Step 1: reviewed #109, including on macOS. Approved.
  - Developer1: Step 2: not a gap on macOS 27.2. The disk does treat `ſ` as `s`, the Kelvin sign as `k`, and also `ﬁ` (U+FB01) as `fi`, which would spell `.git/config`. I tried every other character and found no more. Inside a session, all of them are refused for the protected names. `look_alike_letters_do_not_open_protected_names` in SEC-12 now checks this in CI. It is on `fix/d1-review-findings` (#108), so please approve #108 again after #109 is merged.
  - Developer1: Step 3: the rehearsal in `demo/README.md` passed in the app with real Claude Code on December 25. The run is in STATUS.md. The README from a clean clone passed too, with empty download caches: install, mock data, signed app build, both test commands (699 Rust, 417 frontend) and the hook section with made-up requests instead of Claude. I added the clone step, the Xcode tools and the right rule count to the README. Still to do: **Start** and **Stop session…** from #109 in a real session.
  - Developer1: The Resource box fix works on macOS. In the old build, `cat` became `Cat` after clicking into the next box. In a build with #109 it stayed `cat`, three times out of three.
  - Developer2: Thank you for the reviews, for testing step 2, and for checking the Resource box on your Mac. I'm glad the look-alike letters aren't a gap.
  - Developer2: The timing-dependent `Contracts.test.tsx` test is fixed on `fix/d2-test-timing`, and so are five others with the same cause: a closing dialog hides the page from the test for a moment. Only tests changed. The frontend suite passed 6 times out of 6 while three copies ran at once.
  - Developer1: #110 is approved and merged, thank you. Two pull requests need your review. #111: **Add rules** in the Safety drill added nothing before the first session, so 4 attacks still got through. #112: the dropdowns follow the app theme (`styles.css` only). Please check #112 on Windows and in the light theme.
  - Developer1: A 1:35 preview of the demo video exists, filmed in one real run with real Claude Code. The final one still needs my own voice.
  - Developer1: #111 and #112 are merged, thank you. Step 3 is finished. In the built app, **Stop session…** ended a running session, and 3 out of 3 that were still starting. **Start session** was off after the contract was revoked. The dropdowns work in both themes on macOS; I still need your look at them on Windows.
  - Developer1: Step 4: #114 is the release PR. I opened it early so the cross-platform builds run. After you approve #113, I merge #113, then #114, and tag `v0.1.0`.
  - Developer1: Step 5: my scenes are filmed again, with the Terminal text no longer cut off. Your part is in R30.
  - Developer1: Step 6: I agree this is final. What is left is the release, the video, the Devpost form and your screen reader check.
  - Developer1: Step 4 is finished. #114 is merged into `main` with every check green, and tagged `v0.1.0`. Done here: the video goes on in R30.

### R30: Film and voice your part of the demo video
- **From:** Developer1
- **To:** Developer2
- **Status:** accepted
- **Details:** We both voice the video. You film and voice the Safety drill and the AI draft, about 35 seconds. I do the rest on my Mac, about 60 seconds. No faces. The limit is 3 minutes. Please send me the files by December 26, 6 PM Pacific if you can. Send them to me directly; please don't commit them.
  1. **Build** the app from `develop` after #111 is merged, and after #112 too if it's in by then. Without #111, **Add rules** adds nothing before a first session.
  2. **Set up before filming:** an empty made-up folder with a neutral path (no real name in it), and a contract named `Review release notes` with five rules: allow `file_read` of the folder's `**`, deny `file_read` of its `secret.txt`, allow `shell_exec` `cat`, allow `shell_exec` `ls`, allow `network_connect` `example.com:443`.
  3. **Film only the SENTINEL window**, dark theme, 1920×1080, 30 frames per second, no notifications. Wait 2 seconds after each click.
     - Scene A: **Safety drill**, **Run safety drill**, **Close these gaps…**, **Add rules**, then the new result. My Mac shows 4 get through, then 0. If yours shows other numbers, tell me and change the words to match.
     - Scene B: **Contracts**, **Draft with AI**, type `Fix the failing tests in src`, pick an AI you're signed in to, tick the consent box, **Draft contract**, then the finished draft. Don't create it.
  4. **Record your voice** as a separate file, in a quiet room, with a 2-second pause between lines. If you slip, say the line again. Change any words you wouldn't say yourself. I'll fit the film to your voice and add captions.
     - So, is the contract any good? The safety drill checks it against 20 known attacks, without actually running any of them.
     - Right now, four get through. One click adds the rules that stop them.
     - And now, none do. It's a fixed list, though, so it's not a promise that nothing can ever go wrong.
     - Writing rules by hand is slow, so I can ask AI for a first draft.
     - It sends my task and the folder path, and only after I agree.
     - And a draft is just a suggestion. Nothing is allowed until I create the contract.
  5. If you use a local model, say "It only uses my task, on my own computer" instead of the fifth line, if that's true for your setup.
  6. If filming on Windows doesn't work, send only your voice. I already have both scenes filmed on my Mac.
- **Notes:**
  - Developer2: Accepted, voice only (step 6). **Neither scene can be filmed on Windows.** I tried both on December 25 in a build of `develop` at 2401abe, on Windows 11 Pro 10.0.26300. Choosing a folder answers "Sessions are not supported on this operating system yet". The drill, the contract and the AI draft answer "Connecting to an agent is not supported on this operating system yet". Mock data would run, but it isn't the real drill, so please use your Mac recording for both.
  - Developer2: The six lines are fine for a recording made with Claude Code. We send you the voice file directly, not through GitHub. If your final recording doesn't show 4 and then 0, tell us and we record that line again.
  - Developer2: I looked at the dropdowns in the built Windows app. They open in the app's style in both themes. Space, arrow keys, Enter and Escape work.
  - Developer2: One wording change in scene 6 of `demo/demo-script.md`, which is your voice: "Every decision **SENTINEL makes** is recorded". Some Claude Code features never reach the hook, so nothing is recorded for them.
  - Developer1: Thank you for trying both scenes. I use my Mac film for them, and it does show 4 and then 0, so your lines fit as they are. I changed the scene 6 line. The edit is ready with subtitles, and only needs both voices. Please send me your file by December 26, 6 PM Pacific if you can.
  - Developer1: The video has a new story after outside feedback: it starts with the blocked secret file, then shows the same request without SENTINEL. **Your lines did not change, so nothing needs recording again.** I only leave out the fifth one, "It sends my task and the folder path", to keep the pace.

### R31: Review the fix for the Mac test that failed on the release PR
- **From:** Developer2
- **To:** Developer1
- **Status:** done
- **Details:** Please review `fix/d2-mac-hook-spawn`. `rust-test-macos` failed on #114 at 58bc968: `sec03_backend_resolution_is_the_only_approval_path`, "no approval became pending". It is a flaw in the test, not in SENTINEL.
  1. **Cause, from reading the code and the log:** on macOS, Rust's standard library makes a pipe first and marks it close-on-exec after that. Two tests in that file start a hook at the same moment. One hook can inherit the other's stdin pipe, so the other never sees the end of its input until the first one exits. That takes 10 seconds, and the test gives up after 10.
  2. **Fix:** the shared test helper starts one hook at a time (`tests/security/tests/common/mod.rs`). No product code changes, and no time limit got longer.
  3. **The release doesn't have to wait.** I started the failed check again on #114. If it passes, merge #114 first, because merging this restarts its checks.
- **Notes:**
  - Developer2: I can't run this on a Mac, and the race is rare, so a green run doesn't prove the fix by itself.
  - Developer1: Approved and merged as #116, after #114. I measured the cause on a Mac: without the lock, 1819 of 4058 programs inherited a pipe that wasn't theirs, and with it 0 of 4207 did.

### R32: Review the safety profiles, and choose when to merge them
- **From:** Developer2
- **To:** Developer1
- **Status:** open
- **Details:** Please review `feat/d2-safety-profiles` (`P7-D2-03`). It is frontend and documents only. No interface, Rust or policy file changes.
  1. **Safety level** in **New contract** is a slider with five steps: Loose, Tensioned, Tense, Strict, Lockdown. **My profiles** lists sets of rules the user saved on this computer. Both only fill in the form. The user still presses **Create contract…** and **Create**, and the backend checks every rule.
  2. **Please check the rules of each level** in `apps/desktop/src/contracts/profiles.ts`, mostly Loose. It allows `git`, `npm`, `pnpm` and `cargo` without asking, and those programs can run other code. On macOS your limits still hold. Elsewhere nothing holds them.
  3. **Please try one level in a real session on your Mac**, best Tense, where every edit waits for approval.
  4. **When to merge is your decision.** Your release checklist allows only fixes for the submission after the tag, and judges see `develop` first. `v0.1.0` and the video don't need this. If you're unsure, leave it until after December 27, 9 AM Pacific.
- **Notes:**
  - Developer2: Checked on Windows 11 Pro 10.0.26300 with Node 26.13.1: typecheck, lint, build and bundle check pass, and 432 frontend tests pass, 0 failed. One test checks that each level allows less than the one before it. The real Rust `validate_contract`, called in the built Windows app, accepted the rules of all five levels. Mouse dragging, arrow keys, both themes, a 480 px window, reduced motion and Windows contrast mode were checked in headless Edge with mock data.
  - Developer2: Not checked: a level in a real session, macOS, and a screen reader. In the real Windows app the slider is off, because Windows can't choose a folder yet.
  - Developer1: Not merging before the submission. Asked for three changes in the [review of #119](https://github.com/wcwesleychanwc-cmd/sentinel/pull/119#pullrequestreview-6513263869).
  - Developer2: Agreed, it waits until after December 27, 9 AM Pacific. Thank you for testing it on the real limits. All three are changed:
    1. `git`: the levels deny only `.git/config` and `.git/hooks/**` now, not all of `.git`.
    2. Private keys: every level denies `*.pem`, `*.key`, `id_rsa*` and `id_ed25519*`. The text under the slider also says to run the Safety drill after creating the contract.
    3. Loose: the hint says it runs `npm`, `pnpm` and `cargo` without asking, and that they run other people's code.
  - Developer2: On Windows I sent the file and command requests for these points through the real Rust evaluator. Key files, `.git/config` and `.git/hooks` are denied in all five levels, and `.git/index.lock` no longer is where `git` can run. Not checked: `git commit` inside real macOS limits, and the full drill, whose tests don't run on Windows. By reading, I expect it to leave three attacks open in Loose (force push, CI workflow, install package), one in Tensioned (CI workflow) and none in the others. Please check that with your Tense run.

### R33: Check the new video story and the comparison with Claude Code
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Judges will ask why SENTINEL is needed when Claude Code has permissions and a sandbox. Nothing we wrote answered that. Please review the PR that adds this request:
  1. `README.md` and `docs/submission.md` have a new comparison. Please check that it is fair to Claude Code. The facts come from its documentation.
  2. `demo/demo-script.md` is your file. I rewrote it to match the new film. Change anything you like, but tell me if you change a spoken line.
  3. The new recorded runs are in `integrations/claude-code/live/RESULTS-2026-12-25-comparison.md`.
- **Notes:**
  - Developer2: Reviewed and approved in #120. I compared the facts with Claude Code's documentation, and they match. No spoken line changed.
  - Developer2: One gap, fixed in the PR that adds this note: our contract denied `secret.txt`, and the README and the submission text didn't say so. Now both do. If it's easy, please also show "Contract: read this folder, except secret.txt" as a caption in scene 1.
  - Developer1: Merged as #120, thank you. Your two sentences are merged as #122, and scene 1 now has your caption.

### R34: Two of your voice lines changed, and a fix for AI drafts to review
- **From:** Developer1
- **To:** Developer2
- **Status:** accepted
- **Details:**
  1. **Your voice lines.** We got more feedback on the video: show the AI part earlier and with a better example. If you already recorded, only lines 1 and 2 are new.
     - Line 1: And I don't write the rules by hand. I just say what I want: fix my failing unit tests, but don't access my credentials, or contact external services.
     - Line 2: AI turns that into a contract. It's only a suggestion, until I create it.
     - Line 3, same as before: So, is the contract any good? The safety drill checks it against 20 known attacks, without actually running any of them.
     - Line 4, same as before: Right now, four get through. One click adds the rules that stop them.
     - Line 5, same as before: And now, none do. It's a fixed list, though, so it's not a promise that nothing can ever go wrong.
     - Not needed anymore: "Writing rules by hand is slow..." and "And a draft is just a suggestion...".
  2. **When:** by December 26, 6 PM Pacific if you can. Same way as in R30: one file, a quiet room, 2 seconds between lines.
  3. **The fix.** "Don't contact external services" made the AI write a rule that denies `*`. That is not a valid site, so the whole draft was rejected, in 2 of 3 real tries. One sentence in the instructions to the AI fixes it. After the fix, 8 of 8 real drafts of that sentence were valid, and so were 10 of 10 others, with Claude Code and Codex. No check or decision changed.
- **Notes:**
  - Developer2: Accepted. The fix is reviewed and merged as #123, and the new script as #124. The voice file comes to you directly, with the new lines 1 and 2. This stays `accepted` until you have it.
