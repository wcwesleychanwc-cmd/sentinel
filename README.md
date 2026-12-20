# SENTINEL

Independent, local-first, cross-platform security control for AI agents.

SENTINEL compiles natural-language intent into deterministic security contracts,
authorizes supported agent actions in real time, runs them under controlled
execution, shows permission exposure (Blast Radius), and produces evidence.
The initial supported agent is Claude Code.

**Status:** Phase 0 (foundation). Nothing is enforced yet, and no product features are implemented. See [STATUS.md](STATUS.md).

**Limits:** Cross-platform compilation is not verified cross-platform security.
No platform is considered protected until its enforcement is tested.

## What it does

1. **Intent to policy:** turns a natural-language request into a proposed contract. You review and approve it. Nothing is applied automatically.
2. **Deterministic contracts:** evaluates approved contracts with a policy engine (Cedar, compatibility pending verification). Deny by default.
3. **Real-time authorization:** checks supported Claude Code actions before they run.
4. **Controlled execution:** runs protected sessions with resource isolation, where the platform supports it.
5. **Blast Radius:** shows, interactively, what an agent can reach under its permissions.
6. **Monitoring and evidence:** records security activity and exports evidence reports that state their limitations.

## Team

Two developers. Developer 1 (`wcwesleychanwc-cmd`) owns the backend, security decisions and integrations. Developer 2 (`ZechenFeng`) owns the frontend, UX and user documentation. Ownership and workflow are in [CLAUDE.md](CLAUDE.md).

## Repository map

- [ARCHITECTURE.md](ARCHITECTURE.md): components, data flow, trust boundary, enforcement model, open risks.
- [INTERFACES.md](INTERFACES.md): the frontend and backend contract (single source of truth).
- [ROADMAP.md](ROADMAP.md) and [TASKS.md](TASKS.md): phases, deadline plan and task IDs.
- [STATUS.md](STATUS.md): current phase, blockers and verified versus unverified capabilities.
- [DESIGN.md](DESIGN.md): visual tokens, provenance styling, accessibility.
- [TESTING.md](TESTING.md): test standards, security acceptance criteria, platform matrix.
- [SECURITY.md](SECURITY.md): security boundary, known limitations, vulnerability reporting.
- [CONTRIBUTING.md](CONTRIBUTING.md): setup, branches, commits, reviews.
- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [CHANGELOG.md](CHANGELOG.md).

## Quick start

There is nothing to build yet. Setup and branch rules are in [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Apache License 2.0. See [LICENSE](LICENSE).
