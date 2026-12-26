// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type {
  EventEnvelope,
  GetAuditHistoryRequest,
  PolicyDecision,
  ProtectedSession,
  SecurityEvent,
  SubscribeEventsRequest,
  Transport,
} from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import styles from "../styles.css?raw";
import { expectNoAxeViolations } from "../test/axe";
import { MockTransport } from "../transport/mock";
import { POLL_MS } from "./Approvals";
import { LiveLens } from "./LiveLens";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

// Synthetic ids and times. Event n happens n seconds after 10:00 UTC.
const SESSION = "ses_01J9Z3K8V0XQ7T5R2M4NSES401";
const OTHER = "ses_01J9Z3K8V0XQ7T5R2M4NSES402";
const CONTRACT = "ctr_01J9Z3K8V0XQ7T5R2M4NCTR401";
const at = (n: number): string =>
  new Date(Date.UTC(2026, 11, 20, 10, 0, 0) + n * 1000).toISOString().replace(/\.\d{3}Z$/, "Z");

const sessionEvent = (n: number, sessionId = SESSION, message = `Session event ${n}`): SecurityEvent => ({
  id: `evt_01J9Z3K8V0XQ7T5R2M4NEV${String(n).padStart(4, "0")}`,
  occurredAt: at(n),
  category: "session",
  severity: "info",
  sessionId,
  message,
  provenance: "mock",
});

const decisionEvent = (n: number, effect: string, extra: Partial<PolicyDecision> = {}): SecurityEvent => ({
  ...sessionEvent(n, SESSION, `Decision ${n}`),
  category: "decision",
  severity: effect === "deny" ? "warning" : "info",
  details: {
    decision: {
      id: `dec_01J9Z3K8V0XQ7T5R2M4NDEC${String(n).padStart(3, "0")}`,
      actionId: `act_01J9Z3K8V0XQ7T5R2M4NACT${String(n).padStart(3, "0")}`,
      effect,
      reasonCode: effect === "allow" ? "explicit_allow" : "explicit_deny",
      reason: "Synthetic reason",
      matchedRuleIds: [],
      evaluatorVersion: "policy-eval/0.1.0",
      contractId: CONTRACT,
      decidedAt: at(n),
      provenance: "mock",
      ...extra,
    } as PolicyDecision,
  },
});

const approvalEvent = (n: number, approvalId: string, status: string): SecurityEvent => ({
  ...sessionEvent(n, SESSION, `Approval ${status}`),
  category: "approval",
  details: { approvalId, status },
});

const sessionAt = (sessionId: string): ProtectedSession => ({
  id: sessionId,
  agentId: "agt_01J9Z3K8V0XQ7T5R2M4NAGT401",
  contractId: CONTRACT,
  state: "active",
  enforcementLevel: "advisory",
  platform: "macos",
  workspaceRoot: "/ws/demo",
  provenance: "mock",
});

const stub = (overrides: Partial<Transport>): Transport =>
  Object.assign(new MockTransport(), overrides) as unknown as Transport;

/**
 * A transport with the given sessions and a history per session. Every stream handler is kept, so `emit`
 * sends an envelope to all of them; each one filters what it needs, as the real stream does.
 */
function liveTransport(
  history: (sessionId: string) => SecurityEvent[],
  sessions: string[] = [SESSION],
  overrides: Partial<Transport> = {},
) {
  const handlers: { request: SubscribeEventsRequest; onEvent: (event: EventEnvelope) => void }[] = [];
  const listSessions = vi.fn(async () => sessions.map(sessionAt));
  const getAuditHistory = vi.fn(async (req: GetAuditHistoryRequest) => ({
    items: history(req.sessionId ?? ""),
    nextCursor: null,
  }));
  const subscribeEvents = vi.fn(async (request: SubscribeEventsRequest, onEvent: (event: EventEnvelope) => void) => {
    handlers.push({ request, onEvent });
    return () => {};
  });
  const transport = stub({ listSessions, getAuditHistory, subscribeEvents, ...overrides });
  const emit = (event: EventEnvelope): void => {
    act(() => {
      for (const handler of handlers) handler.onEvent(event);
    });
  };
  return { transport, emit, listSessions, getAuditHistory, subscribeEvents };
}

/** The live feed's rows (not the summary), as cells. */
const feedRows = (): HTMLTableRowElement[] => {
  const feed = screen.getAllByRole("table")[1];
  return within(feed).getAllByRole("row").slice(1) as HTMLTableRowElement[];
};
const summaryCounts = (): string[] => {
  const summary = screen.getByText(/^Counts for this session/).closest("table") as HTMLTableElement;
  return within(summary)
    .getAllByRole("cell")
    .map((cell) => cell.textContent ?? "");
};
const announcement = (): string => document.querySelector("output.notice")?.textContent ?? "";

