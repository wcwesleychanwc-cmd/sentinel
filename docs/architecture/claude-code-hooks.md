# Claude Code integration: hook coverage and failure behaviour

Research for `P3-D1-01`, 2026-12-20. Source: the official Claude Code documentation at https://code.claude.com/docs/en/ (pages: hooks, permissions, permission-modes, settings, settings-reference, managed-settings, sandboxing, cli-reference, headless). Local version: `claude --version` = **2.1.352**. What the live runs have checked since is listed at the end. Nothing here is a protection claim (see [TESTING.md](../../TESTING.md)).

## Enforcement point

| Fact | Source page |
|------|-------------|
| `PreToolUse` runs before a tool call executes and can block it | hooks |
| It covers built-in tools (`Bash`, `Read`, `Write`, `Edit`, `Glob`, `Grep`, `Agent`, `WebFetch`, `WebSearch`, …) and every MCP tool | hooks |
| Subagents' tool calls fire the same configured hooks, with `agent_id` and `agent_type` in the input | hooks |
| Input includes `session_id`, `cwd`, `permission_mode`, `tool_name`, `tool_input`, `tool_use_id` | hooks |
| Deny: exit code 2 (stderr is the reason) or JSON `permissionDecision: "deny"`. With several hooks, `deny` wins | hooks |
| A hook `allow` does not bypass configured deny and ask rules | hooks, permissions |

## Failure behaviour: fail open unless configured

| Fact | Source page |
|------|-------------|
| By default a hook that crashes, can't start, exits with a code other than 0 or 2, prints invalid JSON, or times out does **not** block: the action proceeds | hooks |
| `"onFailure": "block"` makes those failure cases block the action (v2.1.295 or later; local 2.1.352 qualifies) | hooks |
| Default timeout for command hooks is 600 seconds. No maximum is documented | hooks |

**Decision:** SENTINEL's hook is a `PreToolUse` command hook with matcher `"*"`, `"onFailure": "block"`, an explicit `timeout` (150 seconds, longer than the approval window), and deny by exit code 2. Without `onFailure: "block"` it would fail open (T2, T16). Checked live on 2.1.352: a hook that exits 1 or whose file is missing blocks the call with this setting, and lets it through without it ([record](../../integrations/claude-code/live/RESULTS-2026-12-20.md)).

## Coverage gaps (actions that do not reach PreToolUse)

| Gap | SENTINEL response |
|-----|-------------------|
| Files referenced with `@` in a prompt are read with no tool call | Launch sessions with `CLAUDE_CODE_DISABLE_FILE_MENTIONS=1` |
| Shell commands injected by skills | Also hook `PreSkillShellCommand` |
| `Agent` with `isolation: "remote"` runs in a cloud environment, where this local hook does not apply | The hook denies `Agent`/`Task` unless `isolation` is absent, null or `worktree` |
| `Monitor` commands: with a `Bash` matcher, a hook runs but its `allow` has no effect | Probably covered by the `"*"` matcher; verify in live test |
| Network requests from sandboxed commands get no `PermissionRequest` hook | Network control comes from the OS layer |
| The hook sees a Bash command string, not its effects | Shell rules match program names only; real limits come from the OS layer (T4) |

## Bypass risks

| Fact | Source page |
|------|-------------|
| Settings precedence, highest first: managed, command line (`--settings`), local project, shared project, user. Hook lists are combined | settings |
| Writes to `.claude/` are allowed in `bypassPermissions` mode | permission-modes |
| `disableAllHooks` turns non-managed hooks off | settings-reference |
| Managed-only keys: `allowManagedHooksOnly`, `permissions.disableBypassPermissionsMode` | managed-settings |
| `--bare` skips non-managed hooks | headless |

**Decisions:**

1. **Standard mode:** the SENTINEL launcher starts Claude Code with `--settings` carrying the hook. A session counts as monitored only when the launcher started it with the hook present. A plain `claude` run outside SENTINEL is not protected, and the UI must say so.
2. **Hardened mode (optional, needs admin):** a managed settings file with the hook, `allowManagedHooksOnly: true` and `permissions.disableBypassPermissionsMode`. Without it, an agent in `bypassPermissions` mode could edit settings and remove the hook (T5).

## Checked in live runs

macOS, Claude Code 2.1.352 and 2.1.355, manual runs. See [the records](../../integrations/claude-code/live/RESULTS-2026-12-23-app.md).

- A failing or missing hook blocks the call when `onFailure: "block"` is set on the hook command.
- `PreToolUse` runs with `--dangerously-skip-permissions`: the hook was the only gate in every run, and it blocked calls.
- A subagent's web request reached the hook.

## Still not checked

1. The `"*"` hook with `onFailure: "block"` when the script times out or prints bad JSON.
2. Whether a `claude` process started from the agent's own Bash tool runs without SENTINEL's hook.
3. Whether `CLAUDE_CODE_DISABLE_FILE_MENTIONS=1` stops `@` file inclusion.
4. Whether Monitor commands are blocked by the `"*"` hook.

OS-level enforcement is in [os-isolation.md](os-isolation.md).
