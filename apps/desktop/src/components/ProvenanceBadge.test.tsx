// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import type { Provenance } from "@sentinel/shared-types";
import { afterEach, describe, expect, it } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { ProvenanceBadge } from "./ProvenanceBadge";

afterEach(cleanup);

const cases: [Provenance, string][] = [
  ["mock", "Mock data"],
  ["simulated", "Simulated"],
  ["real", "Real data"],
];

describe("ProvenanceBadge", () => {
  it.each(cases)("shows the text label for %s", (provenance, label) => {
    render(<ProvenanceBadge provenance={provenance} />);
    expect(screen.getByText(label)).toBeTruthy();
    expect(screen.getByRole("img", { name: `Data provenance: ${provenance}` })).toBeTruthy();
  });

  it.each(["mock", "simulated"] as const)("never uses the verified (emerald) style for %s", (provenance) => {
    render(<ProvenanceBadge provenance={provenance} />);
    const badge = screen.getByRole("img");
    expect(badge.className).toBe("badge badge-mock");
    expect(badge.className).not.toContain("emerald");
  });

  it("never uses the emerald style for real data either", () => {
    render(<ProvenanceBadge provenance="real" />);
    const badge = screen.getByRole("img");
    expect(badge.className).toBe("badge badge-real");
    expect(badge.className).not.toContain("emerald");
  });

  it("passes an axe check", async () => {
    const { container } = render(<ProvenanceBadge provenance="mock" />);
    await expectNoAxeViolations(container);
  });
});
