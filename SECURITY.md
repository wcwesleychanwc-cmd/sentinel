# Security

SENTINEL is a defensive security control for a user's own machine and their AI agent sessions. It is not a penetration-testing tool and must not be used to attack systems you do not own or have permission to test.

**No guarantee of complete protection.** SENTINEL is a working prototype. It checks supported Claude Code actions with a simulated session, and has no operating-system isolation. Read the status in [STATUS.md](STATUS.md) and the platform matrix in [TESTING.md](TESTING.md) before relying on any protection.

## Security boundary

Intended, and only after enforcement is verified per platform:

- **Authorization of supported agent actions** through the Claude Code hook (an MCP gateway is planned), deny by default, failing closed.
- **Controlled execution** of protected sessions within a workspace boundary, with environment and secret scrubbing, where the platform supports it.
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

- No enforcement is verified. Every platform is Unverified, and an allowed program runs with the user's full rights.
- Not every agent tool call may pass through the hook (see [ARCHITECTURE.md](ARCHITECTURE.md), open risks). Uncovered paths are limitations, not protected.
- Shell execution is hard to authorize reliably by per-tool hooks. Rules match the program name, not its arguments, and nothing is enforced at execution time yet.
- Sandbox escapes through allowed resources, child processes or kernel weaknesses remain possible.
- Windows native isolation has no verified mechanism. WSL2 depends on its own isolation and availability.
- Local model output is untrusted and advisory.
- Approval fatigue: users can approve requests without reading them. Approval dialogs default to deny, but this is not a complete defence.
- Audit records are only as trustworthy as the machine they are stored on.

## Reporting a vulnerability

Report privately through GitHub's private vulnerability reporting:

https://github.com/wcwesleychanwc-cmd/sentinel/security/advisories/new

Please do not open public issues or pull requests that describe an unfixed vulnerability. Include the affected version or commit, the platform, reproduction steps, and the impact you observed. Do not include real secrets, credentials or personal data in a report. Redact them and say what was removed.

There is no published response-time commitment yet (TBD).
