// @vitest-environment jsdom
import { cleanup, render, screen, within } from "@testing-library/react";
import type { GraphEdge, GraphNode, PermissionGraph } from "@sentinel/shared-types";
import { afterEach, describe, expect, it } from "vitest";
import styles from "../styles.css?raw";
import { expectNoAxeViolations } from "../test/axe";
import { BlastRadius } from "./BlastRadius";

afterEach(cleanup);

// Synthetic ids in the shape the backend uses.
const edge = (from: string, to: string, effect: string, change: string): GraphEdge =>
  ({ from, to, effect, change }) as unknown as GraphEdge;
const node = (id: string, kind: GraphNode["kind"], label: string): GraphNode => ({
  id,
  kind,
  label,
  change: "unchanged",
});

const graphWith = (edges: GraphEdge[], nodes: GraphNode[] = []): PermissionGraph => ({
  id: "grf_01J9Z3K8V0XQ7T5R2M4NGRF001",
  contractId: "ctr_01J9Z3K8V0XQ7T5R2M4NCTR002",
  baseContractId: null,
  nodes,
  edges,
  generatedAt: "2026-12-20T10:00:00Z",
  provenance: "mock",
});

// Backend order is deliberately not sorted, and file_read -> docs appears twice with different changes.
// The last two edges have a change value and an effect the contract does not define.
const sample = graphWith(
  [
    edge("action:file_read", "resource:/ws/docs/**", "allow", "unchanged"),
    edge("action:file_write", "resource:/ws/src/**", "require_approval", "added"),
    edge("action:file_read", "resource:/ws/docs/**", "allow", "added"),
    edge("action:file_read", "resource:/ws/tmp/**", "deny", "added"),
    edge("action:file_write", "resource:/ws/src/**", "allow", "removed"),
    edge("action:shell_exec", "resource:git", "require_approval", "unchanged"),
    edge("action:network_connect", "resource:api.example.com:443", "allow", "unchanged"),
    edge("action:shell_exec", "resource:git", "mystery", "modified"),
    edge("action:shell_exec", "resource:git", "allow", "pending"),
  ],
  [
    node("action:file_read", "action", "file_read"),
    node("action:file_write", "action", "file_write"),
    node("action:shell_exec", "action", "shell_exec"),
    node("resource:/ws/docs/**", "resource", "/ws/docs/**"),
    node("resource:/ws/src/**", "resource", "/ws/src/**"),
    node("resource:/ws/tmp/**", "resource", "/ws/tmp/**"),
    node("resource:git", "resource", "git"),
  ],
);

const headingNames = () => screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent);
const groupOf = (heading: string) =>
  screen.getByRole("heading", { level: 3, name: heading }).parentElement as HTMLElement;
const rowTexts = () => Array.from(document.querySelectorAll(".blast-edges li"), (li) => li.textContent);

describe("BlastRadius", () => {
  it("shows the groups in order with their counts", () => {
    render(<BlastRadius graph={sample} />);
    expect(headingNames()).toEqual(["Added (3)", "Removed (1)", "Unchanged (3)", "Unknown change (2)"]);
  });

  it("renders every edge exactly once as effect, source label and target label, in backend order per group", () => {
    render(<BlastRadius graph={sample} />);
    expect(rowTexts()).toEqual([
      // Added
      "Needs approval file_write → /ws/src/**",
      "Allow file_read → /ws/docs/**",
      "Deny file_read → /ws/tmp/**",
      // Removed
      "Allow file_write → /ws/src/**",
      // Unchanged; the last one falls back to raw ids because no node has them
      "Allow file_read → /ws/docs/**",
      "Needs approval shell_exec → git",
      "Allow action:network_connect → resource:api.example.com:443",
      // Unknown change; unknown effect values are shown as the raw value
      "mystery shell_exec → git",
      "Allow shell_exec → git",
    ]);
  });

  it("puts unrecognised change values under Unknown change, marked by its own class", () => {
    render(<BlastRadius graph={sample} />);
    const unknown = groupOf("Unknown change (2)");
    expect(unknown.className).toContain("blast-unknown");
    expect(within(unknown).getAllByRole("listitem")).toHaveLength(2);
  });

  it("gives each change group its own class", () => {
    render(<BlastRadius graph={sample} />);
    expect(groupOf("Added (3)").className).toContain("blast-added");
    expect(groupOf("Removed (1)").className).toContain("blast-removed");
    expect(groupOf("Unchanged (3)").className).toContain("blast-unchanged");
  });

  it("says so when the contract has no permissions, and shows no group headings", () => {
    render(<BlastRadius graph={graphWith([])} />);
    expect(screen.getByText("No permissions in this contract.")).toBeTruthy();
    expect(screen.queryAllByRole("heading", { level: 3 })).toHaveLength(0);
  });

  it("omits empty groups and keeps the others", () => {
    render(<BlastRadius graph={graphWith([edge("action:file_read", "resource:/ws/a/**", "allow", "removed")])} />);
    expect(headingNames()).toEqual(["Removed (1)"]);
    expect(screen.queryByText("No permissions in this contract.")).toBeNull();
  });

  it.each([
    ["mock", "Mock data"],
    ["simulated", "Simulated"],
  ] as const)("labels %s provenance and says the backend computed it", (provenance, label) => {
    render(<BlastRadius graph={{ ...sample, provenance }} />);
    expect(screen.getByText(label, { selector: ".badge" })).toBeTruthy();
    expect(screen.getByText("Computed by the backend. This view only lists it.")).toBeTruthy();
  });

  it("uses a semantic list for each group", () => {
    render(<BlastRadius graph={sample} />);
    expect(document.querySelectorAll("ul.blast-edges")).toHaveLength(4);
  });

  it("has no axe violations", async () => {
    const { container } = render(
      <main>
        <BlastRadius graph={sample} />
      </main>,
    );
    await expectNoAxeViolations(container);
  });

  it.each(["blast-added", "blast-removed", "blast-unknown"])("never uses the emerald verified colour for .%s", (name) => {
    // The colour lives in the stylesheet, so check the rule behind each change group.
    const rule = new RegExp(String.raw`\.${name}\s*\{([^}]*)\}`).exec(styles)?.[1];
    expect(rule, `CSS rule for .${name}`).toBeDefined();
    expect(rule).not.toMatch(/emerald|#34d399/i);
  });
});
