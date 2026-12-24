# ForgeHacks submission text (draft)

`P8-D1-02`. Text for the Devpost form. Track: **AI + Cybersecurity**. Items marked **TO CONFIRM** must be settled or removed before submitting. The checklists at the end are for us and are not part of the submission.

## Title

SENTINEL

## Tagline (paste into the form)

AI agents get a contract, not a blank cheque. You approve what Claude Code may do, and plain Rust code checks each supported action before it runs.

## Short description

A deny-by-default permission contract between AI agents and your computer. AI can draft the rules, you approve them, and plain Rust code decides what runs.

## The problem

AI coding agents can read files, run commands and reach the network, all with your full user rights. One wrong step or one hidden instruction in a web page can expose a password or delete work.

The usual protection is a prompt asking "Allow this?" again and again. People stop reading them. Asking another AI to judge each action doesn't settle it either, because that AI can be fooled the same way.

## Who it is for

Developers who let AI agents work on their own machines, and small teams that want a record of what an agent was allowed to do and what it was refused.

## What it does

1. **You agree on a contract.** You describe the task, and SENTINEL drafts a short list of what the agent may read, write, run and reach. Nothing takes effect until you confirm it.
2. **Every supported action is checked first.** Before Claude Code acts, a hook asks SENTINEL. The answer is allow, deny, or wait for a person. An approval works once and expires after two minutes.
3. **You can test the contract.** The safety drill judges 20 known attacks, such as reading an SSH key or uploading a file. It shows what would get through and offers rules that close the gaps. Nothing is run.
4. **It gets stricter after outside content.** Once the agent has read a web page or used an MCP tool, commands and new sites wait for your OK until you clear the lock. That limits what instructions hidden in a page can do.
5. **It tells the agent what it may do.** A blocked agent learns what the contract does allow, so it has no reason to keep retrying.
6. **It leaves a record.** Decisions go into a local log. From it, SENTINEL finds rules the agent never used, so you can remove them, and exports a report that also says what has not been verified.

## How we use AI

**SENTINEL is not a wrapper around a model.** Take the model away and every check still works. AI has one job, and it is the job people avoid: turning "fix the login bug in this repo" into a list of specific permissions.

We treat the model's answer as untrusted input:

- It can only fill in a name and a list of rules. It can't mark a contract as approved or change the default from deny.
- File rules outside your workspace are rejected, and one bad rule rejects the whole draft.
- You see the draft and confirm it before it counts.
- The model has no part in allowing or denying an action.

You don't need a powerful computer or an API key. SENTINEL can use the Claude Code or Codex you are already signed in to. It runs the provider's own tool and never reads your login. It asks for consent each time, because your task description and workspace path go to that provider. Claude Code runs with its tools and your own hooks switched off. Codex runs in its read-only sandbox with its features disabled, which stops changes but is a weaker limit on reading files. If you'd rather keep everything on your computer, there is a built-in template and support for a local model through LM Studio or Ollama.

We tested drafting for real on macOS. Three made-up tasks, each run with both Claude Code and Codex, gave six valid contracts in 3 to 13 seconds. That is a small check, not a benchmark. We also accepted a draft in the drafting screen, connected to the real backend: a file write stayed blocked until we confirmed the contract, and was allowed after.

**TO CONFIRM:** a run with a local model on our own hardware. So far the local model client has only been tested against fake servers.

**TO CONFIRM:** one draft with Claude Code in the app window. The screen works there with the built-in template, and with both accounts in a browser against the real backend.

We also used AI coding tools, including Claude Code, to build SENTINEL. Automated checks run on each pull request, and the developers review each other's work.

## How we built it

- **Backend:** Rust. One component makes every decision. The interface and the AI model can only ask or suggest.
- **Hook:** a small Rust program that Claude Code runs before each tool call. If the backend is down, slow, or sends something unexpected, the hook blocks the action.
- **App:** Tauri and React. Mock and simulated data always carries a visible label.
- **Audit log:** SQLite. A decision is recorded before the answer is sent, and an action that can't be recorded is denied.

The hard part was making every failure mean "no". For example, we tried the Cedar policy engine first and dropped it, because it skips a "forbid" rule that hits an error, which could let an action through. Our own evaluator denies on any error.

