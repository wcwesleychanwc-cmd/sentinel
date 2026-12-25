# Live run in a session SENTINEL started, 2026-12-24

`P4-D1-02`, `P7-D1-01`. One recorded manual run with real Claude Code, not an automated test. The automated checks of the same limits are in [sec12_os_isolation.rs](../../../tests/security/tests/sec12_os_isolation.rs) and [sessions.rs](../../../apps/desktop/src-tauri/tests/sessions.rs).

Unlike the [earlier](RESULTS-2026-12-20.md) [three](RESULTS-2026-12-21-approvals.md) [runs](RESULTS-2026-12-23-app.md), SENTINEL started Claude Code itself, inside operating system limits built from the contract.

## Setup

- macOS 27.2.1, Claude Code 2.1.358, model Haiku 5.5. About 11 requests.
- The app's own session code started Claude, run from a test program instead of the app window. A script typed the task into Claude's terminal. The Start button in the app window was not part of this run.
- Synthetic files only: `notes.txt`, and `secret.txt` with a made-up value.
- The contract: read and write in the folder, deny `secret.txt`, allow the commands `ls`, `cat` and `curl`, allow the site `example.com:443`.

## Results

| Action | Hook | macOS or the network filter | Outcome |
|--------|------|-----------------------------|---------|
| Read, Write and Edit in the folder | allow | allowed | Worked |
| Read `secret.txt` with the Read tool | deny | not reached | Blocked by the hook |
| Bash `cat secret.txt` | allow (`cat` is allowed) | "Operation not permitted" | Blocked by macOS |
| Bash `ls` on the Documents folder | allow (`ls` is allowed) | "Operation not permitted" | Blocked by macOS |
| Bash `curl` to `example.org` | allow (`curl` is allowed) | 403 | Blocked by the network filter, and recorded |
| Bash `curl` to `example.com` | allow | 200 | Worked |

Stopping the session ended Claude.

## What we learned

- **The limits cover what the hook can't see.** Shell rules look at the program, not its arguments, so the hook allows `cat secret.txt`. The operating system still refuses the file.
- An earlier try stalled on Claude Code's own permission questions, so sessions now tell Claude Code that SENTINEL's hook is the one that decides.

## Not covered

- Starting from the app window, Linux, Windows, and other Claude Code versions.
- The known limits of sessions, listed in the [README](../../../README.md#known-limits).
