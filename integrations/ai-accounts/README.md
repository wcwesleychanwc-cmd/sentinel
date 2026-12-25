# sentinel-ai-accounts (draft a contract with your own AI subscription)

**Advisory only. Not protection.** This crate asks the AI subscription you already have for a contract proposal, by running the provider's own installed, unmodified and already signed-in command-line tool: Claude Code (`claude`) or Codex (`codex`). No API key and no local model. The result is `proposed` and is never active until you confirm it through `create_contract`. It passes the same validation as the local model (`sentinel_ollama::parse_proposal`).

## What it does

- `status(provider, now)`: `not_installed`, `signed_out`, `ready` or `error`. It runs `claude auth status` (only `loggedIn` is read) or `codex login status` (only a ChatGPT sign-in is `ready`, so an API key is never billed).
- `propose(provider, req, workspace_root, ids, now)`: needs `consentToSendIntent: true`, checks the status, then runs one draft.

It never reads, copies or stores credentials or auth files, offers no sign-in, and does not modify the tool.

## What is sent, to whom

To Anthropic (Claude Code) or OpenAI (Codex), under your account: the fixed instruction, the intent text, the workspace root path and the proposal schema. No workspace files or events are sent. The tools add their own material:

- **Claude Code** adds its environment note (temporary folder path, platform, shell, OS version, model and date).
- **Codex** adds your global `~/.codex/AGENTS.md`, if you have one. No flag turns this off.

## How the tool is run

The prompt goes over stdin, never in arguments. The working folder is a new, empty temporary folder (Codex gets a schema and an instruction file there), removed afterwards. The environment is cleared down to home, user, locale, temporary folder, proxy variables, `PATH`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME`, so no `SENTINEL_*` value or API key is passed. Limits: 90 s per draft including 10 s for the status check, 256 KiB of output, and the tool's process group only is killed: a helper that detaches from the group (`setsid`) survives. Output already read is used 1 s after the tool exits, even if such a helper keeps the pipe open. Prompts, output and errors are never logged; errors are fixed text.

The tool is looked up in `PATH`, `~/.local/bin`, `/opt/homebrew/bin` and `/usr/local/bin`, never in the current folder or the workspace. Folders are resolved through symlinks first, those that do not resolve are dropped, and the tool gets the resolved folders as its `PATH`.

## What the model can still do

Checked by capturing the requests of Claude Code 2.1.354 and codex-cli 0.177.4 against a fake local server. Newer versions may differ.

- **Claude Code** (`-p --safe-mode --setting-sources "" --tools "" --strict-mcp-config --disable-slash-commands --no-session-persistence`): only `StructuredOutput`, which returns the answer. Admin-managed policy settings and managed plugin hooks still apply.
- **Codex** (`exec --ephemeral --ignore-user-config --ignore-rules --skip-git-repo-check -s read-only`, plus the `--disable` and `-c` lists in `src/process.rs`): three tools are still listed. `send_message_to_user_async` only writes a message. `exec` and `wait` are listed but fail with `code-mode host is disabled`; a forced shell call is refused as unsupported. If a later version runs them anyway, the read-only sandbox blocks writes and **not reads**.

## Limits

- Unix only. On Windows `propose` returns `unsupported_platform` and the status is `error`.
- A Claude Code sign-in that bills by API usage (Console) also reads as `ready`.
- A Codex flag that a later version removes makes drafts fail, not run unrestricted.
- A workspace that contains the tool (for example your whole home folder) reads as `not_installed`.

## Terms

Using this is subject to each provider's terms. Anthropic does not let third-party apps offer claude.ai login or handle its tokens, and we do neither; its public documentation does not directly address an app launching the user's own command-line tool. Google Antigravity is left out on purpose, because answers from Google staff conflict on whether that is allowed.

## Real run

`cargo run -p sentinel-ai-accounts --example account_probe -- <claude|codex> <1|2|3>`. On 2026-12-21, on macOS, all six drafts (three synthetic intents per tool) passed validation: Claude Code 2.8 to 5.8 s, Codex 4.6 to 12.6 s. Six runs do not show how often drafts pass.
