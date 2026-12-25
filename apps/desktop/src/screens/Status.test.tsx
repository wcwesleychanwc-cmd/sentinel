// @vitest-environment jsdom
import { cleanup, render, screen, within } from "@testing-library/react";
import type { AppStatus, Capability } from "@sentinel/shared-types";
import { afterEach, describe, expect, it } from "vitest";
import appStatusFixtures from "../../../../tests/fixtures/AppStatus.json";
import { expectNoAxeViolations } from "../test/axe";
import { Status } from "./Status";

afterEach(cleanup);

// Synthetic fixture status; only the capabilities change between tests.
const base = (appStatusFixtures as AppStatus[])[0];
const withCapabilities = (capabilities: Capability[]): AppStatus => ({
  ...base,
  enforcement: { ...base.enforcement, capabilities },
});

describe("Status", () => {
  it("says what SENTINEL does and that nothing is verified protection yet", () => {
    render(<Status status={base} />);
    expect(screen.getByText("SENTINEL asks you before risky actions. Nothing here is verified protection yet.")).toBeTruthy();
    expect(screen.getByText(/^The Safety drill checks an existing contract/)).toBeTruthy();
    expect(screen.queryByText(/protected/i)).toBeNull();
  });

  it("says the computer limits Claude only when real data reports verified, enforced limits on files and sites", () => {
    const files = { name: "file_access_control", status: "enforced", verified: true, evidenceRef: "synthetic-ref" } as const;
    const sites = { ...files, name: "network_egress_control" } as const;
    const status = withCapabilities([files, sites]);
    const { unmount } = render(<Status status={{ ...status, provenance: "real" }} />);
    expect(screen.getByText(/your computer also limits the files/)).toBeTruthy();
    unmount();

    for (const other of [
      { ...status, provenance: "mock" as const },
      { ...withCapabilities([files]), provenance: "real" as const },
      { ...withCapabilities([{ name: "approval_gate", status: "enforced", verified: false }]), provenance: "real" as const },
    ]) {
      const view = render(<Status status={other} />);
      expect(screen.queryByText(/your computer also/)).toBeNull();
      view.unmount();
    }
  });

  it("distinguishes a simulated session from verified platform capabilities", () => {
    const status = withCapabilities([
      { name: "file_access_control", status: "enforced", verified: true, evidenceRef: "fixture" },
      { name: "network_egress_control", status: "enforced", verified: true, evidenceRef: "fixture" },
    ]);
    render(<Status status={{ ...status, provenance: "real" }} simulated hasFolder />);
    expect(screen.getByText(/Operating system limits are off/)).toBeTruthy();
    expect(screen.queryByText(/Claude is running with operating system limits/)).toBeNull();
    expect(screen.queryByText(/your computer also limits/)).toBeNull();
  });

  it("shows the backend version and platform", () => {
    render(<Status status={base} />);
    expect(screen.getByText(`Backend ${base.backendVersion}, platform ${base.platform}.`)).toBeTruthy();
  });

  it("lists each capability with its status, and says Unverified unless the backend says verified", () => {
    render(
      <Status
        status={withCapabilities([
          { name: "approval_gate", status: "enforced", verified: false },
          { name: "file_access_control", status: "advisory", verified: true, evidenceRef: "synthetic-ref" },
        ])}
      />,
    );
    const cards = within(screen.getByRole("region", { name: "Capabilities" })).getAllByRole("listitem");
    expect(cards.map((card) => card.textContent)).toEqual([
      "approval gateenforcedUnverified",
      "file access controladvisoryVerified",
    ]);
    expect(screen.queryByText(/protected/i)).toBeNull();
  });

  it("passes an axe check", async () => {
    const { container } = render(
      <main>
        <Status status={base} />
      </main>,
    );
    await expectNoAxeViolations(container);
  });
});
