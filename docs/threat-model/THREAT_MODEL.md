# SENTINEL threat model

Status: **draft v1, 2026-12-20** (`P0-D1-06`). Owner: Developer 1. Nothing listed here is enforced yet. Each mitigation is a design commitment until its test passes (test IDs refer to [TESTING.md](../../TESTING.md)). Claims about Claude Code hooks and OS isolation are pending the research in `P3-D1-01` and `P4-D1-02`; rows marked *pending research* may change.

## What SENTINEL protects

| Asset | Why it matters |
|-------|----------------|
| User files outside the approved workspace | The agent should only reach what the user approved |
| Secrets: environment variables, credential files, SSH keys, tokens, cloud API keys stored by SENTINEL | Exposure is irreversible |
| Network egress | Data exfiltration and unapproved downloads |
| The approved contract and policy | If the agent can change them, every other control fails |
| SENTINEL's own configuration, hooks and process | Disabling SENTINEL silently is the cheapest attack |
| Audit log and evidence reports | They are the proof of what happened |
| The user's intent text | It can contain private information. It is never logged |

## Who we defend against

| Actor | Capability | In scope |
|-------|------------|----------|
| **A1: Manipulated agent.** Claude Code acting on prompt injection from a file, web page, MCP tool result or dependency | Runs any tool the agent has, with the user's privileges, and can try to hide intent in shell commands | **Yes. Primary threat** |
| **A2: Over-eager agent.** No attacker, the agent simply does too much (deletes, pushes, installs) | Same as A1, without intent to evade | Yes |
| **A3: Malicious MCP server or tool output** | Returns crafted content, claims tool names, tries to trigger actions | Yes, for calls that go through the SENTINEL gateway |
| **A4: Untrusted model output.** The local or cloud model proposes an over-broad contract | Produces text only | Yes. The output is advisory and validated |
| **A5: Malware already running as the user** | Full user privileges, outside any session | **No.** Listed in SECURITY.md as out of scope |
| **A6: Local attacker with admin or root, or kernel exploits** | Owns the machine | No |

## Assumptions

- The user's account and machine are not already compromised (A5 and A6 out of scope).
- The user reads approval requests at least sometimes. Approval fatigue is a known limitation.
- Claude Code honours the hook and permission behaviour its official documentation describes, for the version we test against (*pending research*, `P3-D1-01`).
- An action only counts as protected when it passes through a SENTINEL control that a test has verified.

## Trust boundaries

1. **Agent to SENTINEL (hook and MCP gateway).** Everything the agent sends is untrusted: tool names, paths, commands, arguments.
2. **UI (WebView) to backend (Tauri commands).** The UI is untrusted for decisions. It can display data and pass user choices, never decide.
3. **Model output to backend.** Local and cloud model output is untrusted text until `validate_contract` accepts it, and it stays a proposal until the user confirms it.
4. **Backend to OS.** Controls such as the workspace boundary and network limits rely on OS mechanisms, which only count once verified per platform.
5. **Backend to cloud provider.** Intent text leaves the machine only with explicit, per-provider consent.

## Threats and mitigations

STRIDE category in brackets. Status is the state of the mitigation, not of the threat.

