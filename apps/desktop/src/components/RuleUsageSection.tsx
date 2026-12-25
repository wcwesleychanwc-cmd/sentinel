import { useEffect, useRef, useState } from "react";
import type { RuleUsage, SecurityContract, Transport } from "@sentinel/shared-types";
import { ConfirmControl } from "./ConfirmControl";
import { errorLine } from "./errorLine";
import { plural } from "./plural";
import { ProvenanceBadge } from "./ProvenanceBadge";
import { RuleLine } from "./RuleLine";
import { useReturnFocus } from "./useReturnFocus";

const REMOVE_CONSEQUENCE =
  "These rules stop allowing actions from the next request. Claude may be blocked if it needs one later. This can't be undone here.";

type Load = { state: "idle" } | { state: "loading" } | { state: "error"; text: string } | { state: "ready"; usage: RuleUsage };

/**
 * Compares a contract's enabled allow rules with the ones Claude's allowed actions matched. Loads only on demand.
 * Removing goes through the screen's revoke, which the parent passes in, so the notice and list stay in one place.
 */
export function RuleUsageSection({
  transport,
  contract,
  busy,
  disabled,
  onRemove,
}: {
  transport: Transport;
  contract: SecurityContract;
  /** Whether the bulk remove is the revoke in flight. */
  busy: boolean;
  /** True while any revoke is in flight. */
  disabled: boolean;
  onRemove: (ruleIds: string[]) => Promise<void>;
}) {
  const [load, setLoad] = useState<Load>({ state: "idle" });
  const mounted = useRef(false);
  // The result replaces the button, so focus goes to the section that holds either one.
  const sectionRef = useReturnFocus<HTMLDivElement>(load.state === "loading");

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const check = async (): Promise<void> => {
    setLoad({ state: "loading" });
    try {
      const usage = await transport.getRuleUsage({ contractId: contract.id });
      if (mounted.current) setLoad({ state: "ready", usage });
    } catch (err: unknown) {
      if (mounted.current) setLoad({ state: "error", text: errorLine(err) });
    }
  };

  if (load.state === "ready") {
    const { usage } = load;
    // Only enabled allow rules are compared. Ids in usedRuleIds that name any other rule are ignored.
    const allowing = contract.rules.filter((rule) => rule.enabled && rule.effect === "allow");
    const unused = allowing.filter((rule) => !usage.usedRuleIds.includes(rule.id));
    const usedCount = allowing.length - unused.length;
    const unusedIds = unused.map((rule) => rule.id);
    return (
      <div className="rule-usage" ref={sectionRef} tabIndex={-1}>
        <ProvenanceBadge provenance={usage.provenance} />
        {usage.allowedActions === 0 ? (
          <p>Claude hasn't used this contract yet, so there is nothing to compare.</p>
        ) : (
          <>
            <p>
              {`You allowed ${allowing.length} ${allowing.length === 1 ? "thing" : "things"}. Claude used ${usedCount} of them in ${usage.allowedActions} allowed ${usage.allowedActions === 1 ? "action" : "actions"}.`}
            </p>
            {unused.length === 0 ? (
              <p>Claude used every rule that allows something.</p>
            ) : (
              <>
                <ul className="rule-list">
                  {unused.map((rule) => (
                    <li key={rule.id}>
                      <RuleLine actionKind={rule.actionKind} resource={rule.resource} />
                      {rule.description !== undefined && <span className="muted">{rule.description}</span>}
                    </li>
                  ))}
                </ul>
                <ConfirmControl
                  label={`Remove ${plural(unused.length, "unused rule")}…`}
                  busyLabel="Removing…"
                  title="Remove unused rules?"
                  consequence={REMOVE_CONSEQUENCE}
                  confirmLabel="Remove"
                  busy={busy}
                  disabled={disabled}
                  danger
                  onConfirm={() => onRemove(unusedIds)}
                />
              </>
            )}
          </>
        )}
      </div>
    );
  }

  return (
    <div className="rule-usage" ref={sectionRef} tabIndex={-1}>
      <button type="button" className="button" disabled={load.state === "loading"} onClick={() => void check()}>
        {load.state === "loading" ? "Checking…" : "Find unused rules"}
      </button>
      {load.state === "error" && (
        <p role="alert" className="notice-error">
          {load.text}
        </p>
      )}
    </div>
  );
}
