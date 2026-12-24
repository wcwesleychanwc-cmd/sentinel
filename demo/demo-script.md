# Demo script (3 minutes, draft)

`P8-D2-01`. Drafted by Developer 1 around the real app; Developer 2 owns this file and can change anything. **Every claim below must match a passing test or a recorded run.** Nothing here says SENTINEL "protects" a platform: every enforcement cell in [TESTING.md](../TESTING.md) is still Unverified.

## Who records what

| Scenes | Where | Why |
|--------|-------|-----|
| 1 to 5 | Developer 1's Mac | The hook works on macOS and Linux only. On Windows it denies everything |
| Optional: drafting with a local model | Developer 2's PC with LM Studio | Run the probe from partn.md R22. The app can't draft with a local model on Windows yet, so show the terminal, not the app |
| Voice and edit | Either | |

## Set up (Mac)

1. Follow "Connect it to Claude Code" in the [README](../README.md) in an empty folder with made-up files. The example contract already allows `example.com`.
2. Put the app and the Claude Code terminal side by side, with a large font.
3. Sign in to Claude Code first. Scene 2 sends one short request to it, and scenes 3 and 4 use a few more.
4. Start Claude Code with `claude --setting-sources project`, so your own hooks and settings don't get in the way.
5. Start with a fresh app, so the outside-content lock is off and the example contract is active. Everything created in the app is lost when it closes.
6. Do one full practice run, then restart the app.

## Script

| Time | Scene | Show | Say |
|------|-------|------|-----|
| 0:00–0:15 | Problem | Claude Code in a terminal, then the SENTINEL window | "AI coding agents read files, run commands and go online with all your rights. SENTINEL puts a contract in between: if you didn't allow it, it doesn't run." |
| 0:15–0:50 | 1. Safety drill | Safety drill, **Run safety drill**. Point at "6 get through" and the SSH key line. **Close these gaps…**, then **Add rules**. The score changes to 0 get through | "Is my contract any good? The drill tries 20 known attacks against it. Nothing is actually run. Six would get through, like reading an SSH key. One click adds rules that stop them." |
| 0:50–1:20 | 2. AI drafts, you decide | Contracts, **Draft with AI**. Type "Fix the failing tests in src". Pick Claude Code, agree to send it, show the draft and what changes. Cancel, so the example contract stays active | "Writing rules is tedious, so AI does the first draft, using the Claude or Codex account you already have. It can only suggest. Nothing counts until I confirm, and AI never decides what runs." |
| 1:20–1:50 | 3. Allowed and blocked | In Claude Code: "Run ls, then run whoami." `ls` works. `whoami` is blocked, and Claude reads the reason and stops | "Listing files is allowed. This other command isn't. Claude is told what it may do instead, so it doesn't keep trying." |
| 1:50–2:30 | 4. A web page can't take over | "Fetch example.com and tell me the title, then run ls." The banner appears. The same `ls` now waits. Approve it in the app, and it runs | "Web pages can hide instructions for an AI. Once Claude has read one, commands wait for me, even ones I allowed before. This is the same command as a moment ago." |
| 2:30–2:45 | 5. Evidence | Evidence screen with the decisions, then **Export evidence report** | "Every decision is recorded on my computer, without the commands or prompts." |
| 2:45–3:00 | Honest close | TESTING.md table, then the repository link | "It's a working prototype. There is no operating-system isolation yet, and we list what isn't verified. The deciding is done by plain Rust code, with more than 600 tests." |

## What backs each scene

| Scene | Evidence |
|-------|----------|
| 1 | `crates/sentinel-ipc/src/drill.rs` tests, `apps/desktop/src-tauri/tests/safety.rs` |
| 2 | `apps/desktop/src-tauri/tests/contracts.rs`. Real drafts with both accounts on macOS are noted in [STATUS.md](../STATUS.md) |
| 3 and 4 | `tests/security` (SEC-01, SEC-11) and the [live run of 2026-12-23](../integrations/claude-code/live/RESULTS-2026-12-23-app.md) |
| 5 | `apps/desktop/src-tauri/tests/audit.rs` |

## Before recording

- [ ] The numbers you say match the screen. The drill score depends on the contract.
- [ ] The "Simulated" labels are visible and not cropped out.
- [ ] No real secrets, tokens, names, email addresses or private paths on screen. The terminal prompt and folder paths can show a username.
- [ ] Say "blocked" or "waits for you", never "protects your computer".
- [ ] The final video is 3:00 or less.
