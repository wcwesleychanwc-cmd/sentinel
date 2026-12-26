# Security

SENTINEL is a defensive security control for a user's own machine and their AI agent sessions. It is not a penetration-testing tool and must not be used to attack systems you do not own or have permission to test.

**Known limits apply.** SENTINEL is a working prototype. On macOS it starts Claude Code in operating system limits built from the contract, and checks Claude's tool calls with the hook. That enforcement was checked by hand on macOS 27.2.1 (2026-12-24), and it has known limits. Linux has the hook only, and Windows denies everything. Read the status in [STATUS.md](STATUS.md), the platform matrix in [TESTING.md](TESTING.md) and the [threat model](docs/threat-model/THREAT_MODEL.md) before relying on any protection.

## Security boundary

- **Authorization of supported agent actions** through the Claude Code hook (an MCP gateway is planned), deny by default, failing closed.
- **Controlled execution** of Claude Code sessions that SENTINEL starts, on macOS only so far. Operating system limits stop files and network connections outside the contract, and the environment is scrubbed of secret variables. The limits are tried before every start.
- **Approval gates** for actions that need a human decision. Pending approvals expire to deny.
- **Audit and evidence** of decisions and events, with secret values redacted.

Out of scope for SENTINEL:

- Actions the agent takes through paths SENTINEL does not intercept.
- Kernel, hypervisor and OS vulnerabilities, and the security of the hardware.
- The security of the agent, the model provider, or any third-party service.
- Malware already running with the user's privileges.
- Compromise of the user's account, or of the machine while SENTINEL is not running.

Threats, attackers and mitigations are analysed in the [threat model](docs/threat-model/THREAT_MODEL.md).

## Known limitations

- Enforcement is verified on macOS only, and only for sessions SENTINEL starts. Every other platform cell is Unverified. Outside those sessions an allowed program runs with the user's full rights.
- The operating system limits on macOS do not stop: keychain items that `/usr/bin/security` may read without asking; the arguments and environment of other programs; a hard link to a file that is already denied under its other name; a rule removed during a session, for files, until a restart; data sent to an allowed site; and certificate services, which run outside the limits. The full list is in the [threat model](docs/threat-model/THREAT_MODEL.md).
- Not every agent tool call may pass through the hook (see [ARCHITECTURE.md](ARCHITECTURE.md), open risks). Uncovered paths are limitations, not protected.
- Shell execution is hard to authorize reliably by per-tool hooks. Rules match the program name, not its arguments. On macOS the limits bound what an allowed program can reach, but not what its own code does with it.
- Sandbox escapes through allowed resources, child processes or kernel weaknesses remain possible. Apple marks the macOS mechanism (`sandbox-exec`) deprecated.
- Windows native isolation has no verified mechanism. WSL2 depends on its own isolation and availability.
- Local model output is untrusted and advisory.
- Approval fatigue: users can approve requests without reading them. Approval dialogs default to deny, but this is not a complete defence.
- Audit records are only as trustworthy as the machine they are stored on.

## Reporting a vulnerability

Report privately through GitHub's private vulnerability reporting:

https://github.com/wcwesleychanwc-cmd/sentinel/security/advisories/new

Please do not open public issues or pull requests that describe an unfixed vulnerability. Include the affected version or commit, the platform, reproduction steps, and the impact you observed. Do not include real secrets, credentials or personal data in a report. Redact them and say what was removed.

There is no published response-time commitment yet (TBD).
