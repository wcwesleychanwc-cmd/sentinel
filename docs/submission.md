# ForgeHacks submission text (draft)

`P8-D1-02`. Text for the Devpost form. Track: **AI + Cybersecurity**. Items marked **TO CONFIRM** must be settled or removed before submitting. The checklist at the end is for us and is not part of the submission.

## Title

SENTINEL

## Short description

A deny-by-default permission contract between AI agents and your computer. AI can draft the rules, you approve them, and plain Rust code decides what runs.

## The problem

AI coding agents can read files, run commands and reach the network, all with your full user rights. One wrong step or one hidden instruction in a web page can expose a password or delete work.

The usual protection is a prompt asking "Allow this?" again and again. People stop reading them. Asking another AI to judge each action doesn't settle it either, because that AI can be fooled the same way.

## Who it is for

Developers who let AI agents work on their own machines, and small teams that want a record of what an agent was allowed to do and what it was refused.

## What it does

1. You describe the task, and SENTINEL drafts a contract: a short list of what the agent may read, write, run and reach.
2. You review and confirm it. Nothing takes effect until you do.
3. Before each supported Claude Code action, a hook asks SENTINEL. The answer is allow, deny, or wait for a person.
4. Approvals work once and expire after two minutes. You can revoke a rule at any time.
5. A safety drill checks your contract against 20 known attacks, such as reading an SSH key or uploading a file. It shows what would get through and offers rules that close the gaps.
6. After the agent reads a web page or uses an MCP tool, commands and new sites wait for your OK until you clear the lock. That limits what instructions hidden in a page can do.
7. When something is blocked, the agent is told what it may do instead, so it doesn't waste effort retrying.
8. Decisions go into a local log. From it, SENTINEL can show which rules the agent never used and remove them, and export a report that also states what has not been verified.

**TO CONFIRM:** one draft with Claude Code in the app window. The screen works there with the built-in template, and with both accounts in a browser against the real backend.

## How we built it

- **Backend:** Rust. One component makes every decision. The interface and the AI model can only ask or suggest.
- **Hook:** a small Rust program that Claude Code runs before each tool call. If the backend is down, slow, or sends something unexpected, the hook blocks the action.
- **App:** Tauri and React. Mock and simulated data always carries a visible label.
- **Audit log:** SQLite. A decision is recorded before the answer is sent, and an action that can't be recorded is denied.

We tried the Cedar policy engine first. We dropped it because it skips a "forbid" rule that hits an error, which could let an action through. Our own evaluator denies on any error.

## How we use AI

Writing a good permission list by hand is tedious, so people skip it or allow too much. That is the part we give to AI: turning "fix the login bug in this repo" into specific rules.

We treat the model's answer as untrusted input:

- It can only fill in a name and a list of rules. It can't mark a contract as approved or change the default from deny.
- File rules outside your workspace are rejected, and one bad rule rejects the whole draft.
- You see the draft and confirm it before it counts.
- The model has no part in allowing or denying an action, so protection works the same with AI turned off.

You don't need a powerful computer or an API key. SENTINEL can use the Claude Code or Codex you are already signed in to. It runs the provider's own tool and never sees your login. Claude Code runs with its tools and hooks switched off. Codex runs in its read-only sandbox with its features disabled, which stops changes but is a weaker limit on reading files. It asks for consent each time, because your task description and workspace path go to that provider. If you'd rather keep everything on your computer, you can use a local model through LM Studio or a built-in template.

We tested this for real on macOS. Three made-up tasks, each run with both Claude Code and Codex, gave six valid contracts in 3 to 13 seconds. We also accepted one draft from each, and the live hook then allowed the work it described and still blocked everything else we tried. That is a small check, not a benchmark.

**TO CONFIRM:** a run with a local model on our own hardware.

Everything after the draft uses no AI. The drill, the lock, the hints and the unused-rule check are ordinary code, so they make no AI requests and give the same answer every time.

We also used AI coding tools, including Claude Code, to build SENTINEL. Both developers review changes, and automated checks run on each pull request.

## Impact

SENTINEL replaces a stream of permission prompts with one decision you make up front, plus questions only for the sensitive actions. It also leaves a record you can check afterwards. Because the model never decides, tricking the AI does not change the rules.

## What we tested

- In a recorded run with real Claude Code and the desktop app on macOS, SENTINEL allowed `ls`, blocked a command with no rule, and allowed a web page to be read. After that it held the same `ls` until the approval window ran out. Claude read the block message and moved on without retrying.
- In an earlier recorded run, SENTINEL allowed a normal file read, blocked a protected file, and paused two `git` commands. One was approved and ran; the other was denied and didn't. This run used our development server, and a script gave the two answers in place of a person. The fake secret never appeared in the session transcript.
- About 500 bypass attempts go through the real hook and backend. They include disguised tool names, shell tricks, path escapes and malformed input. None got through.
- With all open changes merged together, 611 Rust tests and 321 frontend tests pass. **TO CONFIRM:** update these numbers on the final commit.

## What it does not do yet

- There is no operating-system isolation. An allowed program runs with your full rights.
- Shell rules look at the program name, not its arguments. If you allow `cat`, it can read any file you can.
- The agent's file tools can't change the settings that turn SENTINEL on, but a shell program you allow could.
- The safety drill is a fixed list of attacks, so a full score is not a guarantee.
- The outside-content lock doesn't notice pages fetched by an allowed shell program, and it doesn't hold file edits.
- Some Claude Code features, such as `@` file mentions, don't go through the hook.
- Windows is not supported yet: the app builds there, but the hook denies everything.
- The session is simulated, and we don't claim verified protection on any platform.

## What's next

Operating-system isolation, so the contract also limits what an allowed program can do. After that: real sessions, Windows support and more agents.

## Built during the hackathon

We started the project on December 20, 2026. It uses open-source libraries, listed in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).

---

## Before submitting (internal)

- [ ] Settle every **TO CONFIRM** above.
- [ ] Update the test counts on the final commit.
- [ ] Public demo video, 3 minutes or less, with the link added.
- [ ] Screenshots and an architecture diagram (the one in the README works).
- [ ] Both developers listed on Devpost.
- [ ] Repository public, or shared with team@forgehacks.dev.
- [ ] Submit before December 27, 2026, 9:00 AM Pacific.

## Release checklist, December 26 (internal)

The branch of #96 (`docs/d1-final`) already contains every open PR except the Dependabot ones, so one merge is enough.

1. [ ] Developer 2 has approved every PR from #69 to #96 (their own #85 needs Developer 1). Any fix goes on the PR it belongs to and is merged up to `docs/d1-final`.
2. [ ] CI and `ci-cross-platform-build` pass on the last commit of `docs/d1-final`.
3. [ ] Change the base of #96 to `develop`, get it approved, and merge it with a **merge commit**, not a squash. PRs based on `develop` then show as merged. Close the others with a comment that points to #96; their commits are in it.
4. [ ] On `develop`: run all tests again and put the final counts in this text and in the demo script.
5. [ ] Follow the README from a clean clone on a Mac, as a judge would.
6. [ ] Open a PR from `develop` to `main`, merge it with a merge commit, and tag it `v0.1.0`.
7. [ ] Leave the Dependabot PRs (#34 to #36) until after December 27.
