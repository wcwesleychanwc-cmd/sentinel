# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html) once releases begin.

## [Unreleased]

### Added

- Repository foundation: Apache-2.0 licence, `main` and `develop` branches, and foundation documentation (`README.md`, `CLAUDE.md`, `ARCHITECTURE.md`, `INTERFACES.md`, `ROADMAP.md`, `TASKS.md`, `STATUS.md`, `DESIGN.md`, `TESTING.md`, `SECURITY.md`, `CONTRIBUTING.md`, `THIRD_PARTY_NOTICES.md`).
- Interface contract `INTERFACES.md`, now at v0.5.0 (v0.5.0 awaits approval), with matching Rust and TypeScript types.
- Contracts with deny-by-default rules, a deterministic Rust evaluator, and a workspace boundary for paths, hosts and shell programs.
- `sentinel-hook` for Claude Code on macOS and Linux. It blocks on every error.
- Approvals that work once and expire after two minutes, and revoking of rules and contracts.
- Contract drafts from a template, the user's own Claude Code or Codex sign-in, or a local model.
- Safety drill, outside-content lock, hints on blocked actions and unused rules.
- SQLite audit log and evidence reports in JSON and Markdown.
- Desktop app (Tauri 2 and React) and a security test suite in `tests/security`.

### Known limits

- On macOS, sessions SENTINEL starts run inside operating system limits, checked by hand on macOS 27.2.1 and not in CI. Sessions started by hand are simulated. Linux has the hook only, and Windows denies everything. No other platform is verified; see [TESTING.md](TESTING.md).
