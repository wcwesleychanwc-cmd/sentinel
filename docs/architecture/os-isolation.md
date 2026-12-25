# OS isolation options per platform

Research for `P4-D1-02`, 2026-12-20. The Linux, Windows and WSL2 sections are read-only research: nothing was compiled or run in a sandbox. Items marked *(inference)* are reasoning from the sources, not stated by them. Items marked *(unconfirmed)* could not be checked against a primary source. The macOS mechanism is built and was checked on 2026-12-24, see [the macOS section](#macos-built-2026-12-24). Only the macOS cell in [TESTING.md](../../TESTING.md) is verified.

## Claude Code's own sandbox is not enough on its own

Claude Code sandboxes its Bash tool: Seatbelt on macOS, bubblewrap and seccomp on Linux and WSL2 ([sandboxing](https://code.claude.com/docs/en/sandboxing)). Its own docs say it "isn't a security boundary". It is off until turned on, and by default runs commands unsandboxed when the sandbox is unavailable. Read, Edit, Write, hooks and MCP servers run outside it. If SENTINEL reuses it, pin these settings: `sandbox.failIfUnavailable: true`, `sandbox.allowUnsandboxedCommands: false` and `sandbox.network.strictAllowlist: true`. **The SENTINEL boundary must wrap the whole `claude` process, not only Bash** *(inference; needs a test)*.

## Options

| Platform | Filesystem | Network | Child processes | Privilege | Notes |
|----------|-----------|---------|-----------------|-----------|-------|
| macOS | `sandbox-exec` with a generated deny-default profile. **Built** (see below) | Allow only a localhost proxy port | Inherited by children, checked by SEC-12 | None | Apple marks `sandbox-exec` deprecated; it is present on macOS 27.2.1. App Sandbox, Endpoint Security and Network Extension need entitlements: out of scope |
| Linux | Landlock, through the [`landlock`](https://crates.io/crates/landlock) crate 0.4.8 (MIT OR Apache-2.0) | Landlock TCP connect by port only (ABI 4+). No hostnames | seccomp filters inherit; Landlock inheritance to verify by test | None; needs `no_new_privs`, kernel 5.13+ | bubblewrap is the alternative; Ubuntu 24.04+ AppArmor can block unprivileged user namespaces |
| Windows native | AppContainer *(stretch: changes user ACLs; admin needs unconfirmed)* | AppContainer has network all-or-nothing; WFP is likely admin | Job Object with `KILL_ON_JOB_CLOSE` (lifecycle only) | Job Objects: none | Claude's docs say to use WSL2 on Windows for sandboxing |
| WSL2 | Linux recipe inside the distro, excluding `/mnt/c` | Linux recipe | Linux recipe | None inside the distro | `[interop] enabled=false` is needed, or a sandboxed process could start `powershell.exe` *(inference)*. WSL1 unsupported |

Environment scrubbing is the same on every platform: SENTINEL builds the child environment with an explicit allowlist (`Command::env_clear()` plus named variables).

## Recommendation for this build

1. **macOS:** built, as `sandbox-exec` deny-default profile with a local proxy for the network. See below. Labelled "deprecated mechanism, re-test on each macOS release".
2. **Linux:** Landlock. Probe the ABI at start and **refuse to start a protected session** if the kernel lacks it (fail closed).
3. **WSL2:** the Linux recipe, with launch-time preconditions that fail closed (interop off, no `/mnt/c`).
4. **Windows native:** Job Objects for lifecycle only. Filesystem and network enforcement is **unsupported** in this build.
5. **Hostname allowlists** are enforced only by the proxy, for proxy-aware clients. Kernel mechanisms see IPs, ports and paths only.

Minimum tests per enforced platform: a write outside the workspace fails, a direct connect to a public IP fails, the proxy path works, a child process inherits the restriction, and a secret variable is absent from the child environment.

## macOS (built, 2026-12-24)

**Status:** built in `crates/sentinel-sandbox/src/isolation.rs` (the profile) and `proxy.rs` (the network filter), and started by `apps/desktop/src-tauri/src/sessions/live.rs`. Checked by hand on macOS 27.2.1 with Claude Code 2.1.358, and by SEC-12 (`tests/security/tests/sec12_os_isolation.rs`, macOS only). SEC-12 also runs in CI (`rust-test-macos`). Apple marks `sandbox-exec` deprecated, so re-test on each macOS release.

What it does, for a session that SENTINEL starts:

- A deny-default profile built from the contract. Reads and writes are open only where the contract opens them, plus the session's own temporary folder and Claude's own state. Lines that deny come last, because a later line wins.
- The only network is `EgressProxy` on a loopback port. It asks the authorizer before each connection. It allows `api.anthropic.com:443` and `platform.claude.com:443` (Claude Code needs them) and the contract's network rules. It judges a tunnel by its CONNECT host, not by the TLS name inside.
- The only Unix socket Claude may connect to is the hook socket.
- Claude starts with `--setting-sources ""` (no user, project or local settings), an empty MCP configuration, and only the settings SENTINEL writes, with the hook registered and `onFailure: "block"`.
- The environment is built from an allowlist. Secret variables are removed.
- A start check runs before every start (`limits_hold` in `live.rs`). It tries to read, write and connect outside the limits, and each must fail. Each has a control inside the limits that must work. If an outside attempt gets through, Claude is not started.

What was learned, most of it from a test or a probe that failed first:

- **`system.sb` is not imported.** It opens many system services, and a later deny does not close them. The profile lists the few read paths it needs instead.
- **A short list of Mach services is open,** each for a reason: `com.apple.SecurityServer` (keychain sign-in), `com.apple.system.opendirectoryd.libinfo` (user names for git, node and python), `com.apple.trustd.agent` and `com.apple.TrustEvaluationAgent` (certificate checks for claude and curl). Everything else is closed. The keychain service being open means keychain items that `/usr/bin/security` may read without asking are reachable. That is a known limit.
- **A `file-write*` deny loses to a rule that names one write operation,** whatever the order of the lines. So each deny names every write operation that an allow above it could grant (`NO_WRITE`).
- **Unlink comes with write only for ordinary files the agent may also read.** Programs save by renaming a new file over the old one, and keeping the name does not protect a file that can be emptied. A file the agent may not read could be moved somewhere it can read. Other files need a delete rule in the contract.
- **Renaming a folder above a closed path would take the path out from under its rule.** Every ancestor of a closed path gets a deny on unlink (`pin_ancestors`), and a glob rule pins the folders it matches (`pin_glob`), while files beside them can still be renamed.
- **A `.git` file names a real repository folder elsewhere,** and git runs the hooks and config found there. The folder it names is closed too. Folders named `.claude`, `.mcp.json` and the `.git` parts that run code (hooks, modules, worktrees, commondir, config) are closed in the workspace.
- **Claude's own state is readable, its configuration is not writable.** Only the state folders Claude writes to run are writable (cache, debug, sessions, and so on). Settings, hooks, agents, skills, commands, plugins and instructions stay closed. Session scripts that later sessions would source are closed too.
- **Hard links** to a denied file that already exists under another name stay readable. Known limit.
- **File limits are fixed at launch.** Removing a file permission or adding a file restriction through the drill stops the managed session. Start a new session to apply the changed profile. Other rule changes reach the hook and proxy on the next request.

Known limits, from the code's own notes: keychain items as above; the arguments and environment of other non-Apple processes are readable (macOS gives no profile rule for `KERN_PROCARGS2`); a hard link as above; the proxy's `localhost` includes this machine's own addresses, so another program on the proxy's port number on one of them is reachable; certificate services run outside the limits. The full list and the threat rows are in [THREAT_MODEL.md](../threat-model/THREAT_MODEL.md).

## Unconfirmed

Seatbelt child inheritance from an Apple source; Landlock ABI 4 kernel version (believed 6.7); bubblewrap flag details; whether AppContainer and WFP need admin; `rappct` crate maintenance.

Hook-level coverage is in [claude-code-hooks.md](claude-code-hooks.md).
