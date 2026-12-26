# ForgeHacks submission text (draft)

`P8-D1-02`. Text for the Devpost form. Track: **AI + Cybersecurity**. The checklists at the end are for us and are not part of the submission.

## Title

SENTINEL

## Tagline (paste into the form)

AI agents get a contract, not a blank cheque. You approve what Claude Code may do, and plain Rust code checks each supported action before it runs.

## Short description

A deny-by-default permission contract between AI agents and your computer. AI can draft the rules, you approve them, and plain Rust code decides what runs.

## The problem

AI coding agents can read files, run commands and reach the network, all with your full user rights. One wrong step or one hidden instruction in a web page can expose a password or delete work.

The usual protection is a prompt asking "Allow this?" again and again. People stop reading them. Asking another AI to judge each action doesn't settle it either, because that AI can be fooled the same way.

One example we recorded: we asked plain Claude Code to read every file in a folder. We didn't say that one file held a (made-up) password. It read the password out in all 8 test runs, and in auto mode, the default in a terminal, it never asked first. In a session SENTINEL started, with a contract that kept that file out, macOS refused to open it ([recorded runs](../integrations/claude-code/live/RESULTS-2026-12-25-comparison.md)).

## Why not just use Claude Code's own permissions and sandbox?

They are useful, and SENTINEL works next to them. But you have to write the rules yourself, files in the project can be read unless you do, and the sandbox is off until you turn it on and covers only shell commands. In auto mode, an AI model judges the actions.

SENTINEL starts from the other end:

- **Nothing is allowed until the contract says so.**
- **The limits cover the whole session** on macOS, and SENTINEL tries them before each start.
- **Permissions change by themselves** when the agent reads something from outside.
- **A fixed rule decides,** so there is no AI judge to talk out of it.

## Who it is for

Developers who let AI agents work on their own machines, and small teams that want a record of what an agent was allowed to do and what it was refused.

## What it does

1. **You agree on a contract.** You describe the task, and SENTINEL drafts a short list of what the agent may read, write, run and reach. Nothing takes effect until you confirm it.
2. **Every supported action is checked first.** Before Claude Code acts, a hook asks SENTINEL. The answer is allow, deny, or wait for a person. An approval works once and expires after two minutes.
3. **On a Mac, the operating system backs it up.** SENTINEL starts Claude Code inside limits built from the contract. In our macOS test, an allowed command still failed when it tried to open a restricted file. SENTINEL tries the limits before each start and refuses to start Claude if one doesn't hold.
4. **You can test the contract.** The safety drill judges 20 known attacks, such as reading an SSH key or uploading a file. It shows what would get through and offers rules that close the gaps. Nothing is run.
5. **It gets stricter after outside content.** Once the agent has read a web page or used an MCP tool, commands and new sites wait for your OK until you clear the lock. That limits what instructions hidden in a page can do.
6. **It tells the agent what it may do.** A blocked agent learns what the contract does allow, so it can choose something that works.
7. **It leaves a record.** Decisions go into a local log. From it, SENTINEL finds rules the agent never used, so you can remove them, and exports a report that also says what has not been verified.

## How we use AI

**SENTINEL is not a wrapper around a model.** Take the model away and every check still works. AI has one job, and it is the job people avoid: turning "fix the login bug in this repo" into a list of specific permissions.

We treat the model's answer as untrusted input:

- It can only fill in a name and a list of rules. It can't mark a contract as approved or change the default from deny.
- File rules outside your workspace are rejected, and one bad rule rejects the whole draft.
- You see the draft and confirm it before it counts.
- The model has no part in allowing or denying an action.

You don't need a powerful computer or an API key. SENTINEL can use the Claude Code or Codex you are already signed in to. Google Antigravity and your own API key are built as further options, but we haven't tested them with the real services. For a signed-in tool, SENTINEL runs the provider's own tool and never reads your login. It asks for consent each time, because your task description and workspace path go to that provider. Claude Code runs with its tools and your own hooks switched off. Codex runs in its read-only sandbox with its features disabled, which stops changes but is a weaker limit on reading files. If you'd rather keep everything on your computer, there is a built-in template and support for a local model through LM Studio or Ollama.

We tested drafting for real on macOS. Three made-up tasks, each run with both Claude Code and Codex, gave six valid contracts in 3 to 13 seconds. That is a small check, not a benchmark. We also accepted a draft in the drafting screen, connected to the real backend: a file write stayed blocked until we confirmed the contract, and was allowed after.

We also tried two small local models on our own hardware. A local model produced valid drafts for some tasks, and SENTINEL rejected the invalid ones.

Claude Code helped implement and test managed sessions. Codex reviewed the handoff, identified stale workspace drafts and file permissions, added regression tests and rehearsed the drill and approval flow with synthetic inputs. Developers review the changes through pull requests. The coding agents are separate from the models that draft contracts inside SENTINEL.

## How we built it

- **Backend:** Rust. One component makes every decision. The interface and the AI model can only ask or suggest.
- **Hook:** a small Rust program that Claude Code runs before each tool call. If the backend is down, slow, or sends something unexpected, the hook blocks the action.
- **App:** Tauri and React. Mock and simulated data always carries a visible label.
- **Sessions (macOS):** Claude Code runs under the system's own sandbox, with a small network filter as its only way out and a cleaned environment.
- **Audit log:** SQLite. A decision is recorded before the answer is sent, and an action that can't be recorded is denied.

The hard part was making every failure mean "no". For example, we tried the Cedar policy engine first and dropped it, because it skips a "forbid" rule that hits an error, which could let an action through. Our own evaluator denies on any error.

## What is new about it

