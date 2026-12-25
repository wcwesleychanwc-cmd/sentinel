import type { PolicyRule } from "@sentinel/shared-types";

/**
 * One rule on one line, with the backend's own values. The words between them are for screen readers and copied text;
 * a disabled rule says so on screen.
 */
export function RuleLine({
  effect,
  actionKind,
  resource,
  enabled,
}: Pick<PolicyRule, "actionKind" | "resource"> & Partial<Pick<PolicyRule, "effect" | "enabled">>) {
  return (
    <span className="rule-line">
      {effect !== undefined && (
        <>
          <span className="sr-only">Effect: </span>
          <code className={`effect effect-${effect}`}>{effect}</code>
          <span className="sr-only">, </span>
        </>
      )}
      <span className="sr-only">action: </span>
      <code className="rule-kind">{actionKind}</code>
      <span className="sr-only">, resource: </span>
      <code>{resource}</code>
      {enabled !== undefined && (
        <>
          <span className="sr-only">, </span>
          <span className={enabled ? "sr-only" : "tag"}>{enabled ? "enabled" : "disabled"}</span>
        </>
      )}
    </span>
  );
}