describe("Live Lens: the current session", () => {
  it("says there is no session yet when there is none", async () => {
    const { transport } = liveTransport(() => [], []);
    render(<LiveLens transport={transport} />);
    expect(await screen.findByText("No session yet. Start one on the Sessions screen.")).toBeTruthy();
  });

  it("subscribes before it reads history, so nothing that happens in between is missed", async () => {
    const { transport, subscribeEvents, getAuditHistory } = liveTransport(() => [decisionEvent(1, "allow")]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");
    const feedIndex = subscribeEvents.mock.calls.findIndex(([request]) => request.sessionId === SESSION);
    expect(feedIndex).toBeGreaterThanOrEqual(0);
    expect(subscribeEvents.mock.invocationCallOrder[feedIndex]).toBeLessThan(getAuditHistory.mock.invocationCallOrder[0]);
    expect(getAuditHistory).toHaveBeenCalledWith({ sessionId: SESSION, limit: 200 });
  });

  it("shows an event that arrives both as history and as live once", async () => {
    const { transport, emit } = liveTransport(() => [decisionEvent(1, "allow")]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");
    emit({ type: "security_event", payload: decisionEvent(1, "allow") });
    emit({ type: "security_event", payload: decisionEvent(2, "allow") });
    expect(await screen.findByText("Decision 2")).toBeTruthy();
    expect(feedRows()).toHaveLength(2);
  });

  it("switches to a new session when it starts, and clears the old session's events", async () => {
    const { transport, emit } = liveTransport((id) =>
      id === OTHER ? [sessionEvent(2, OTHER, "New session event")] : [sessionEvent(1, SESSION, "Old session event")],
    );
    render(<LiveLens transport={transport} />);
    expect(await screen.findByText("Old session event")).toBeTruthy();

    emit({ type: "session_changed", payload: { ...sessionAt(OTHER), state: "starting" } });

    expect(await screen.findByText("New session event")).toBeTruthy();
    expect(screen.queryByText("Old session event")).toBeNull();
  });

  it("says there are no events yet when the session has none", async () => {
    const { transport } = liveTransport(() => []);
    render(<LiveLens transport={transport} />);
    expect(await screen.findByText("No events yet for this session.")).toBeTruthy();
  });

  it("shows the mock demo feed, labelled as mock or simulated", async () => {
    render(<LiveLens transport={new MockTransport()} />);
    expect(await screen.findByText("Secret access denied for DEMO_API_TOKEN; value redacted.")).toBeTruthy();
    expect(screen.getAllByText("Simulated", { selector: ".badge" }).length).toBeGreaterThan(0);
    expect(summaryCounts()).toEqual(["0", "1", "0", "0"]);
  });
});

describe("Live Lens: outcomes and counts", () => {
  it("counts the same events the feed shows, with approvals and blocks in the right place", async () => {
    const { transport } = liveTransport(() => [
      approvalEvent(6, "apr_C", "approved"),
      decisionEvent(3, "allow", { approvalId: "apr_A" }),
      decisionEvent(1, "allow"),
      approvalEvent(4, "apr_B", "pending"),
      decisionEvent(2, "deny"),
      approvalEvent(5, "apr_C", "pending"),
    ]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");

    expect(summaryCounts()).toEqual(["1", "1", "1", "1"]);
    const labels = feedRows().map((row) => row.cells[1].textContent);
    expect(labels.filter((label) => label === "Allowed")).toHaveLength(1);
    expect(labels.filter((label) => label === "Blocked")).toHaveLength(1);
    expect(labels.filter((label) => label === "Approved by you")).toHaveLength(1);
    // apr_C was pending, then approved: its newest status is not pending, so only apr_B waits.
    expect(labels.filter((label) => label === "Waiting for you")).toHaveLength(1);
  });

  it("counts an allow with an approvalId as Approved by you, not Allowed", async () => {
    const { transport } = liveTransport(() => [decisionEvent(1, "allow", { approvalId: "apr_A" })]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");
    expect(summaryCounts()).toEqual(["0", "0", "1", "0"]);
    expect(feedRows()[0].cells[1].textContent).toBe("Approved by you");
  });

  it("reads a decision with an unknown effect as Blocked", async () => {
    const { transport } = liveTransport(() => [decisionEvent(1, "maybe")]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");
    expect(feedRows()[0].cells[1].textContent).toBe("Blocked");
    expect(summaryCounts()).toEqual(["0", "1", "0", "0"]);
  });

  it("keeps each decision's details in a disclosure", async () => {
    const { transport } = liveTransport(() => [decisionEvent(1, "allow"), sessionEvent(2)]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");
    const details = document.querySelectorAll("details");
    expect(details).toHaveLength(1);
    expect(within(details[0] as HTMLElement).getByText("Reason code")).toBeTruthy();
  });

  it("says the counts cover the newest 500 events, and keeps only those", async () => {
    const { transport } = liveTransport(() => Array.from({ length: 510 }, (_, i) => sessionEvent(i + 1)));
    render(<LiveLens transport={transport} />);
    await screen.findByText("Session event 510");
    expect(screen.getByText("Counts for this session, of the newest 500 events.")).toBeTruthy();
    expect(feedRows()).toHaveLength(500);
    expect(screen.queryByText("Session event 1", { exact: true })).toBeNull();
    expect(screen.getByText("Session event 11", { exact: true })).toBeTruthy();
  });
});

describe("Live Lens: pause and announcements", () => {
  it("pause holds the list and counts new events, and resume shows them", async () => {
    const { transport, emit } = liveTransport(() => [decisionEvent(1, "allow")]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");

    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    emit({ type: "security_event", payload: decisionEvent(2, "allow") });
    expect(await screen.findByText("1 new event")).toBeTruthy();
    expect(feedRows()).toHaveLength(1);
    expect(screen.queryByText("Decision 2")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(await screen.findByText("Decision 2")).toBeTruthy();
    expect(feedRows()).toHaveLength(2);
    expect(screen.queryByText("1 new event")).toBeNull();
  });

  it("speaks at most one line every 5 seconds, summarising what arrived", async () => {
    const { transport, emit } = liveTransport(() => [decisionEvent(1, "allow")]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

    emit({ type: "security_event", payload: decisionEvent(10, "allow") });
    emit({ type: "security_event", payload: decisionEvent(11, "allow") });
    emit({ type: "security_event", payload: decisionEvent(12, "deny") });
    expect(announcement()).toBe("");

    act(() => vi.advanceTimersByTime(4999));
    expect(announcement()).toBe("");
    act(() => vi.advanceTimersByTime(1));
    expect(announcement()).toBe("3 new actions, 1 blocked");

    emit({ type: "security_event", payload: decisionEvent(13, "allow") });
    act(() => vi.advanceTimersByTime(5000));
    expect(announcement()).toBe("1 new action");
  });

  it("is not a live region itself: only the one polite output speaks", async () => {
    const { transport } = liveTransport(() => [decisionEvent(1, "allow")]);
    render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");
    const feed = screen.getAllByRole("table")[1];
    expect(feed.getAttribute("aria-live")).toBeNull();
    expect(screen.getByRole("status").tagName).toBe("OUTPUT");
  });
});

describe("Live Lens: failures and cleanup", () => {
  it("says live updates are off and reads history every POLL_MS when the subscription fails", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    const { transport, getAuditHistory } = liveTransport(() => [decisionEvent(1, "allow")], [SESSION], {
      subscribeEvents: vi.fn(async (request: SubscribeEventsRequest) => {
        if (request.sessionId !== undefined) throw { code: "transport_unavailable", message: "no stream" };
        return () => {};
      }) as unknown as Transport["subscribeEvents"],
    });
    render(<LiveLens transport={transport} />);
    expect(await screen.findByText("Decision 1")).toBeTruthy();
    expect(
      screen.getByText("Error: transport_unavailable: no stream Live updates are off. Checking every few seconds."),
    ).toBeTruthy();
    const before = getAuditHistory.mock.calls.length;

    await act(async () => {
      vi.advanceTimersByTime(POLL_MS);
    });

    expect(getAuditHistory.mock.calls.length).toBeGreaterThan(before);
  });

  it("unsubscribes when the subscription resolves after unmount", async () => {
    let resolveFeed!: (off: () => void) => void;
    const off = vi.fn();
    const { transport } = liveTransport(() => [], [SESSION], {
      subscribeEvents: vi.fn((request: SubscribeEventsRequest) =>
        request.sessionId === undefined
          ? Promise.resolve(() => {})
          : new Promise<() => void>((resolve) => (resolveFeed = resolve)),
      ) as unknown as Transport["subscribeEvents"],
    });
    const { unmount } = render(<LiveLens transport={transport} />);
    await waitFor(() => expect(resolveFeed).toBeDefined());
    unmount();
    await act(async () => resolveFeed(off));
    expect(off).toHaveBeenCalledTimes(1);
  });

  it("the row fade is only inside the no-preference media query", () => {
    const open = "@media (prefers-reduced-motion: no-preference)";
    const start = styles.indexOf(open);
    expect(start).toBeGreaterThanOrEqual(0);
    let depth = 0;
    let end = styles.indexOf("{", start);
    for (let i = end; i < styles.length; i++) {
      if (styles[i] === "{") depth += 1;
      if (styles[i] === "}") depth -= 1;
      if (depth === 0) {
        end = i;
        break;
      }
    }
    const block = styles.slice(start, end + 1);
    expect(block).toContain(".live-row");
    expect(block).toContain("@keyframes live-row-in");
    expect(styles.replace(block, "")).not.toMatch(/\.live-row[^}]*animation/);
  });

  it("passes an axe check with events shown", async () => {
    const { transport } = liveTransport(() => [decisionEvent(1, "allow"), approvalEvent(2, "apr_B", "pending")]);
    const { container } = render(<LiveLens transport={transport} />);
    await screen.findByText("Decision 1");
    await expectNoAxeViolations(container);
  });
});