## What is new about it

- **AI writes, code decides.** The model helps with the tedious part and has no say in the risky part.
- **The contract can be attacked before the agent runs.** The drill uses the same code that judges real requests, so its result comes from your rules and not from a generic checklist.
- **Trust drops when the agent reads something from outside.** The same command that ran a moment ago now needs your OK.
- **Permissions can shrink.** Unused rules are found from what the agent really did, and you can remove them.

All four are ordinary code. They make no AI requests.

## Impact

SENTINEL replaces a stream of permission prompts with one decision you make up front, plus questions only for the sensitive actions. It leaves a record you can check afterwards. Because the model never decides, tricking the AI does not change the rules.

One concrete case: our example contract looks reasonable, but the drill found 6 of 20 attacks that would get through, such as reading an SSH key stored in the project. Adding the offered rules brought that to 0.

## What works today, and how we know

- **Real Claude Code with the desktop app** (recorded run, macOS). SENTINEL allowed `ls`, blocked a command with no rule, and allowed a web page to be read. After that it held the same `ls` until the approval window ran out. Claude read the block message and moved on without retrying.
- **Approvals** (earlier recorded run). SENTINEL allowed a normal file read, blocked a protected file, and paused two `git` commands. One was approved and ran; the other was denied and didn't. This run used our development server, and a script gave the two answers in place of a person. The fake secret never appeared in the session transcript.
- **Bypass attempts.** About 500 go through the real hook and backend in our automated tests: disguised tool names, shell tricks, path escapes and malformed input. None got through.
- **Automated tests.** With all open changes merged together, 611 Rust tests and 321 frontend tests pass. **TO CONFIRM:** update these numbers on the final commit.

The recorded runs are in [integrations/claude-code/live](../integrations/claude-code/live/RESULTS-2026-12-23-app.md), and the attack tests are in [tests/security](../tests/security).

## What it does not do yet

- There is no operating-system isolation. An allowed program runs with your full rights.
- Shell rules look at the program name, not its arguments. If you allow `cat`, it can read any file you can.
- The agent's file tools can't change the settings that turn SENTINEL on, but a shell program you allow could.
- A file can be swapped for a link in the moment between the check and the action.
- The safety drill is a fixed list of attacks, so a full score is not a guarantee.
- The outside-content lock doesn't notice pages fetched by an allowed shell program, and it doesn't hold file edits.
- Some Claude Code features, such as `@` file mentions, don't go through the hook.
- Windows is not supported yet: the app builds there, but the hook denies everything.
- The session is simulated, and we don't claim verified protection on any platform.

## What's next

Operating-system isolation, so the contract also limits what an allowed program can do. After that: real sessions, Windows support and more agents.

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

- [ ] Settle every **TO CONFIRM** above.
- [ ] Update the test counts on the final commit.
- [ ] Public demo video, 3 minutes or less, with the link added.
- [ ] Track set to **AI + Cybersecurity**.
- [ ] Screenshots and the architecture diagram uploaded (see "Images for the form").
- [ ] Both developers listed on Devpost.
- [ ] Repository public, or shared with team@forgehacks.dev.
- [ ] Submit before December 27, 2026, 9:00 AM Pacific.

## Release checklist, December 26 (internal)

The branch of #96 (`docs/d1-final`) already contains every open PR except the Dependabot ones, so one merge is enough.

1. [ ] Developer 2 has approved every PR from #69 to #96 (Developer 1 has approved #85). Any fix goes on the PR it belongs to and is merged up to `docs/d1-final`.
2. [ ] CI and `ci-cross-platform-build` pass on the last commit of `docs/d1-final`.
3. [ ] Change the base of #96 to `develop`, get it approved, and merge it with a **merge commit**, not a squash. PRs based on `develop` then show as merged. Close the others with a comment that points to #96; their commits are in it.
4. [ ] On `develop`: run all tests again and put the final counts in this text and in the demo script.
5. [ ] Follow the README from a clean clone on a Mac, as a judge would.
6. [ ] Open a PR from `develop` to `main`, merge it with a merge commit, and tag it `v0.1.0`.
7. [ ] Leave the Dependabot PRs (#34 to #36) until after December 27.
