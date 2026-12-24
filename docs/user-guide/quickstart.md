# Quickstart (draft)

SENTINEL is in active development for ForgeHacks. **Nothing is enforced on any platform yet**: see the matrix in [TESTING.md](../../TESTING.md). This guide shows how to try what exists today.

## 1. Try the desktop app (mock data)

Requires Node 26.13.1 and pnpm 12.30.1.

```sh
npx -y pnpm@12.30.1 install --frozen-lockfile
npx -y pnpm@12.30.1 --filter @sentinel/desktop exec vite
```

Open the printed URL. A banner says "Demo mode: mock data. This is not real protection." Everything you see is synthetic.

- **Contracts:** browse contracts and their rules. "New contract" opens the editor: new rules start as deny, "Check with backend" shows the backend's validation errors next to each field, and Create asks for confirmation first.
- **Revoke:** revoke a whole active contract, or a single allow rule. The app shows only what the backend returns.
- **Approvals:** pending requests show a countdown and Approve / Deny. Approving allows one action once; no answer in time means deny.
- **Safety drill:** checks the current contract against 20 known attacks and offers rules that close the gaps. Nothing is run, and a full score is not a guarantee.
- **Outside-content banner:** appears after the agent reads a web page or uses an MCP tool. Commands and new sites then wait for you until you clear it.
- **Evidence:** shows the audit history and exports a report.
- **Settings:** turns on a local AI model for drafting contracts. The model only suggests and never decides.

The app works fully from the keyboard: start with the "Skip to main content" link, and use Tab and Enter.

## 2. Use the real app with Claude Code (macOS or Linux)

Follow "Connect it to Claude Code" in the [README](../../README.md). The app then uses the real backend: approvals, contracts, revoking, AI drafts, the audit log and evidence export.

## 3. Try the hook without the app (developers, macOS or Linux)

The Claude Code hook can ask a development server that makes real decisions from a synthetic contract. It is simulated, not protection. Follow [integrations/claude-code/live/README.md](../../integrations/claude-code/live/README.md) and [integrations/claude-code/README.md](../../integrations/claude-code/README.md) (register the hook with `"timeout": 150` and `"onFailure": "block"`).

With the example contract:
- reading or writing inside the workspace and `ls` are allowed;
- reading `secret.txt` with Claude Code's Read tool is denied. Shell rules match the program, not its arguments, so any program you allow (such as `cat`) could still read it;
- `git` waits for you to type `approve apr_…` or `deny apr_…` on the server's terminal;
- anything not listed is denied.

## What is not there yet

- Operating-system isolation. An allowed program runs with your full rights.
- Real sessions: the app uses a simulated one.
- Windows native: the workspace sandbox refuses to run (fail closed).

## Reporting a problem

Open an issue on GitHub. Never paste secrets, tokens or private logs.
