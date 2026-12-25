# Quickstart

SENTINEL is in active development for ForgeHacks. It is a working prototype: it checks Claude Code's actions, but **no platform counts as protected yet** (see the matrix in [TESTING.md](../../TESTING.md)). This guide shows how to try what exists today.

## 1. Try the desktop app (mock data)

Requires Node 26.13.1 and pnpm 12.30.1.

```sh
npx -y pnpm@12.30.1 install --frozen-lockfile
npx -y pnpm@12.30.1 --filter @sentinel/desktop exec vite
```

Open the printed URL. A banner says "Demo mode: mock data. This is not real protection." Everything you see is synthetic.

The menu on the left has six screens: **Status**, **Contracts**, **Safety drill**, **Approvals**, **Evidence** and **Settings**.

**Status** is the overview: how many actions were blocked, allowed or approved by you, the active contract, and the newest events. It updates by itself, and **Pause updates** stops that.

The app has a light and a dark theme. It follows your computer until you pick one with the button at the top right or in **Settings**.

The app works fully from the keyboard: start with the "Skip to main content" link, and use Tab and Enter. **Ctrl+K** (or ⌘K) opens a search box that takes you to any screen, and **Alt** with a number opens a screen in menu order. No shortcut approves, creates, revokes or clears anything.

In the demo, both AI accounts show as signed out, so use "Built-in template (no AI)" to try drafting.

## 2. Use the real app with Claude Code (macOS or Linux)

Follow "Connect it to Claude Code" in the [README](../../README.md). The app then uses the real backend. The screens below look the same with mock data.

### Get a contract

On **Contracts**:

- **Draft with AI** writes a first version for you.
  1. Describe the task, then choose who drafts it: **Claude Code**, **Codex**, **Local model** or **Built-in template (no AI)**.
  2. Claude Code and Codex use your existing sign-in. They ask you to agree each time, because your task description and the workspace path are sent to that company.
  3. Press **Draft contract** and read every rule. **Show blast radius** lists what the draft adds and removes.
  4. Press **Create contract…**, then **Create**. Until then the draft allows nothing. Creating it replaces the current contract and denies any approvals still waiting.
- **New contract** opens an empty editor. New rules start as deny. **Check with backend** shows problems next to each field.
- **Revoke contract…** and **Revoke rule…** take permissions away. The next request sees the change.

The search box finds a contract by its name or by any of its rules. Created contracts and revokes last until you close the app.

### Test it: Safety drill

1. Press **Run safety drill**. It checks your current contract against 20 known attacks. Nothing is run, and no AI is used.
2. Each attack is marked **Blocked**, **Asks you first** or **Gets through**.
3. If some get through, **Rules to add** lists the fixes. Press **Close these gaps…**, then **Add rules**. They only block or ask, never allow, and you can't undo them in the app.

It is a fixed list. A full score doesn't mean nothing can go wrong.

### Answer requests: Approvals

Sensitive actions wait here with a countdown. **Approve** allows one action once. **Deny**, or no answer within two minutes, blocks it. On other screens a banner tells you something is waiting, and **Review** takes you there.

### The outside-content banner

After Claude reads a web page or uses an MCP tool, a banner says "Claude read outside content". From then on, commands and new sites wait for your approval, even ones your contract allows, because a page can hide instructions meant to trick Claude.

Press **Clear…**, then **Clear**, if you trust what Claude read or have started a new Claude session. Pages fetched by an allowed program such as `curl` don't turn the banner on.

### Remove what isn't used

On an active contract, press **Find unused rules**. The app compares your allow rules with what Claude really did. **Remove … unused rule(s)…**, then **Remove**, takes the unused ones away. Claude may be blocked if it needs one later.

### See what happened: Evidence

**Audit history** lists each decision the backend made, without commands or prompts. Open one to see the rules behind it. Search the messages, or filter by category and severity; this covers the events already loaded. Calls the hook refuses itself, such as a web search, are blocked but not listed. **Export evidence report** writes a Markdown or JSON file and shows where it is. The report lists what is not verified.

### Settings

To draft with a model on your own computer, start LM Studio or Ollama, tick **Use a local AI model**, fill in the server address and model name, and press **Save and check**. Only addresses on this computer are accepted, and the settings are forgotten when the app closes. Small models often write a rule SENTINEL rejects. If that happens, try again or use the template.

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
- Windows: you can look around with mock data, but the hook denies everything.

## Reporting a problem

Open an issue on GitHub. Never paste secrets, tokens or private logs.
