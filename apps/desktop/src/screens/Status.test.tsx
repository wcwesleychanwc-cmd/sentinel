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
    render(<Status status={base} waiting={undefined} />);
    expect(screen.getByText("SENTINEL asks you before risky actions. Nothing here is verified protection yet.")).toBeTruthy();
    expect(screen.getByText(/^The Safety drill checks an existing contract/)).toBeTruthy();
    expect(screen.queryByText(/protected/i)).toBeNull();
  });

  it("says the computer limits Claude only when real data reports a verified, enforced limit", () => {
    const status = withCapabilities([{ name: "file_access_control", status: "enforced", verified: true, evidenceRef: "synthetic-ref" }]);
    const { unmount } = render(<Status status={{ ...status, provenance: "real" }} waiting={undefined} />);
    expect(screen.getByText(/your computer also limits the files/)).toBeTruthy();
    unmount();

    for (const other of [
      { ...status, provenance: "mock" as const },
      { ...withCapabilities([{ name: "approval_gate", status: "enforced", verified: false }]), provenance: "real" as const },
    ]) {
      const view = render(<Status status={other} waiting={undefined} />);
      expect(screen.queryByText(/your computer also/)).toBeNull();
      view.unmount();
    }
  });

  it("shows the backend version and platform", () => {
    render(<Status status={base} waiting={undefined} />);
    expect(screen.getByText(`Backend ${base.backendVersion}, platform ${base.platform}.`)).toBeTruthy();
  });

  it("lists each capability with its status, and says Unverified unless the backend says verified", () => {
    render(
      <Status
        status={withCapabilities([
          { name: "approval_gate", status: "enforced", verified: false },
          { name: "file_access_control", status: "advisory", verified: true, evidenceRef: "synthetic-ref" },
        ])}
        waiting={undefined}
      />,
    );
    const cards = within(screen.getByRole("region", { name: "Capabilities" })).getAllByRole("listitem");
    expect(cards.map((card) => card.textContent)).toEqual([
      "approval gateenforcedUnverified",
      "file access controladvisoryVerified",
    ]);
    expect(screen.queryByText(/protected/i)).toBeNull();
  });

  it("shows the approvals waiting count only when it is known", () => {
    const { unmount } = render(<Status status={base} waiting={2} />);
    expect(screen.getByText("Waiting for your approval: 2")).toBeTruthy();
    unmount();

    render(<Status status={base} waiting={undefined} />);
    expect(screen.queryByText(/Waiting for your approval/)).toBeNull();
  });

  it("passes an axe check", async () => {
    const { container } = render(
      <main>
        <Status status={base} waiting={0} />
      </main>,
    );
    await expectNoAxeViolations(container);
  });
});
