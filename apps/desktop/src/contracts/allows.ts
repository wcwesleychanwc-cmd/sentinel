import type { SecurityContract } from "@sentinel/shared-types";

/** False when every rule is a deny rule or turned off. Display only: the backend decides each action. */
export const allowsAnything = (contract: SecurityContract): boolean =>
  contract.rules.some((rule) => rule.enabled && rule.effect !== "deny");
