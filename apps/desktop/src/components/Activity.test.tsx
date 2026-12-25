// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { PolicyDecision, SecurityEvent, Transport } from "@sentinel/shared-types";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import decisionFixtures from "../../../../tests/fixtures/PolicyDecision.json";
import { expectNoAxeViolations } from "../test/axe";
import { Activity, ACTIVITY_POLL_MS } from "./Activity";
import { CopyButton } from "./CopyButton";

const event = (n: number, effect?: string, approvalId?: string): SecurityEvent => ({
  id: `evt_${n}`,
  occurredAt: "2026-12-20T10:00:00Z",
  category: effect === undefined ? "system" : "decision",
  severity: "info",
  message: `Event ${n}`,
  provenance: "simulated",
  ...(effect === undefined
    ? {}
    : { details: { decision: { ...(decisionFixtures as PolicyDecision[])[0], effect, approvalId } } }),
});
const page = (items: SecurityEvent[], nextCursor: string | null = null) => ({ items, nextCursor });
const fake = (getAuditHistory: unknown): Transport =>
  ({ getAuditHistory, listContracts: async () => [] }) as unknown as Transport;
const counts = () => screen.getAllByRole("definition").map((dd) => dd.textContent);

beforeEach(() => void vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] }));
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});
const tick = () => act(async () => void vi.advanceTimersByTime(ACTIVITY_POLL_MS));

describe("Activity", () => {
  it("counts the decisions, tells your approvals apart, and counts an unknown effect as blocked", async () => {
    const events = [event(1, "allow"), event(2, "deny"), event(3, "mystery"), event(4, "allow", "apr_1"), event(5)];
    const { container } = render(<Activity transport={fake(async () => page(events))} />);
    await screen.findByText("Event 1");
    expect(counts()).toEqual(["2", "1", "1"]);
    expect(screen.getByText("Counted from all 5 events in the audit log.")).toBeTruthy();
    expect(screen.getByText("None. Without one, every action is denied.")).toBeTruthy();
    expect(screen.getAllByText("Simulated", { selector: ".badge" })).toHaveLength(6);
    const decisions = within(screen.getByRole("region", { name: "Decisions" }));
    expect(decisions.getAllByText("Simulated", { selector: ".badge" })).toHaveLength(1);
    await expectNoAxeViolations(container);
  });

  it("still shows the log when the contracts can't be read, and says so instead of 'None'", async () => {
    const transport = {
      getAuditHistory: async () => page([event(1, "deny")]),
      listContracts: async () => Promise.reject({ code: "transport_unavailable", message: "no agent" }),
    } as unknown as Transport;
    render(<Activity transport={transport} />);
    await screen.findByText("Event 1");
    expect(counts()).toEqual(["1", "0", "0"]);
    expect(screen.getByText("Error: transport_unavailable: no agent")).toBeTruthy();
    expect(screen.queryByText(/^None\./)).toBeNull();
  });

  it("labels the counts with every kind of data behind them", async () => {
    render(<Activity transport={fake(async () => page([{ ...event(1, "deny"), provenance: "real" }, event(2, "deny")]))} />);
    await screen.findByText("Event 1");
    const badges = screen.getByRole("region", { name: "Decisions" }).querySelectorAll(".badge");
    expect([...badges].map((badge) => badge.textContent)).toEqual(["Real data", "Simulated"]);
  });

  it("says when the counts do not cover the whole log", async () => {
    render(<Activity transport={fake(async () => page([event(1, "allow")], "c1"))} />);
    expect(await screen.findByText(/^Counted from the newest 1 event\./)).toBeTruthy();
  });

  it("a failed check says so and marks the numbers as old; the next good one clears it", async () => {
    const get = vi
      .fn()
      .mockResolvedValueOnce(page([event(1, "allow")]))
      .mockRejectedValueOnce({ code: "internal", message: "down" })
      .mockResolvedValue(page([event(2, "deny")]));
    render(<Activity transport={fake(get)} />);
    await screen.findByText("Event 1");
    await tick();
    expect(screen.getByText("Error: internal: down")).toBeTruthy();
    expect(screen.getByText("Showing the last numbers that could be read.")).toBeTruthy();
    await tick();
    expect(screen.queryByText("Error: internal: down")).toBeNull();
    expect(screen.getByText("Event 2")).toBeTruthy();
  });

  it("Pause stops the checks and Resume starts them again", async () => {
    const get = vi.fn(async () => page([event(1)]));
    render(<Activity transport={fake(get)} />);
    fireEvent.click(await screen.findByRole("button", { name: "Pause updates" }));
    get.mockClear();
    await tick();
    expect(get).not.toHaveBeenCalled();
    await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Resume updates" })));
    expect(get).toHaveBeenCalledTimes(1);
  });
});

describe("CopyButton", () => {
  const copyWith = async (writeText: (text: string) => Promise<void>) => {
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    const { container } = render(<CopyButton value="ses_1" what="session id" />);
    await act(async () => void fireEvent.click(within(container).getByRole("button", { name: "Copy session id ses_1" })));
    vi.unstubAllGlobals();
  };

  it("copies the value and says so", async () => {
    const writeText = vi.fn(async () => {});
    await copyWith(writeText);
    expect(writeText).toHaveBeenCalledWith("ses_1");
    expect(screen.getByText("Copied")).toBeTruthy();
  });

  it("says when copying failed", async () => {
    await copyWith(() => Promise.reject(new Error("blocked")));
    expect(screen.getByText("Copy failed")).toBeTruthy();
  });
});
