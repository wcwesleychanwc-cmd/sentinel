import type { ProposalSource } from "@sentinel/shared-types";

export const SOURCE_TEXT: Record<ProposalSource, string> = {
  template: "Template",
  local_model: "Local model",
  cloud_model: "Cloud model",
  claude_code: "Claude Code account",
  codex: "Codex account",
  antigravity: "Google Antigravity account",
};
