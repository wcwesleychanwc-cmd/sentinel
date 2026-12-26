# SENTINEL

**A deny-by-default permission contract between an AI agent and your computer.**

AI coding agents read files, run commands and go online with all your rights. One hidden instruction in a web page can be enough to leak a key or delete work, and people stop reading "Allow this?" prompts.

SENTINEL checks each supported action against a contract you approved, before the action runs. If no rule allows it, the answer is no. AI can help you write the contract, but it never decides what runs. SENTINEL itself runs entirely on your machine, and the first supported agent is Claude Code.

![The Safety drill screen. It reads "19 blocked, 1 asks you first, 0 get through" and lists attacks such as reading a .env file and reading an SSH key, each marked Blocked.](docs/images/safety-drill.png)

*The safety drill, after adding the 6 rules it suggested. Before that, 6 of the 20 attacks would have got through. Shown in a browser connected to the real backend, with made-up data and a simulated session.*

> **Status: working prototype. Enforcement is verified on macOS only, and only for sessions SENTINEL starts.** On macOS, SENTINEL can start Claude Code inside operating system limits built from your contract. Those limits were checked by hand on macOS 27.2.1 on 2026-12-24. CI runs the automated isolation tests. The live Claude run was manual. Linux has the hook only, and Windows denies everything. See the [platform table](#platforms) and [TESTING.md](TESTING.md).

SENTINEL is an entry for ForgeHacks, December 2026 (AI + Cybersecurity).

## Doesn't Claude Code already have permissions and a sandbox?

It does, they are useful, and you can keep using them. SENTINEL is for what they leave to you.

| | Claude Code, built in | With SENTINEL |
|---|---|---|
| A file in the project you didn't mention | [Can be read](https://code.claude.com/docs/en/permissions) without asking, unless you wrote a deny rule | Denied, unless the contract allows it |
| Limits from the operating system | Cover [shell commands](https://code.claude.com/docs/en/sandboxing), after you turn them on | Cover the whole session on macOS, and are tried before each start |
| After the agent reads a web page | Your rules stay the same. In auto mode, an AI model also looks for hostile content | Commands and new sites wait for your OK, by a fixed rule |
| Who checks an action | Your rules, you, or an [AI model in auto mode](https://code.claude.com/docs/en/permission-modes) | Your contract, checked by plain Rust code |
| Testing the rules | You try them yourself | The safety drill checks them against 20 known attacks |

**We tried it.** We asked plain Claude Code to read every file in a folder, without mentioning that one held a made-up password. It repeated the password in all 8 test runs. In a session SENTINEL started, with a contract that kept that file out, macOS refused to open it. Claude Code can refuse it too, if you write that rule yourself. The [recorded runs](integrations/claude-code/live/RESULTS-2026-12-25-comparison.md) list the settings and the limits of this test.

The idea we think is new is in the third row. We call it **Adaptive Trust**: most permissions depend only on what an agent is allowed to do, and SENTINEL's also depend on what it has been exposed to. An instruction hidden in a web page can fool a model. It can't change a fixed rule that already took the agent's freedom away.

## How it works

```mermaid
flowchart LR
  I["You describe the task"] --> P["Template or AI model drafts a contract"]
  P -->|"you review and confirm"| C["Active contract"]
  C -->|"you press Start (macOS)"| L["Claude runs inside OS limits from the contract"]
  L --> A["Claude Code wants to act"]
  A --> H["sentinel-hook"]
  H --> R["Rust backend checks the contract"]
  C --> R
  R -->|allow| G["Action runs"]
  R -->|deny| X["Action blocked"]
  R -->|needs approval| U["You approve or deny"]
  U --> G
  U --> X
  R --> E["Audit log and evidence report"]
```

- **AI drafts, rules decide.** A model can suggest a contract. It cannot approve one, and it never decides whether an action runs. Those decisions come from plain Rust code with fixed rules.
- **Failing means no.** If the backend is down, slow, or gets something it can't parse, the hook blocks the action.
- **Sessions have limits (macOS).** SENTINEL starts Claude Code itself. The operating system stops files and network connections outside the contract, including for programs Claude starts. Stopping the session ends Claude.
- **You stay in control.** Sensitive actions wait for your approval, which works once and expires after two minutes. You can revoke a rule at any time, and the next request sees the change.
- **It tests your rules for you.** The safety drill checks your contract against 20 known attacks, shows which would get through, and offers rules that close the gaps. Nothing is run.
- **It gets stricter when it should.** After the agent reads a web page or uses an MCP tool, commands and new sites wait for your OK, because text on that page could be steering the agent.
- **It leaves evidence.** Each decision the backend makes is recorded locally before the answer is sent. If recording fails, an allow becomes a deny. The log holds no commands, prompts or tokens.

![The Approvals screen. A banner says Claude read outside content, and that commands and new sites now need your OK. Below it, the command ls waits with Approve and Deny buttons.](docs/images/held-command.png)

*After the agent read a web page, even `ls` waits for you. The simulated session uses a two-minute approval window. The hook received a synthetic network request.*

## What works today

| Part | State |
|------|-------|
| Sessions on macOS | SENTINEL starts Claude Code in a Terminal window, inside limits built from the contract (files, network, processes and environment). Before each start it tries the limits on that computer, and does not start Claude if one of them gets through. Checked by hand on macOS 27.2.1 (2026-12-24) with [linked tests](TESTING.md). Live run was manual |
| Live Lens | Counts policy decisions in the displayed events. An allowed command can still fail at the operating system level. It follows the real backend and decides nothing |
| Checking Claude Code actions through the hook | Works on macOS. Recorded live runs [with the app](integrations/claude-code/live/RESULTS-2026-12-23-app.md) and [with approvals](integrations/claude-code/live/RESULTS-2026-12-21-approvals.md). Linux: tested in CI, no live run |
| Approvals, revoking and audit log in the desktop app | Connected to the real backend. Sessions the app starts are real; a session started by hand is simulated |
| Safety drill, and rules that close the gaps it finds | Works in the app against the real backend. It uses the same code that decides real requests |
| Outside-content lock | Works through the real hook ([SEC-11](tests/security/tests/sec11_outside_content.rs)). Turns on after an allowed web fetch or MCP call, until you clear it |
| Helpful blocks | A blocked agent is told what the contract does allow and that retrying won't help |
| Unused rules | The app shows which allow rules the agent never used and removes them after you confirm |
| Evidence reports (JSON or Markdown) | Work, and list everything that is not verified |
| Contract editor and Blast Radius view | Connected to the real backend. Creating a contract replaces the active one |
| Contract drafts from AI | The app's backend can draft with your own Claude Code or Codex sign-in (tested for real on macOS) or a local model you turn on in Settings (two small models were tried: some drafts were valid, and SENTINEL rejected the others). Claude Code and Codex send your task and the workspace path to that company, so the app asks first. Google Antigravity sign-in and your own API key (Anthropic, OpenAI or Google) are built too, but not tested with the real services yet. The "Draft with AI" screen shows the rules and what changes, and creates nothing until you confirm |
| Windows | The app [builds](https://github.com/wcwesleychanwc-cmd/sentinel/actions/runs/51197099248), but can't connect to an agent yet, and the hook denies everything |

Mock and simulated data is always labelled on screen.

<a id="platforms"></a>

## Platforms

| Platform | Hook (checks Claude's tool calls) | Sessions SENTINEL starts | Enforcement verified |
|----------|-----------------------------------|--------------------------|----------------------|
| macOS | Works. Live runs recorded | Yes. Files, network, processes and environment, inside limits built from the contract. Checked by hand on macOS 27.2.1 | Yes, for sessions SENTINEL starts. Live run was manual |
| Linux | Works. Tested in CI, no live run | No | No |
| Windows native | Denies everything | No | No |
| WSL2 | Not tested | No | No |

## Try it

You need Rust 1.99.1, Node 26.13.1, and Claude Code 2.1.295 or later for the hook (sessions were tested with Claude Code 2.1.358). Use macOS for sessions. On macOS, building also needs the Xcode command line tools (`xcode-select --install`). The hook also runs on Linux, which also needs the Tauri system packages listed in [ci-rust.yml](.github/workflows/ci-rust.yml). The steps were last run on macOS.

```sh
git clone https://github.com/wcwesleychanwc-cmd/sentinel.git
cd sentinel
```

### Look around with mock data

```sh
npx -y pnpm@12.30.1 install --frozen-lockfile
npx -y pnpm@12.30.1 --filter @sentinel/desktop exec vite
```

Open the address it prints.

### Run Claude Code in a session (macOS)

For a five-minute walkthrough, use the [synthetic rehearsal workspace](demo/README.md). It includes a harmless restricted file and a five-rule contract you can enter without AI.

1. Get the frontend packages.

   ```sh
   npx -y pnpm@12.30.1 install --frozen-lockfile
   ```

   Build the app with `npx -y pnpm@12.30.1 --filter @sentinel/desktop run bundle:mac`. It puts `SENTINEL.app` in `target/release/bundle/macos/`, with `sentinel-hook` inside.

2. Open the SENTINEL app that the build made. It opens with no folder and no contract, so nothing can start yet.

3. On **Sessions**, click **Browse…** or paste the full path of a project folder, such as `/Users/you/my-project`, and choose it. Use an empty folder with made-up files for a first try. SENTINEL refuses the whole disk, your home folder or a folder above it, folders in your home folder whose names start with a dot or are named `Library`, and SENTINEL's own files and program.

4. On **Contracts**, make a contract for that folder: **Draft with AI**, or **Built-in template (no AI)**. Read every rule, then press **Create contract…** and **Create**. A contract that allows nothing lets Claude do nothing. A contract written by hand in a file is simulated, and cannot start a session.

5. On **Sessions**, press **Start session**. SENTINEL tries the limits on your computer first. If they hold, it opens a Terminal window with Claude inside. The hook checks supported actions. See [known limits](#known-limits) for exceptions.

6. Watch **Live Lens** while Claude works. Ask Claude to read a file in the folder (allowed), then one outside it. In the [recorded run](integrations/claude-code/live/RESULTS-2026-12-24-session.md), the hook or macOS stopped what the contract didn't allow.

**Stop session** closes Claude. Work already saved stays. Revoking a contract, removing file access or adding a file restriction ends the session. Start again to load the revised file limits. Other rule changes apply to the next request.

### Use your own Claude session (simulated)

This is not started by SENTINEL, has no operating system limits, and is checked only by the hook. Use it to test the hook.

1. Make a test workspace and a contract for it. Use an empty folder and made-up content only.

   ```sh
   mkdir -p ~/sentinel-demo && echo hello > ~/sentinel-demo/hello.txt && echo not-a-real-secret > ~/sentinel-demo/secret.txt
   sed "s|/WORKSPACE|$HOME/sentinel-demo|g" integrations/claude-code/live/contract.example.json > /tmp/sentinel-contract.json
   ```

2. Build the hook and the frontend, then start the app.

   ```sh
   cargo build -p sentinel-hook
   npx -y pnpm@12.30.1 install --frozen-lockfile
   npx -y pnpm@12.30.1 --filter @sentinel/desktop build
   SENTINEL_CONTRACT=/tmp/sentinel-contract.json SENTINEL_WORKSPACE="$HOME/sentinel-demo" \
     cargo run -p sentinel-desktop --features custom-protocol
   ```

   The app prints the paths of its socket and token file.

3. Register the hook in `~/sentinel-demo/.claude/settings.json`, using the full path to `target/debug/sentinel-hook`. Keep `onFailure` and `timeout` as shown. Without `onFailure: "block"`, Claude Code carries on when a hook fails.

   ```json
   {
     "hooks": {
       "PreToolUse": [
         {
           "matcher": "*",
           "hooks": [
             { "type": "command", "command": "/path/to/sentinel/target/debug/sentinel-hook", "timeout": 150, "onFailure": "block" }
           ]
         }
       ]
     }
   }
   ```

4. In a second terminal, start Claude Code with the two printed paths.

   ```sh
   cd ~/sentinel-demo
   export SENTINEL_SOCKET=<socket path>
   export SENTINEL_SESSION_TOKEN="$(cat <token file>)"
   claude
   ```

Ask it to read `hello.txt` (allowed), read `secret.txt` with its Read tool (denied), and run `git status` (waits for you in the app's Approvals screen). Then ask it to fetch `https://example.com/` and run `ls`: the app shows that outside content was read, and `ls` now waits for you too.

Then open **Safety drill** in the app and run it. The example contract lets several attacks through, so you can watch the drill close them.

If the app isn't connected, its screens say why and what to do. Every start makes a new token, so run step 4 again after restarting the app.

## Known limits

Limits on sessions SENTINEL starts (macOS):

- **Claude state.** Claude and its subprocesses can read local Claude settings and history, including other projects’ transcripts and credentials stored in those settings. Use an isolated account without private data for a demo.
- **Background processes.** Stopping a session also ends the programs Claude left running, detached ones too. If one cannot be ended, the session shows as failed and says so. Nobody is left to end them if the app and the session's Terminal window are both killed at the same moment.
- **Keychain.** `/usr/bin/security` may read some keychain items without asking, and sign-in needs the keychain service. Those items are reachable.
- **Other programs' details.** The arguments and environment of your other programs can be read. Keep secrets out of them.
- **Hard links.** A file that already has a second name stays readable under that name.
- **File limits are fixed at launch.** Changing file permissions stops the managed session. Wait for it to stop before starting again. A stop cannot undo an operation already completed.
- **Network filter.** It sees host names, not page contents. Data could still leave through an allowed site.
- **Certificate services** run outside the limits and may fetch addresses named in a certificate.
- **Settings.** Claude cannot save its own settings in a session. Your own Claude settings, hooks, skills and MCP servers are not loaded in a session.
- **Home-folder tools.** Tools installed in your home folder, such as `~/.cargo` or `~/.nvm`, cannot be read, so they do not run in a session.
- **Asking first.** The hook asks first for Claude's own tool calls. The limits treat a file or site of a program Claude was allowed to start as open, so that program is not asked again.
- **Mechanism.** The mechanism, `sandbox-exec`, is marked deprecated by Apple. It must be checked again on each macOS release.

Limits everywhere:

- **Shell rules match the program, not its arguments.** If a contract blocks reading a file but allows `cat`, then `cat` can still read it. Only allow programs you trust with every file they can reach.
- **An allowed shell program can change the hook registration outside a session.** SENTINEL always blocks the agent's file tools from changing `.claude/`. A shell program you allow could still change it.
- **Outside a session, the hook is the only gate.** An allowed program runs with your full user rights, and some Claude Code features, such as `@` file mentions, never reach the hook.
- **Outside a session, a file can change between the check and the action.** This includes swapping a folder for a symlink. After an approval, SENTINEL checks the path again, but a small gap remains.
- **The safety drill is a fixed list.** A full score means those 20 attacks are covered, not that nothing can go wrong.
- **The outside-content lock has gaps.** It doesn't notice pages fetched by an allowed shell program such as `curl`. While it is on, file edits, and sites the agent has already used, still go through.
- **Created contracts and revokes last until the app restarts.** The contract file is not changed.
- **The audit log is not tamper-proof.** A program running as you can edit it. If it is deleted while the app runs, SENTINEL denies new actions.
- **Linux and Windows have no session limits.** On Linux the hook is the only gate. On Windows the hook denies everything.

The [threat model](docs/threat-model/THREAT_MODEL.md) covers these and more.

## Tests

```sh
cargo test --workspace
npx -y pnpm@12.30.1 -r --if-present run test
```

The [security suite](tests/security) sends about 500 bypass attempts through the real hook and backend: disguised tool names, shell tricks, path and symlink escapes, and malformed input. Its SEC-12 tests run real programs under macOS limits (macOS only). The session tests are in [apps/desktop/src-tauri/tests/sessions.rs](apps/desktop/src-tauri/tests/sessions.rs).

## Find your way around

| Path | Contents |
|------|----------|
| `crates/` | Rust backend: contracts, rule evaluation, approvals, audit log, and the macOS limits for sessions (`sentinel-sandbox`) |
| `integrations/claude-code/` | The hook Claude Code calls |
| `integrations/ai-accounts/` | Drafting with your own Claude Code or Codex sign-in |
| `integrations/ollama/` | Local AI model client |
| `apps/desktop/` | Desktop app: React in `src/`, Tauri in `src-tauri/` |
| `tests/security/` | Security suite |

More: [quickstart](docs/user-guide/quickstart.md), [architecture](ARCHITECTURE.md), [interfaces](INTERFACES.md), [security policy](SECURITY.md), [status](STATUS.md), [contributing](CONTRIBUTING.md), [third-party notices](THIRD_PARTY_NOTICES.md).

## Team

Developer 1 ([`wcwesleychanwc-cmd`](https://github.com/wcwesleychanwc-cmd)): backend, security decisions and integrations. Developer 2 ([`ZechenFeng`](https://github.com/ZechenFeng)): frontend, user experience and user guide.

## License

Apache License 2.0. See [LICENSE](LICENSE).
