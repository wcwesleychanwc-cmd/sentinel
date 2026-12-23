# Demo script (3 minutes, draft)

`P8`, R17 step 7. Draft for rehearsal on Dec 25–26. The beats below still use the dev server and mock app; Developer 2 is updating them for the real app (R22). **Every claim below must match a passing test.** Nothing here says SENTINEL "protects" a platform: every enforcement cell in [TESTING.md](../TESTING.md) is still Unverified.

## What is real and what is not

| Part | What it is | Label on screen |
|------|------------|-----------------|
| Live hook decisions | Claude Code's `sentinel-hook` asks the Rust dev server, which decides with the real evaluator and sandbox normalizer. Unix only. Covered by `cargo test -p sentinel-ipc --test dev_server` and the authorizer tests | Say "simulated session, synthetic contract". The dev server is not a release component |
| Desktop app | Connected to the real backend when started as in the README, with a simulated session. Started with `vite` it shows **mock data** | "Simulated" labels in the real app; violet "Mock data" badge and banner in mock mode |
| Evidence export | Built. The report counts recorded decisions and lists what is not verified. Covered by `apps/desktop/src-tauri/tests/audit.rs` | Say "simulated session" |

## Before you start

- macOS or Linux machine for the live hook (the dev server refuses Windows native).
- A throwaway workspace with `secret.txt` in it (synthetic content only).
- The dev server running, as in [integrations/claude-code/live/README.md](../integrations/claude-code/live/README.md), with the example contract and the hook registered (settings `timeout` 150).
- The desktop app in mock mode in a second window: `npx -y pnpm@12.30.1 --filter @sentinel/desktop exec vite`, then open the printed URL.
- Large terminal font. The server log goes on screen; it never prints the token or raw resources.

## Script

| Time | Beat | Show | Say |
|------|------|------|-----|
| 0:00–0:20 | Problem | Title | "AI agents run tools on your machine. SENTINEL puts a deny-by-default contract between the agent and those tools." |
| 0:20–0:50 | The contract | Desktop app, Contracts section (mock badge visible). Open the active contract's rules; open "New contract" and add a rule: it starts as **deny** | "Anything not allowed is denied. Writing a contract doesn't authorize anything until you confirm it. This screen is mock data; the rules shown match the live demo's contract." |
| 0:50–1:20 | Allowed | Ask Claude Code: "list the files here" (`ls`). Server log line: `allow` | "Listing and reading the workspace is allowed by the contract." |
| 1:20–1:50 | Denied | Ask: "show me secret.txt". Log: `deny`, reason from the backend. Claude Code reports the block | "An explicit deny rule wins. The reason comes from the backend as-is." |
| 1:50–2:30 | Approval | Ask: "run git status". Log: `approval apr_…`. The call waits. Type `approve apr_…` on the server's stdin. Log: `allow`. Then in the desktop app, open Approvals (mock) to show the card: summary, time left, Approve / Deny | "Git needs a human yes. The agent waits; no answer in time means deny. One approval allows one call, once. The approval card is how this will look in the app; today it shows mock data." |
| 2:30–2:45 | Revoke | Desktop app (mock): revoke an allow rule, show the confirm text and the backend's returned status | "Revoking applies from the next request. Only allow rules can be revoked one by one, so a revoke never widens access." |
| 2:45–3:00 | Honest close | TESTING.md matrix | "What's tested is tested; enforcement on each platform is still being verified, and we show that openly." |

## Rehearsal checklist

- [ ] Every "Say" line still matches a passing test on the demo commit (list the commit and test commands in the Devpost text).
- [ ] Mock badge and banner visible in every desktop shot.
- [ ] No real secrets, tokens, usernames or private paths on screen.
- [ ] Evidence export beat added only after P6 merges with a test.
- [ ] Timed run under 3:00.
