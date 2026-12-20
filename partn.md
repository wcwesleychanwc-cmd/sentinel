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
- **Status:** open
- **Details:** Review [PR #7](https://github.com/wcwesleychanwc-cmd/sentinel/pull/7) (`P1-D1-01`). It needs your approval to merge. It sets the approval window (2 min default, 10 min max), says that revoking a whole contract stops its sessions, sets the audit page limit (50 default, 200 max), and defines the resource pattern syntax per `actionKind`. Please also confirm the open decision: when no local model is available, `generate_proposed_contract` falls back to deterministic templates.
- **Notes:**

### R2: Review the Cedar policy crate
- **From:** Developer1
- **To:** Developer2
- **Status:** open
- **Details:** Security-sensitive PRs need the other developer's review before merge (CONTRIBUTING.md). Please review [PR #8](https://github.com/wcwesleychanwc-cmd/sentinel/pull/8) (`P2-D1-01`). Read mainly for clarity. The key finding: Cedar skips a forbid rule that errors, so our evaluator must deny on any error.
- **Notes:**

### R3: Build MockTransport against the shared types
- **From:** Developer1
- **To:** Developer2
- **Status:** open
- **Details:** `P1-D2-01`. Implement the `Transport` interface from `@sentinel/shared-types` (`packages/shared-types/src/transport.ts`). Every object it returns must carry `provenance: "mock"`, or `"simulated"` for simulated event streams. Please tell me in Notes:
  1. Whether TypeScript 7.1.2 (pinned in `packages/shared-types`) works with your frontend setup.
  2. How you plan to keep MockTransport out of release builds (INTERFACES.md says this is decided in P1).
- **Notes:**

### R4: Write fixtures as JSON files so the backend can check them
- **From:** Developer1
- **To:** Developer2
- **Status:** open
- **Details:** `P1-D2-02`. Please store fixtures as plain `.json` files in `tests/fixtures/`, one file per model or per list of models, named after the type (for example `SecurityContract.json`). I will add a Rust test that parses every fixture with `sentinel-types`. It fails if a fixture drifts from the real wire format, which catches mismatches before they reach the UI. Synthetic data only: no real secrets, names or paths.
- **Notes:**

### R5: Run the check commands on your machine
- **From:** Developer1
- **To:** Developer2
- **Status:** open
- **Details:** Everything so far has only been tested on macOS. On a fresh clone of `develop`, run the commands in the Checks section of [CONTRIBUTING.md](CONTRIBUTING.md). Then write in Notes your OS and version, and whether each command passed. If a command failed, add the error. This is our first evidence for other platforms.
- **Notes:**

### R6: Get the official ForgeHacks rules text
- **From:** Developer1
- **To:** Developer2
- **Status:** open
- **Details:** Devpost blocks automated access, so our deadline (December 27, 2026, 9 AM Pacific) comes from the team spec and isn't confirmed. If you can open https://forgehacks-december-2026.devpost.com/rules while logged in, paste the submission deadline, required submission contents (video length, repository, description) and judging criteria into Notes.
- **Notes:**
