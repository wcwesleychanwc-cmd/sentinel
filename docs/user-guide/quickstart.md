# Quickstart

SENTINEL is in active development for ForgeHacks. It is a working prototype. On macOS it starts Claude Code inside operating system limits built from your contract, and that enforcement was checked by hand. **No platform counts as protected in general:** see the matrix in [TESTING.md](../../TESTING.md). This guide shows how to try what exists today.

## 1. Try the desktop app (mock data)

Requires Node 26.13.1 and pnpm 12.30.1.

```sh
npx -y pnpm@12.30.1 install --frozen-lockfile
npx -y pnpm@12.30.1 --filter @sentinel/desktop exec vite
```

Open the printed URL. A banner says "Demo mode: mock data. This is not real protection." Everything you see is synthetic.

The menu on the left has eight screens: **Status**, **Contracts**, **Sessions**, **Live Lens**, **Safety drill**, **Approvals**, **Evidence** and **Settings**.

**Status** is the overview: how many actions were blocked, allowed or approved by you, the active contract, and the newest events. It updates by itself, and **Pause updates** stops that.

The app has a light and a dark theme. It follows your computer until you pick one with the button at the top right or in **Settings**.

The app works fully from the keyboard: start with the "Skip to main content" link, and use Tab and Enter. **Ctrl+K** (or ⌘K) opens a search box that takes you to any screen, and **Alt** with a number opens a screen in menu order. No shortcut approves, creates, revokes or clears anything.

In the demo, both AI accounts show as signed out, so use "Built-in template (no AI)" to try drafting.

## 2. Use the real app (macOS)

Follow "Run Claude Code in a session (macOS)" in the [README](../../README.md). The app then uses the real backend. The screens below look the same with mock data, except where they say otherwise.

### Start a session

1. On **Sessions**, choose the folder Claude may work in. Use an empty folder with made-up files for a first try.
2. On **Contracts**, make a contract for that folder, with **Draft with AI** or **Built-in template (no AI)**. Read the rules, then **Create contract…**, then **Create**. A contract that allows nothing lets Claude do nothing.
3. On **Sessions**, press **Start**. SENTINEL tries the limits on your computer first. If they hold, it opens a Terminal window with Claude in it.
4. Press **Stop** on **Sessions**, then confirm, to close Claude at once. Work Claude already saved stays.

A contract written by hand in a file is simulated, and cannot start a session. Changing folders starts over with a contract that allows nothing.

### Watch it: Live Lens

**Live Lens** shows the events of the current session, newest first. Each row says what happened in words: **Allowed**, **Blocked**, **Approved by you**, **Waiting for you**. The counts at the top come from the same events. **Pause** holds the list still. Live Lens decides nothing.

### Get a contract

On **Contracts**:

- **Draft with AI** writes a first version for you.
  1. Describe the task, then choose who drafts it: **Claude Code**, **Codex**, **Google Antigravity**, **Local model**, an API key you turned on in Settings, or **Built-in template (no AI)**.
  2. Claude Code, Codex and Antigravity use your existing sign-in. The app asks you to agree each time, because your task description and the workspace path are sent to that company.
  3. Press **Draft contract** and read every rule. **Show blast radius** lists what the draft adds and removes.
  4. Press **Create contract…**, then **Create**. Until then the draft allows nothing. Creating it replaces the current contract and denies any approvals still waiting.
- **New contract** opens an empty editor. New rules start as deny. **Check with backend** shows problems next to each field.
  - **Safety level** fills in the rules for you, from **Loose** through **Tensioned**, **Tense** and **Strict** to **Lockdown**, where Claude can only read. Each step allows less than the one before. The levels cover files in your folder, four programs (`git`, `npm`, `pnpm`, `cargo`) and two sites (`docs.rs`, `en.wikipedia.org`). Secret files like `.env` and private keys are denied at every level. Run the **Safety drill** after you create the contract, because some attacks can still be open.
  - **My profiles** lists the sets of rules you saved. Save the rules in the form with **Save profile**, or press **Save as profile** on any contract, one drafted by AI too. They are kept on this computer, and work in other folders.
  - Picking a level or a profile allows nothing yet. Read the rules, change them if you like, then create the contract.
- **Revoke contract…** and **Revoke rule…** take permissions away. The next request sees the change. Revoking the whole contract also ends a running session. Revoking a file rule or adding file restrictions in the drill also stops a managed session. Restart to load the new limits.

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

**Use an API key instead** is an extra option for Anthropic, OpenAI or Google. The key is kept in your system keychain and never shown again. A provider stays off until you agree to send it your task description, and it is off again after a restart. This costs money on your account. Antigravity and API keys are not tested with the real services yet.

## 3. Use your own Claude session (simulated)

This is for developers, on macOS or Linux. SENTINEL does not start Claude here, and there are no operating system limits. Only the hook checks Claude, and the session is simulated, so it is not protection. Follow [integrations/claude-code/live/README.md](../../integrations/claude-code/live/README.md) and [integrations/claude-code/README.md](../../integrations/claude-code/README.md) (register the hook with `"timeout": 150` and `"onFailure": "block"`).

With the example contract:
- reading or writing inside the workspace and `ls` are allowed;
- reading `secret.txt` with Claude Code's Read tool is denied. Shell rules match the program, not its arguments, so any program you allow (such as `cat`) could still read it;
- `git` waits for you to type `approve apr_…` or `deny apr_…` on the server's terminal;
- anything not listed is denied.

## What is not there yet

- Operating system limits outside macOS. On Linux and Windows an allowed program runs with your full rights.
- Sessions that SENTINEL starts on macOS have known limits, such as the keychain and other programs' arguments. See the [README](../../README.md#known-limits).
- Sessions started by hand are simulated.
- Windows: you can look around with mock data, but the hook denies everything.

## Reporting a problem

Open an issue on GitHub. Never paste secrets, tokens or private logs.
