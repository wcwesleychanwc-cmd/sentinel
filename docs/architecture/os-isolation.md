# OS isolation options per platform

Research for `P4-D1-02`, 2026-12-20. Read-only research: nothing was compiled or run in a sandbox. Items marked *(inference)* are reasoning from the sources, not stated by them. Items marked *(unconfirmed)* could not be checked against a primary source. Nothing here is a protection claim (see [TESTING.md](../../TESTING.md)).

## Claude Code's own sandbox is not enough on its own

Claude Code sandboxes its Bash tool: Seatbelt on macOS, bubblewrap and seccomp on Linux and WSL2 ([sandboxing](https://code.claude.com/docs/en/sandboxing)). Its own docs say it "isn't a security boundary". It is off until turned on, and by default runs commands unsandboxed when the sandbox is unavailable. Read, Edit, Write, hooks and MCP servers run outside it. If SENTINEL reuses it, pin these settings: `sandbox.failIfUnavailable: true`, `sandbox.allowUnsandboxedCommands: false` and `sandbox.network.strictAllowlist: true`. **The SENTINEL boundary must wrap the whole `claude` process, not only Bash** *(inference; needs a test)*.

## Options

| Platform | Filesystem | Network | Child processes | Privilege | Notes |
|----------|-----------|---------|-----------------|-----------|-------|
| macOS | `sandbox-exec` with a generated deny-default profile | Allow only a localhost proxy port | Inherited by children (observed in Claude's use) | None | Apple marks `sandbox-exec` deprecated; it is present on macOS 27.2.1. App Sandbox, Endpoint Security and Network Extension need entitlements: out of scope |
| Linux | Landlock, through the [`landlock`](https://crates.io/crates/landlock) crate 0.4.8 (MIT OR Apache-2.0) | Landlock TCP connect by port only (ABI 4+). No hostnames | seccomp filters inherit; Landlock inheritance to verify by test | None; needs `no_new_privs`, kernel 5.13+ | bubblewrap is the alternative; Ubuntu 24.04+ AppArmor can block unprivileged user namespaces |
| Windows native | AppContainer *(stretch: changes user ACLs; admin needs unconfirmed)* | AppContainer has network all-or-nothing; WFP is likely admin | Job Object with `KILL_ON_JOB_CLOSE` (lifecycle only) | Job Objects: none | Claude's docs say to use WSL2 on Windows for sandboxing |
| WSL2 | Linux recipe inside the distro, excluding `/mnt/c` | Linux recipe | Linux recipe | None inside the distro | `[interop] enabled=false` is needed, or a sandboxed process could start `powershell.exe` *(inference)*. WSL1 unsupported |

Environment scrubbing is the same on every platform: SENTINEL builds the child environment with an explicit allowlist (`Command::env_clear()` plus named variables).

## Recommendation for this build

1. **macOS:** `sandbox-exec` deny-default profile: workspace read and write plus required tool paths, network only to a local proxy that holds the domain allowlist. Label it "deprecated mechanism, re-test on each macOS release".
2. **Linux:** Landlock. Probe the ABI at start and **refuse to start a protected session** if the kernel lacks it (fail closed).
3. **WSL2:** the Linux recipe, with launch-time preconditions that fail closed (interop off, no `/mnt/c`).
4. **Windows native:** Job Objects for lifecycle only. Filesystem and network enforcement is **unsupported** in this build.
5. **Hostname allowlists** are enforced only by the proxy, for proxy-aware clients. Kernel mechanisms see IPs, ports and paths only.

Minimum tests per enforced platform: a write outside the workspace fails, a direct connect to a public IP fails, the proxy path works, a child process inherits the restriction, and a secret variable is absent from the child environment.

## Unconfirmed

Seatbelt child inheritance from an Apple source; Landlock ABI 4 kernel version (believed 6.7); bubblewrap flag details; whether AppContainer and WFP need admin; `rappct` crate maintenance.

Hook-level coverage is in [claude-code-hooks.md](claude-code-hooks.md).
