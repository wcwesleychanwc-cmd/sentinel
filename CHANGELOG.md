# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html) once releases begin.

## [Unreleased]

### Added

- Safety profiles in **New contract**: a five-step slider from Loose to Lockdown, and profiles you save yourself. A profile only fills in the form.

### Changed

- The app sits in the middle of a wide window, and screens fade in.

## [0.1.0] - 2026-12-26

### Added

- Repository foundation: Apache-2.0 licence, `main` and `develop` branches, and foundation documentation (`README.md`, `CLAUDE.md`, `ARCHITECTURE.md`, `INTERFACES.md`, `ROADMAP.md`, `TASKS.md`, `STATUS.md`, `DESIGN.md`, `TESTING.md`, `SECURITY.md`, `CONTRIBUTING.md`, `THIRD_PARTY_NOTICES.md`).
- Interface contract `INTERFACES.md`, at v0.6.0, with matching Rust and TypeScript types.
- Contracts with deny-by-default rules, a deterministic Rust evaluator, and a workspace boundary for paths, hosts and shell programs.
- `sentinel-hook` for Claude Code on macOS and Linux. It blocks on every error.
- Approvals that work once and expire after two minutes, and revoking of rules and contracts.
- Contract drafts from a template, the user's own Claude Code or Codex sign-in, or a local model.
- Safety drill, outside-content lock, hints on blocked actions and unused rules.
- SQLite audit log and evidence reports in JSON and Markdown.
- Desktop app (Tauri 2 and React) and a security test suite in `tests/security`.
- Sessions on macOS: SENTINEL starts Claude Code inside operating system limits built from the contract (files, network, processes and environment), and ends it with every program it started.
- Live Lens, light and dark themes, and keyboard navigation.
- Contract drafts with Google Antigravity or the user's own API key are built, but not tested with the real services.

### Known limits

- On macOS, sessions SENTINEL starts run inside operating system limits, checked by hand on macOS 27.2.1. The automated isolation tests also run in CI; the live Claude run was manual. Sessions started by hand are simulated. Linux has the hook only, and Windows denies everything. No other platform is verified; see [TESTING.md](TESTING.md).
