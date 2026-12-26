# Demo script (3 minutes, draft)

`P8-D2-01`. Drafted by Developer 1 around the real app; Developer 2 owns this file and can change anything. **Every claim below must match a passing test or a recorded run.** Only macOS sessions that SENTINEL starts are verified in [TESTING.md](../TESTING.md), so claim nothing for other platforms.

## Who records what

| Scenes | Where | Why |
|--------|-------|-----|
| 1 and 2 | Developer 1's Mac, voiced by Developer 2 | The Windows app can't create a contract, run the drill or draft (R30 in [partn.md](../partn.md)) |
| All others | Developer 1's Mac, voiced by Developer 1 | Sessions work on macOS only |
| Edit and captions | Developer 1 | |

## Set up (Mac)

The [rehearsal](README.md) has the exact contract and requests, in the order that works. Only Claude's own web tools turn on the outside-content lock. A shell download does not.

1. Build and open `SENTINEL.app` as the [README](../README.md) says, under "Run Claude Code in a session (macOS)". Sign in to Claude Code first.
2. Make an empty folder with made-up files: `notes.txt`, and `secret.txt` with a fake value.
3. On **Sessions**, choose that folder. On **Contracts**, create a contract with these rules: read in the folder, deny reading `secret.txt`, allow the commands `ls` and `cat`, allow the site `example.com:443`.
4. Put the app and the Terminal window side by side, with a large font.
5. Do one full practice run, then restart the app. Everything created in the app is lost when it closes, so do step 3 again.

Scene 2 sends one short request to Claude, and scenes 3 to 5 use a few more.

## Script

| Time | Scene | Show | Say |
|------|-------|------|-----|
| 0:00–0:15 | Problem | The SENTINEL window | "AI coding agents can read your files, run commands, and go online, all with your permissions. SENTINEL puts a contract in between. If I didn't allow it, it doesn't run." |
| 0:15–0:45 | 1. Safety drill | **Run safety drill**. Point at how many get through. **Close these gaps…**, then **Add rules**. Read the resulting counts from the screen | "So, is the contract any good? The safety drill checks it against 20 known attacks, without actually running any of them. Right now, four get through. One click adds the rules that stop them. And now, none do. It's a fixed list, though, so it's not a promise that nothing can ever go wrong." |
| 0:45–1:10 | 2. AI drafts, you decide | **Draft with AI**. Type "Fix the failing tests in src". Pick Claude Code, agree to send it, show the draft and what changes. Cancel | "Writing rules by hand is slow, so I can ask AI for a first draft. It sends my task and the folder path, and only after I agree. And a draft is just a suggestion. Nothing is allowed until I create the contract." |
| 1:10–1:30 | 3. Start Claude | **Sessions**, **Start session**. Claude opens in Terminal. Point at "Enforced by your operating system" | "On a Mac, SENTINEL starts Claude for me, inside limits that macOS itself enforces." |
| 1:30–2:00 | 4. The system says no | In Claude: "Read notes.txt, then run cat secret.txt." The first works. Show the refusal in Terminal alongside the policy allow in **Live Lens**. Don't ask for the Read tool on secret.txt before this: after a hook denial Claude may decline to try `cat` | "Claude can read my notes, because the contract says so. It's allowed to use the cat command too, but not on my secret file. So the Mac refuses to open it." |
| 2:00–2:30 | 5. A web page can't take over | "Fetch example.com with the WebFetch tool and tell me the title, then run ls." The banner appears, and `ls` waits. Approve it, and it runs | "Web pages can hide instructions meant for an AI. So once Claude reads one, its commands wait for me. Even ls, which I'd already allowed. I approve it once, and it runs." |
| 2:30–2:42 | 6. Evidence | **Evidence**, then **Export evidence report** | "Every decision SENTINEL makes is recorded on my computer, without the commands or the prompts." |
| 2:42–3:00 | Honest close | The platform table in the README, then the repository link | "SENTINEL is a working prototype, and these limits only work on macOS for now. AI drafts the rules, plain Rust code decides, and I stay in charge." |

## What backs each scene

| Scene | Evidence |
|-------|----------|
| 1 | `crates/sentinel-ipc/src/drill.rs` tests, `apps/desktop/src-tauri/tests/safety.rs` |
| 2 | `apps/desktop/src-tauri/tests/contracts.rs`. Real drafts with both accounts on macOS are noted in [STATUS.md](../STATUS.md) |
| 3 and 4 | `tests/security/tests/sec12_os_isolation.rs`, `apps/desktop/src-tauri/tests/sessions.rs` and the [live run of 2026-12-24](../integrations/claude-code/live/RESULTS-2026-12-24-session.md) |
| 5 | `tests/security` (SEC-11) and the [live run of 2026-12-23](../integrations/claude-code/live/RESULTS-2026-12-23-app.md) |
| 6 | `apps/desktop/src-tauri/tests/audit.rs` |

## Before recording

- [ ] The numbers you say match the screen. The drill score depends on the contract.
- [ ] Any "Simulated" or "Mock data" label is visible and not cropped out.
- [ ] No real secrets, tokens, names, email addresses or private paths on screen. The terminal prompt and folder paths can show a username.
- [ ] Say "blocked" or "waits for you", never "protects your computer".
- [ ] The final video is 3:00 or less.