| ID | Threat | Mitigation | Test | Status |
|----|--------|-----------|------|--------|
| T1 | [Elevation] Agent runs an action with no matching allow rule | Deny by default: no matching allow, no active contract or no active session means deny | SEC-01 | Designed. Cedar fit shows default deny (`P2-D1-01`) |
| T2 | [Elevation] An evaluator error, timeout or parse failure turns into an allow. **Cedar skips a forbid that errors** | Treat any evaluation error as deny, whatever Cedar decides. Claude Code hooks fail open by default on crash, timeout, bad JSON or exit 1; SENTINEL's hook sets `"onFailure": "block"` ([claude-code-hooks.md](../architecture/claude-code-hooks.md)) | SEC-02 | Risk confirmed by test in `P2-D1-01`. Mitigation in `P2-D1-03` |
| T3 | [Tampering] Path tricks: `..`, absolute paths, symlinks (including swap after check) reach files outside the workspace | Strict pattern syntax (`P2-D1-02`). Canonicalize before matching. Enforce at the OS layer, not only by string checks | SEC-04, SEC-05 | Syntax validation done (PR #10). Canonicalization and OS enforcement not started |
| T4 | [Elevation] Shell commands hide actions (`python -c`, pipes, `curl \| sh`) so per-command matching is bypassed | Rules match the program name only. The real limits on files and network come from the OS sandbox, not from parsing commands | SEC-03 | Designed. OS options recorded in [os-isolation.md](../architecture/os-isolation.md) (`P4-D1-02` research done); no OS enforcement tested yet |
| T5 | [Tampering] Agent edits SENTINEL's settings, hook scripts or contract files to disable protection | Keep SENTINEL config and hooks outside the workspace and outside agent-writable paths. Inject hooks per session at launch. Detect missing hooks and refuse protected status | SEC-03 | Not started. Research done: in `bypassPermissions` mode the agent can write `.claude/`; only managed settings (`allowManagedHooksOnly`, `disableBypassPermissionsMode`) stop hook removal, and they need admin. Standard mode injects `--settings` per session; hardened mode is optional |
| T6 | [Information disclosure] Secrets reach the agent through environment variables or credential files | Scrub the environment at launch. Deny `secret_access` unless an exact name is allowed. Keep credential directories outside the workspace boundary | SEC-06 | Not started (`P4-D1-03`) |
| T7 | [Information disclosure] Secrets or intent text leak into logs, events, audit or evidence | Redact before storage. Never log intent. Cloud API keys are deserialize-only and redacted in Debug (PR #14) | SEC-06 | Partly done: key handling in wire types (PR #14). Event redaction not started |
| T8 | [Information disclosure] Intent text sent to a cloud provider without the user knowing | Cloud off by default, consent per provider, never an automatic fallback to cloud, only intent text sent | none yet | Designed (INTERFACES.md v0.3.0). Tests in `P6-D1-04` |
| T9 | [Elevation] Model output proposes over-broad permissions, or approves itself | Model output is a proposal only: validated, labelled with `proposalSource`, and active only after `create_contract` with explicit user confirmation | SEC-10 | Create gate done (PR #10). Blast Radius diff in `P5-D1-01` |
| T10 | [Spoofing] The UI or a compromised WebView claims a decision, a `verified` flag or `enforced` | No operation accepts a decision, capability change or `verified` flag. Strict wire types reject unknown fields | SEC-10 | Wire types done. Operation-level test in `P1-D1-03` |
| T11 | [Spoofing] Mock or simulated data shown as real protection | Every object carries `provenance`. Mock never a fallback when the backend is down. Demo builds are not release builds | SEC-09 | Designed (INTERFACES.md, partn.md R3). Test with MockTransport |
| T12 | [Elevation] Approval requests auto-resolve or are approved after expiry | Finite expiry (2 min default, 10 max), expiry means deny, late resolutions rejected | SEC-07 | Designed. `P3-D1-03` |
| T13 | [Elevation] A revoked contract keeps authorizing | Revocation applies to the next request. Revoking a whole contract stops its sessions | SEC-08 | Designed. `P5-D1-02` |
| T14 | [Repudiation] The agent's actions can't be reconstructed afterwards | Audit log of every decision, with evaluator version and matched rules | none yet | Not started (`P6-D1-01`) |
| T15 | [Tampering] Audit log edited to hide actions | Out of scope against A5 and A6. Against the agent: the log lives outside agent-writable paths | none yet | Not started. Hash chaining is a possible later addition |
| T16 | [Denial of service] SENTINEL crashes or hangs and the agent continues unprotected | The session is marked not protected and the hook fails closed via `onFailure: "block"` (documented, untested). No silent downgrade | SEC-02 | Not started. Live test listed in [claude-code-hooks.md](../architecture/claude-code-hooks.md) |
| T17 | [Elevation] Actions that never pass a hook (uncovered tools, subagents, MCP outside the gateway) | List uncovered paths as limitations. Only covered paths are claimed. The OS sandbox is the backstop | SEC-03 | Research done (`P3-D1-01`): PreToolUse covers all tools, MCP and subagents. Known gaps: `@` file mentions, skill shell commands, sandboxed network requests. Mitigations and live tests in [claude-code-hooks.md](../architecture/claude-code-hooks.md) |

## Residual risks we accept and state publicly

- Anything the agent does through a path SENTINEL does not intercept (T17) is not protected, and the evidence report lists it.
- On platforms without a verified OS mechanism, protection is advisory only and labelled that way.
- Users can approve harmful requests. SENTINEL reduces, but does not remove, approval fatigue.
- A model may propose a reasonable-looking but over-broad contract. The user is the final check, helped by the Blast Radius view.

## Review

Revisit this document when `P3-D1-01` and `P4-D1-02` report, and before every release. Update the status column in the same PR as the mitigation.
