# Architecture

Status: **Partly built.** The contract, policy, approval, audit, hook, session and desktop parts exist and are tested. On macOS, sessions that SENTINEL starts run inside operating system limits, verified by a manual run (see [TESTING.md](TESTING.md)). Sessions started by hand are simulated. Linux and Windows have no session limits, so their platform enforcement stays a hypothesis until tested. Parts marked "planned" below do not exist yet.

SENTINEL is a modular monorepo, not microservices. A single Rust backend, running inside a Tauri 2 desktop app, is the only component that makes security decisions.

## Components

| Component | Responsibility | Owner |
|-----------|----------------|-------|
| `sentinel-core` | Orchestration, shared domain logic, startup wiring | D1 |
| `sentinel-contracts` | SecurityContract and PolicyRule model, validation, deny-by-default defaults | D1 |
| `sentinel-policy` | Deterministic rule evaluation to PolicyDecision, evaluator versioning | D1 |
| `sentinel-sessions` | ProtectedSession lifecycle and state machine | D1 |
| `sentinel-sandbox` | Workspace boundary, path, host and shell normalization, environment scrubbing, and on macOS the operating system limits (a `sandbox-exec` profile built from the contract) and the egress proxy for sessions SENTINEL starts. Linux and Windows limits are not built | D1 |
| `sentinel-audit` | SecurityEvent log (SQLite), history queries, EvidenceReport generation | D1 |
| `sentinel-ipc` | Hook protocol and socket server, and the `Authorizer` that decides each request and runs the approval wait | D1 |
| `integrations/claude-code` | Authorization hook. Forwards ActionRequests to the backend and enforces the answer | D1 |
| `integrations/mcp-gateway` | Planned. MCP proxy built on the official MCP SDK, forwarding tool calls for authorization | D1 |
| `integrations/ollama` | Local model client (required feature). Produces advisory proposals only | D1 |
| `integrations/ai-accounts` | Drafting with the user's own signed-in Claude Code or Codex, with consent for each request. Advisory proposals only | D1 |
| `integrations/cloud-models` | Optional cloud providers with the user's own API key, off by default. Not tested with the real services | D1 |
| `apps/desktop/src` | React UI: navigation, contract editor, AI drafting, approvals, Blast Radius, evidence, settings | D2 |
| `apps/desktop/src-tauri` | Tauri shell: hosts the hook server and the audit log, starts and stops sessions (macOS), and exposes the [INTERFACES.md](INTERFACES.md) commands | D1 |
| `packages/shared-types` | TypeScript types for the interface contract | Both |

## Data flow

```text
user intent (natural language)
  -> generate_proposed_contract        [Proposed contract, status "proposed", advisory]
  -> user review and explicit approval [no auto-apply]
  -> create_contract (user_confirmed)  [SecurityContract, status "active"]
  -> start_session                     [ProtectedSession, state machine]
  -> agent action (hook or MCP call)   [ActionRequest]
  -> Rule evaluation                    [PolicyDecision: allow | deny | require_approval]
       require_approval -> ApprovalRequest (expires, default deny)
  -> controlled execution              [only if allowed; otherwise blocked]
  -> SecurityEvent + audit log         [sentinel-audit]
  -> EvidenceReport                    [export, provenance-labelled]
```

## Trust boundary

```mermaid
flowchart LR
  subgraph Untrusted["Untrusted or advisory"]
    AG["Claude Code and its tool calls"]
    LM["Local or cloud model, proposals only"]
    UI["React UI in WebView, no decisions"]
  end
  subgraph Core["Trusted core: Rust backend"]
    SHIM["Integration shims (forward only)"]
    IPC["sentinel-ipc"]
    POL["sentinel-policy (deny by default)"]
    SES["sentinel-sessions"]
    SBX["sentinel-sandbox"]
    AUD["sentinel-audit (SQLite)"]
  end
  OS["OS processes and file system"]
  AG -->|hook / MCP call| SHIM --> POL
  UI -->|Tauri commands and events| IPC
  IPC --> POL
  IPC --> SES
  IPC --> AUD
  LM -.->|proposals only| IPC
  SES --> SBX --> OS
  AG -.->|child processes| SBX
```

Anything on the untrusted side may send requests. None of it can set a PolicyDecision, change an approved contract without the user, or mark a platform as enforced.

## Enforcement vs advisory

