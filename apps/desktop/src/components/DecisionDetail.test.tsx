// @vitest-environment jsdom
import { cleanup, render, screen, within } from "@testing-library/react";
import type { Effect, PolicyDecision, PolicyRule } from "@sentinel/shared-types";
import { afterEach, describe, expect, it } from "vitest";
import decisionFixtures from "../../../../tests/fixtures/PolicyDecision.json";
import { expectNoAxeViolations } from "../test/axe";
import styles from "../styles.css?raw";
import { DecisionDetail } from "./DecisionDetail";

afterEach(cleanup);

const decisions = decisionFixtures as PolicyDecision[];
// Fixture rows by position: 0 explicit allow, 2 explicit deny, 6 require_approval with an approval, 11 no contract.
const allowed = decisions[0];
const deniedByRule = decisions[2];
const needsApproval = decisions[6];
const noContract = decisions[11];

const RULE: PolicyRule = {
  id: "rul_01J9Z3K8V0XQ7T5R2M4NRBX001",
  contractId: "ctr_01J9Z3K8V0XQ7T5R2M4NCTR002",
  effect: "allow",
  actionKind: "file_read",
  resource: "/ws/README.md",
  enabled: true,
};

describe("DecisionDetail", () => {
  it.each(decisions.map((decision) => [decision.reasonCode, decision] as const))(
    "shows the reason code and reason verbatim for %s",
    (_code, decision) => {
      render(<DecisionDetail decision={decision} />);
      expect(screen.getByText(decision.reasonCode, { selector: "code" })).toBeTruthy();
      expect(screen.getByText(decision.reason)).toBeTruthy();
      expect(screen.getByText(decision.evaluatorVersion)).toBeTruthy();
    },
  );

  it.each([
    [allowed, "Allowed"],
    [deniedByRule, "Denied"],
    [needsApproval, "Needs approval"],
  ] as const)("shows the effect as text for %s", (decision, text) => {
    render(<DecisionDetail decision={decision} />);
    expect(screen.getByText(text, { selector: "dd" })).toBeTruthy();
  });

  it.each([
    ["an unknown effect", "maybe"],
    ["a missing effect", undefined],
  ])("treats %s as denied", (_label, effect) => {
    render(<DecisionDetail decision={{ ...allowed, effect: effect as unknown as Effect }} />);
    expect(screen.getByText("Denied (unknown effect)", { selector: "dd" })).toBeTruthy();
  });

  it("shows a matched rule's effect, action and resource when the rule is provided", () => {
    render(<DecisionDetail decision={{ ...allowed, matchedRuleIds: [RULE.id] }} rules={[RULE]} />);
    const matched = screen.getByText("file_read", { selector: "code" }).closest("li") as HTMLElement;
    expect(matched.textContent).toBe("allow file_read /ws/README.md");
    expect(screen.queryByText("(rule details not available)")).toBeNull();
  });

  it("shows the id and a not-available note for a matched rule that is not provided", () => {
    render(<DecisionDetail decision={{ ...allowed, matchedRuleIds: ["rul_missing"] }} rules={[RULE]} />);
    const item = screen.getByText("rul_missing", { selector: "code" }).closest("li") as HTMLElement;
    expect(item.textContent).toBe("rul_missing (rule details not available)");
  });

  it("shows the not-available note when no rules are passed at all", () => {
    render(<DecisionDetail decision={{ ...allowed, matchedRuleIds: [RULE.id] }} />);
    expect(screen.getByText("(rule details not available)")).toBeTruthy();
  });

  it("says no rule matched when the list is empty", () => {
    render(<DecisionDetail decision={{ ...allowed, matchedRuleIds: [] }} rules={[RULE]} />);
    expect(screen.getByText("No rule matched.")).toBeTruthy();
  });

  it("shows the approval id only when the decision has one", () => {
    const { unmount } = render(<DecisionDetail decision={needsApproval} />);
    expect(screen.getByText(needsApproval.approvalId as string, { selector: "code" })).toBeTruthy();
    unmount();

    render(<DecisionDetail decision={allowed} />);
    expect(screen.queryByText("Approval")).toBeNull();
  });

  it("says there is no approved contract when contractId is null", () => {
    render(<DecisionDetail decision={noContract} />);
    expect(screen.getByText("No approved contract")).toBeTruthy();
  });

  it("shows the decision time and provenance label", () => {
    const { container } = render(<DecisionDetail decision={allowed} />);
    expect(container.querySelector(`time[datetime="${allowed.decidedAt}"]`)?.textContent).toBe(
      `${allowed.decidedAt.replace("T", " ").replace("Z", "")} UTC`,
    );
    expect(screen.getByText("Mock data", { selector: ".badge" }).className).toBe("badge badge-mock");
  });

  it("never uses the emerald verified colour for any effect", () => {
    // The colour lives in the stylesheet, so check the CSS rule behind each rendered effect class.
    for (const decision of decisions) {
      const { container, unmount } = render(<DecisionDetail decision={decision} />);
      const tone = container.querySelector('dd[class^="decision-"]')?.className ?? "";
      const rule = new RegExp(String.raw`\.${tone}\s*\{([^}]*)\}`).exec(styles)?.[1];
      expect(rule, `CSS rule for .${tone}`).toBeDefined();
      expect(rule).not.toMatch(/emerald|#34d399/i);
      unmount();
    }
  });

  it("uses the amber token for needs approval and the red token for denied", () => {
    const { unmount } = render(<DecisionDetail decision={needsApproval} />);
    expect(screen.getByText("Needs approval", { selector: "dd" }).className).toBe("decision-approval");
    unmount();

    render(<DecisionDetail decision={deniedByRule} />);
    expect(screen.getByText("Denied", { selector: "dd" }).className).toBe("decision-deny");
  });

  it("passes an axe check", async () => {
    const { container } = render(<DecisionDetail decision={needsApproval} rules={[RULE]} />);
    await expectNoAxeViolations(container);
    expect(within(container).getByText("Reason")).toBeTruthy();
  });
});