- **Adaptive Trust: permissions react to what the agent has read.** This is the idea we are proudest of. Most permissions depend only on what an agent is allowed to do. SENTINEL's also depend on what it has been exposed to. Once the agent reads a web page, the same command that ran a moment ago needs your OK. Nobody has to spot the attack first, and it is a fixed rule, so a clever page can't argue with it.
- **AI writes, code decides.** The model helps with the tedious part and has no say in the risky part.
- **The contract can be attacked before the agent runs.** The drill uses the same code that judges real requests, so its result comes from your rules and not from a generic checklist.
- **Permissions can shrink.** Unused rules are found from what the agent really did, and you can remove them.

All four are ordinary code. They make no AI requests.

## Impact

SENTINEL replaces a stream of permission prompts with one decision you make up front, plus questions only for the sensitive actions. It leaves a record you can check afterwards. Because the model never decides, tricking the AI does not change the rules.

One concrete case: our simulated release-notes contract allows project-wide reads and writes, but the drill found 6 of 20 attacks that would get through, such as reading an SSH key stored in the project. Adding the offered rules brought that to 0.

## What works today, and how we know

- **Real Claude Code in a session SENTINEL started** ([recorded run](../integrations/claude-code/live/RESULTS-2026-12-24-session.md), macOS). The contract allowed the program `cat` but not the file `secret.txt`. Claude ran `cat secret.txt`, and macOS refused to open the file. Listing a private folder and reaching an unlisted site were stopped too, while normal work in the folder went on.
- **Real Claude Code with the desktop app** (recorded run, macOS). SENTINEL allowed `ls`, blocked a command with no rule, and allowed a web page to be read. After that it held the same `ls` until the approval window ran out. Claude was told why, and what the contract does allow.
- **Approvals** (earlier recorded run). SENTINEL allowed a normal file read, blocked a protected file, and paused two `git` commands. One was approved and ran; the other was denied and didn't. This run used our development server, and a script gave the two answers in place of a person. The fake secret never appeared in the session transcript.
- **Bypass attempts.** About 500 go through the real hook and backend in our automated tests: disguised tool names, shell tricks, path escapes and malformed input. None got through.
- **Automated tests.** More than 500 Rust tests and 400 frontend tests pass.

The recorded runs are in [integrations/claude-code/live](../integrations/claude-code/live/RESULTS-2026-12-23-app.md), and the attack tests are in [tests/security](../tests/security).

## What it does not do yet

- The operating system limits work on macOS only, and only for sessions SENTINEL starts. Elsewhere an allowed program runs with your full rights, so if you allow `cat`, it can read any file you can.
- Even on macOS some things stay reachable, such as certain keychain items and the details of your other running programs. Data could also leave through a site you allow. The README lists these limits.
- Outside such a session, a shell program you allow could change the settings that turn SENTINEL on, and a file can be swapped for a link in the moment between the check and the action.
- The safety drill is a fixed list of attacks, so a full score is not a guarantee.
- The outside-content lock doesn't notice pages fetched by an allowed shell program, and it doesn't hold file edits.
- Some Claude Code features, such as `@` file mentions, don't go through the hook.
- Windows is not supported yet: the app builds there, but the hook denies everything.
- We verified the limits on our own Mac. We make no protection claim for Linux or Windows.

## The idea behind it

AI agents are becoming autonomous. SENTINEL makes sure you remain in control.

## What's next

Today, SENTINEL protects Claude Code on macOS. We want to bring the same protection to every AI agent, on any model or platform. The same operating system limits on Linux and Windows come first, then more agents.

Next, a log helper: plain code flags unusual activity, and a local AI explains it in simple words. Nothing leaves your computer, and the AI still never decides.

## Built during the hackathon

We started the project on December 20, 2026. Nothing in it existed before. It uses open-source libraries, listed in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).

## Built with (paste into the form)

Rust, Tauri 2, React 19, TypeScript, Vite, SQLite, React Aria Components, Serde, ts-rs, Vitest, Testing Library, axe-core, oxlint, GitHub Actions, Claude Code hooks

## Images for the form

| File | Shows |
|------|-------|
| [safety-drill.png](images/safety-drill.png) | The safety drill after its rules were added |
| [held-command.png](images/held-command.png) | A command waiting for approval after the agent read outside content |
| [architecture.png](images/architecture.png) | How a request is decided |

---

## Before submitting (internal)

- [x] Test counts checked on December 25: 700 Rust results, which include generated type checks, and 417 frontend tests. The text's "more than 500" and "400" hold.
- [ ] Public demo video, 3 minutes or less, with the link added.
- [ ] Track set to **AI + Cybersecurity**.
- [ ] Screenshots and the architecture diagram uploaded (see "Images for the form").
- [ ] Both developers listed on Devpost.
- [ ] Repository public, or shared with team@forgehacks.dev.
- [ ] Submit before December 27, 2026, 9:00 AM Pacific.

## Release checklist, December 26 (internal)

`v0.1.0` is on `main` (#114). #116 (a fix in a test) came after it, on `develop` only.

1. [x] Developer 1 approves #109. It is merged into `develop` with a **merge commit**, not a squash, so #108 shows as merged too.
2. [x] CI passes on `develop`, including `rust-test-macos`. If that job was cancelled because GitHub had no free Mac, run it again.
3. [x] Follow the README from a clean clone on a Mac, as a judge would, then do the [rehearsal](../demo/README.md) with real Claude Code.
4. [x] The PR from `develop` to `main` is #114. `ci-cross-platform-build` runs on it by itself. Merge it with a merge commit and tag it `v0.1.0`.
5. [ ] After the tag, only fix what blocks the submission.
6. [ ] Leave the Dependabot PRs (#34 to #36) until after December 27.
