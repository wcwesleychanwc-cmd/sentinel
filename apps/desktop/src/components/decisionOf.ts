import type { PolicyDecision, SecurityEvent } from "@sentinel/shared-types";

/** The decision a `decision` event carries (INTERFACES.md). `details` is untyped, so a shape DecisionDetail can't render gives nothing. */
export function decisionOf(event: SecurityEvent): PolicyDecision | undefined {
  const decision = event.category === "decision" ? (event.details?.decision as PolicyDecision | null | undefined) : undefined;
  return Array.isArray(decision?.matchedRuleIds) ? decision : undefined;
}
