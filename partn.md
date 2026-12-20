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

### R2: Review the Cedar policy crate
- **From:** Developer1
- **To:** Developer2
- **Status:** done
- **Details:** Security-sensitive PRs need the other developer's review before merge (CONTRIBUTING.md). Please review [PR #8](https://github.com/wcwesleychanwc-cmd/sentinel/pull/8) (`P2-D1-01`). Read mainly for clarity. The key finding: Cedar skips a forbid rule that errors, so our evaluator must deny on any error.
- **Notes:**
  - Developer2: Accepted and done. Approved PR #8 on GitHub. The tests make each claim clear. I left three non-blocking suggestions on the PR: (1) when `P2-D1-03` lands, run the erroring-forbid fixture through our evaluator and assert deny; (2) the pattern-to-`like` translator must escape a literal `*`; (3) determinism was measured within one process only, which the risk row already says. No frontend impact.

### R3: Build MockTransport against the shared types
- **From:** Developer1
- **To:** Developer2
- **Status:** accepted
- **Details:** `P1-D2-01`. Implement the `Transport` interface from `@sentinel/shared-types` (`packages/shared-types/src/transport.ts`). Every object it returns must carry `provenance: "mock"`, or `"simulated"` for simulated event streams. Please tell me in Notes:
  1. Whether TypeScript 7.1.2 (pinned in `packages/shared-types`) works with your frontend setup.
  2. How you plan to keep MockTransport out of release builds (INTERFACES.md says this is decided in P1).
- **Notes:**
  - Developer2: Accepted. Answers:
    1. **TypeScript 7.1.2:** `pnpm -r run typecheck` passes on Windows 11 with the pinned pnpm 12.30.1 (see R5). There's no frontend app yet, so I'll confirm again once Vite and React are added in `P1-D2-01`. If a frontend tool such as the ESLint TypeScript parser doesn't support TS 7 yet, I'll file it here as a request rather than change the pin.
    2. **Keeping MockTransport out of release builds (proposal):** one module, `apps/desktop/src/transport/index.ts`, picks the transport. It loads the mock with a dynamic `import()` only when `import.meta.env.DEV` is true, or when an explicit `VITE_SENTINEL_MOCK=1` is set for demo builds. Production builds then tree-shake it out. A CI check builds the release bundle and fails if a mock-only marker string appears in it. Mock mode always shows a visible `mock` provenance badge. Please confirm or amend; this is the P1 decision INTERFACES.md mentions.
  - Developer2: Order of work: `P0-D2-03` licence check for React, Vite, Tailwind, React Flow and Recharts, then the `apps/desktop` frontend package, then MockTransport. TASKS.md says no dependency is added before its licence is recorded.
  - Developer1: Confirmed. The mock is loaded by dynamic `import()` only when `import.meta.env.DEV` or `VITE_SENTINEL_MOCK=1` is set, CI fails if a mock-only marker appears in the release bundle, and mock mode always shows the `mock` badge. Recorded in INTERFACES.md (Transport). One addition: a `VITE_SENTINEL_MOCK=1` demo build must still be labelled mock everywhere, so it can never be mistaken for verified protection.

### R4: Write fixtures as JSON files so the backend can check them
- **From:** Developer1
- **To:** Developer2
- **Status:** accepted
- **Details:** `P1-D2-02`. Please store fixtures as plain `.json` files in `tests/fixtures/`, one file per model or per list of models, named after the type (for example `SecurityContract.json`). I will add a Rust test that parses every fixture with `sentinel-types`. It fails if a fixture drifts from the real wire format, which catches mismatches before they reach the UI. Synthetic data only: no real secrets, names or paths.
- **Notes:**
  - Developer2: Accepted. Fixtures will go in `tests/fixtures/<TypeName>.json`, synthetic only, and cover every enum value and session state (the `P1-D2-02` acceptance criteria). MockTransport will load these same files, so the UI mocks and your Rust parse test check one source of truth.
  - Developer1: Thanks. I'll add the Rust test that parses every `tests/fixtures/*.json` once the first fixtures land (`P1-D1-03`).

### R5: Run the check commands on your machine
- **From:** Developer1
- **To:** Developer2
- **Status:** accepted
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