- **Enforced:** the mechanism blocks the action even if the agent tries to avoid it. Example: a hook that refuses a tool call, or an OS confinement that denies a file open. Only enforced capabilities with a passing enforcement test count as protection.
- **Advisory:** the mechanism informs, warns or records, but the agent can bypass it. Example: a warning shown in the UI, or a model suggestion. Advisory is never labelled as protection.
- **Unsupported:** the platform cannot provide the capability. It is reported as such and never silently downgraded.

`EnforcementCapabilities` reports each of these per platform, with a `verified` flag that defaults to false.

## Per-platform enforcement model (hypotheses)

| Platform | Candidate mechanisms | Status |
|----------|----------------------|--------|
| macOS | Claude Code hook for tool authorization. OS-level limits from a `sandbox-exec` profile for sessions SENTINEL starts, with an egress proxy and a start check. Built; verified locally on macOS 27.2.1 (2026-12-24) and tested in CI (`rust-test-macos`) | Enforcement verified. The run with real Claude is manual |
| Linux | Claude Code hook only. Filesystem and process confinement via kernel features (Landlock or similar) is researched, not built | Unverified |
| Windows native | Claude Code hook. Process confinement (job objects or AppContainer-style), feasibility TBD. May be advisory-only | Unverified |
| Windows WSL2 | Protected sessions run inside a WSL2 Linux environment and reuse the Linux mechanisms. Depends on WSL2 being present | Unverified |

## Open technical risks

The full threat analysis is in [docs/threat-model/THREAT_MODEL.md](docs/threat-model/THREAT_MODEL.md).

| Risk | Why it matters | Next step | Owner |
|------|----------------|-----------|-------|
| Cedar fit | Cedar was evaluated in `P2-D1-01` and not adopted: a forbid that errors is skipped, so a permit can still allow, and `like` lets `*` cross `/`. Matching is plain Rust in `P2-D1-03` (`crates/sentinel-policy`), and a malformed rule fails the whole evaluation closed | Path normalization before evaluation (`P4-D1-01`). Results are deterministic in-process only; not tested across processes or platforms | D1 |
| Claude Code hook coverage | Hooks fail open by default, and some actions (`@` mentions, skill shell commands) never reach PreToolUse. Shell execution can bypass per-tool rules | Coverage table in [docs/architecture/claude-code-hooks.md](docs/architecture/claude-code-hooks.md). Three live runs are recorded in [integrations/claude-code/live](integrations/claude-code/live/RESULTS-2026-12-23-app.md). Enforce at the OS layer, not only at the hook | D1 |
| Windows native isolation | No practical unprivileged filesystem or network mechanism found for this build ([docs/architecture/os-isolation.md](docs/architecture/os-isolation.md)) | Job Objects for lifecycle only. Native Windows enforcement unsupported; WSL2 uses the Linux recipe | D1 |
| Sandbox escapes | Confinement may be bypassed through allowed resources, child processes or kernel bugs. On macOS the limits do not cover keychain items, other programs' arguments, hard links to denied files and certificate services (see the threat model) | Security tests in `tests/security/` (SEC-12 on macOS). State residual risk in [SECURITY.md](SECURITY.md) | D1 |
| macOS `sandbox-exec` | Apple marks the mechanism deprecated. A later macOS release could change what the profile allows | Re-run the SEC-12 tests on each macOS release. A mechanism change needs a new row in [TESTING.md](TESTING.md) | D1 |
| MCP gateway | Not built. MCP tools are checked by name through the Claude Code hook, not by their arguments | The official SDK (`rmcp` 3.16.0) passed the `P0-D1-03` check. The gateway is not in this release | D1 |
| Model latency and quality | Could slow contract proposals. Output is untrusted | Output is always advisory and validated by `validate_contract`. Templates are the fallback | D1 |
| Data sent to an AI provider | When Claude Code, Codex or Antigravity drafts a contract, the task description and workspace path leave the machine. With a cloud API key, only the task description | Consent for each request to a signed-in tool, consent per provider for API keys, no automatic fallback. Keys stay in the OS keychain (`P6-D1-04`) | D1 |

## Logical target layout

This is the planned layout. A directory is created only when it holds real content, so `integrations/mcp-gateway`, `policies` and some `tests` folders do not exist yet.

```text
apps/desktop/{src, src-tauri}
crates/{sentinel-core, sentinel-contracts, sentinel-policy, sentinel-sessions,
        sentinel-sandbox, sentinel-audit, sentinel-ipc}
integrations/{claude-code, ai-accounts, mcp-gateway, ollama}
packages/shared-types
policies/{schemas, templates}
tests/{unit, integration, security, performance, fixtures, ui}
demo/
docs/{architecture, user-guide, threat-model, compatibility}
```
