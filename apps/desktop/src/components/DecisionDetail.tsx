import type { PolicyDecision, PolicyRule } from "@sentinel/shared-types";
import { ProvenanceBadge } from "./ProvenanceBadge";
import { Time } from "./Time";

type Tone = "allow" | "approval" | "deny";

/** Unknown or missing effects read as denied, the same way the backend treats them. */
function effectView(effect: unknown): { text: string; tone: Tone } {
  switch (effect) {
    case "allow":
      return { text: "Allowed", tone: "allow" };
    case "require_approval":
      return { text: "Needs approval", tone: "approval" };
    case "deny":
      return { text: "Denied", tone: "deny" };
    default:
      return { text: "Denied (unknown effect)", tone: "deny" };
  }
}

/** Shows one backend decision. Every value is rendered as the backend sent it; nothing is rephrased or guessed. */
export function DecisionDetail({ decision, rules }: { decision: PolicyDecision; rules?: PolicyRule[] }) {
  const effect = effectView(decision.effect);
  const ruleIds = decision.matchedRuleIds;

  return (
    <dl className="decision">
      <dt>Effect</dt>
      <dd className={`decision-${effect.tone}`}>{effect.text}</dd>

      <dt>Reason code</dt>
      <dd>
        <code>{decision.reasonCode}</code>
      </dd>

      <dt>Reason</dt>
      <dd>{decision.reason}</dd>

      <dt>Matched rules</dt>
      <dd>
        {ruleIds.length === 0 ? (
          "No rule matched."
        ) : (
          <ul className="rule-list">
            {ruleIds.map((id) => {
              const rule = rules?.find((candidate) => candidate.id === id);
              return (
                <li key={id}>
                  {rule === undefined ? (
                    <>
                      <code>{id}</code> (rule details not available)
                    </>
                  ) : (
                    <>
                      <code>{rule.effect}</code> <code>{rule.actionKind}</code> <code>{rule.resource}</code>
                    </>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </dd>

      <dt>Contract</dt>
      <dd>{decision.contractId ? <code>{decision.contractId}</code> : "No approved contract"}</dd>

      {decision.approvalId !== undefined && (
        <>
          <dt>Approval</dt>
          <dd>
            <code>{decision.approvalId}</code>
          </dd>
        </>
      )}

      <dt>Evaluator version</dt>
      <dd>
        <code>{decision.evaluatorVersion}</code>
      </dd>

      <dt>Decided</dt>
      <dd>
        <Time value={decision.decidedAt} utc />
      </dd>

      <dt>Data</dt>
      <dd>
        <ProvenanceBadge provenance={decision.provenance} />
      </dd>
    </dl>
  );
}
