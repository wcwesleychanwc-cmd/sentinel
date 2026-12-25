// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { ApprovalRequest, Transport } from "@sentinel/shared-types";
import { afterEach, describe, expect, it, vi } from "vitest";
import { expectNoAxeViolations } from "../test/axe";
import { MockTransport } from "../transport/mock";
import { Approvals } from "./Approvals";

// Synthetic fixtures only, with spec-shaped ids. Times are pinned so the countdown is deterministic.
const START = Date.parse("2026-12-20T10:00:00Z");
const iso = (ms: number): string => new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");
const WINDOW_MS = 2 * 60_000;

const PENDING: ApprovalRequest = {
  id: "apr_01J9Z3K8V0XQ7T5R2M4NAPR101",
  actionId: "act_01J9Z3K8V0XQ7T5R2M4NACT101",
  sessionId: "ses_01J9Z3K8V0XQ7T5R2M4NSES101",
  summary: "Run git status",
  status: "pending",
  requestedAt: iso(START),
  expiresAt: iso(START + WINDOW_MS),
  provenance: "mock",
};

const DENIED: ApprovalRequest = {
  id: "apr_01J9Z3K8V0XQ7T5R2M4NAPR102",
  actionId: "act_01J9Z3K8V0XQ7T5R2M4NACT102",
  sessionId: "ses_01J9Z3K8V0XQ7T5R2M4NSES101",
  summary: "Run npm install",
  status: "denied",
  requestedAt: iso(START - 60_000),
  expiresAt: iso(START + 60_000),
  resolvedAt: iso(START - 30_000),
  provenance: "mock",
};

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

/** Fake timers also fake Date, so the countdown and the expiry check share one clock. performance is faked for the click guard. */
const useDemoClock = () => {
  vi.useFakeTimers({ toFake: ["Date", "performance", "setInterval", "clearInterval"] });
  vi.setSystemTime(START);
};

const fakeTransport = (overrides: Partial<Transport> = {}): Transport =>
  ({
    listApprovals: vi.fn(async () => [PENDING, DENIED]),
    resolveApproval: vi.fn(),
    ...overrides,
  }) as unknown as Transport;

// Rendered inside <main> as App does, so the axe region rule sees a landmark.
const renderApprovals = async (transport: Transport) => {
  const view = render(
    <main>
      <Approvals transport={transport} />
    </main>,
  );
  await act(async () => {});
  return view;
};

const cardFor = (summary: string): HTMLElement =>
  screen.getByRole("heading", { level: 3, name: summary }).closest("li") as HTMLElement;

/** Advances the demo clock by ms, running the countdown interval as it goes. */
const advance = async (ms: number): Promise<void> => {
  await act(async () => {
    vi.advanceTimersByTime(ms);
  });
};

describe("Approvals list", () => {
  it("shows pending first, then resolved, with status text and provenance", async () => {
    useDemoClock();
    await renderApprovals(fakeTransport());

    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(headings).toEqual(["Waiting for you", "Resolved"]);
    expect(within(cardFor("Run git status")).getByText("Pending", { exact: true })).toBeTruthy();
    expect(within(cardFor("Run npm install")).getByText("Denied", { exact: true })).toBeTruthy();
    expect(screen.getAllByText("Mock data", { selector: ".badge" })).toHaveLength(2);
  });

  it("shows session and action ids, and requested and expiry times in time elements", async () => {
    useDemoClock();
    await renderApprovals(fakeTransport());

    const card = cardFor("Run git status");
    expect(within(card).getByText(PENDING.sessionId, { selector: "code" })).toBeTruthy();
    expect(within(card).getByText(PENDING.actionId, { selector: "code" })).toBeTruthy();
    expect(card.querySelector(`time[datetime="${PENDING.requestedAt}"]`)?.textContent).toBe(
      new Date(PENDING.requestedAt).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" }),
    );
    expect(card.querySelector(`time[datetime="${PENDING.expiresAt}"]`)?.textContent).toBe(
      new Date(PENDING.expiresAt).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" }),
    );
  });

  it("shows the loading, empty and error states", async () => {
    useDemoClock();
    const { unmount } = render(<Approvals transport={fakeTransport({ listApprovals: () => new Promise<ApprovalRequest[]>(() => {}) })} />);
    expect(screen.getByText("Loading approvals…")).toBeTruthy();
    unmount();

    await renderApprovals(fakeTransport({ listApprovals: vi.fn(async () => []) }));
    expect(screen.getByText("No approval requests.")).toBeTruthy();
    cleanup();

    await renderApprovals(
      fakeTransport({ listApprovals: vi.fn(() => Promise.reject({ code: "transport_unavailable", message: "down" })) }),
    );
    expect(screen.getByRole("alert").textContent).toBe("Error: transport_unavailable: down");
  });

  it("Refresh calls listApprovals again", async () => {
    useDemoClock();
    const listApprovals = vi.fn(async () => [PENDING, DENIED]);
    await renderApprovals(fakeTransport({ listApprovals }));
    expect(listApprovals).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await act(async () => {});
    expect(listApprovals).toHaveBeenCalledTimes(2);
  });

  it("Refresh shows when the list was last checked", async () => {
    useDemoClock();
    await renderApprovals(fakeTransport());
    vi.setSystemTime(START + 61_000);
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await act(async () => {});
    expect(screen.getByText(/Last checked/).textContent).toContain(new Date(START + 61_000).toLocaleTimeString());
  });

  it("shows a new request without a click, recovers from a failed check, and stops after unmount", async () => {
    useDemoClock();
    const listApprovals = vi
      .fn<Transport["listApprovals"]>()
      .mockResolvedValueOnce([])
      .mockRejectedValueOnce({ code: "transport_unavailable", message: "down" })
      .mockResolvedValue([PENDING]);
    const { unmount } = await renderApprovals(fakeTransport({ listApprovals }));
    expect(screen.getByText("No approval requests.")).toBeTruthy();

    await advance(2000);
    expect(screen.getByRole("alert").textContent).toBe("Error: transport_unavailable: down Showing the last list.");
    await advance(2000);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByRole("button", { name: "Approve: Run git status" })).toBeTruthy();

    unmount();
    await advance(10_000);
    expect(listApprovals).toHaveBeenCalledTimes(3);
  });

  it("a failed check keeps the last list and its Deny button, under an error that says so", async () => {
    useDemoClock();
    const listApprovals = vi
      .fn<Transport["listApprovals"]>()
      .mockResolvedValueOnce([PENDING, DENIED])
      .mockRejectedValueOnce({ code: "transport_unavailable", message: "down" })
      .mockResolvedValue([PENDING, DENIED]);
    await renderApprovals(fakeTransport({ listApprovals }));

    await advance(2000);
    expect(screen.getByRole("alert").textContent).toBe("Error: transport_unavailable: down Showing the last list.");
    expect(screen.getByRole("button", { name: "Deny: Run git status" })).toBeTruthy();
    expect(screen.getByRole("heading", { level: 3, name: "Run npm install" })).toBeTruthy();

    await advance(2000);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("a list read before an answer never puts the answered request back", async () => {
    useDemoClock();
    let finishStale!: (list: ApprovalRequest[]) => void;
    const listApprovals = vi
      .fn<Transport["listApprovals"]>()
      .mockResolvedValueOnce([PENDING])
      .mockReturnValueOnce(new Promise((resolve) => (finishStale = resolve)));
    const resolveApproval = vi.fn(async () => ({ ...PENDING, status: "denied" as const, resolvedAt: iso(START + 3_000) }));
    await renderApprovals(fakeTransport({ listApprovals, resolveApproval }));

    await advance(2000);
    fireEvent.click(screen.getByRole("button", { name: "Deny: Run git status" }));
    await act(async () => {});
    await act(async () => finishStale([PENDING]));
    expect(screen.queryByRole("button", { name: "Approve: Run git status" })).toBeNull();
    expect(within(cardFor("Run git status")).getByText("Denied", { exact: true })).toBeTruthy();
  });

  it("passes an axe check on the loaded list", async () => {
    useDemoClock();
    const { container } = await renderApprovals(fakeTransport());
    await expectNoAxeViolations(container);
  });
});

describe("Approvals countdown", () => {
  it("counts down every second and then hides the buttons and says the action is denied", async () => {
    useDemoClock();
    await renderApprovals(fakeTransport());
    const card = cardFor("Run git status");
    expect(within(card).getByText("Time left: 2:00")).toBeTruthy();

    await advance(1000);
    expect(within(card).getByText("Time left: 1:59")).toBeTruthy();

    // Announced at one minute and at 20 seconds, not on every tick.
    expect(within(card).queryByText(/to answer/)).toBeNull();
    await advance(WINDOW_MS - 61_000);
    expect(within(card).getByText("Less than a minute left to answer: Run git status")).toBeTruthy();
    await advance(40_000);
    expect(within(card).getByText("Less than 20 seconds left to answer: Run git status")).toBeTruthy();

    await advance(20_000);
    expect(within(card).queryByText(/Time left|to answer/)).toBeNull();
    expect(within(card).queryByRole("button", { name: /^(Approve|Deny)/ })).toBeNull();
    expect(within(card).getByText("Expired — the action is denied.")).toBeTruthy();
    expect(within(card).getByText("Expired", { exact: true })).toBeTruthy();
  });
});

describe("Approvals settle after the list moves", () => {
  const SECOND: ApprovalRequest = {
    ...PENDING,
    id: "apr_01J9Z3K8V0XQ7T5R2M4NAPR103",
    actionId: "act_01J9Z3K8V0XQ7T5R2M4NACT103",
    summary: "Run git push",
    expiresAt: iso(START + 10 * 60_000),
  };
  // The backend approves whichever request it is asked about.
  const approvesAny = () =>
    vi.fn(async ({ approvalId }: { approvalId: string }) => ({
      ...(approvalId === SECOND.id ? SECOND : PENDING),
      status: "approved" as const,
      resolvedAt: iso(START + 1_000),
    }));

  it("two quick clicks at the same position resolve only the first request", async () => {
    useDemoClock();
    const resolveApproval = approvesAny();
    await renderApprovals(fakeTransport({ listApprovals: vi.fn(async () => [PENDING, SECOND]), resolveApproval }));

    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git status" }));
    await act(async () => {});
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));

    expect(resolveApproval).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("status").textContent).toBe("Run git status: approved.");
  });

  it("after 700 ms the card that moved up can be approved", async () => {
    useDemoClock();
    const resolveApproval = approvesAny();
    await renderApprovals(fakeTransport({ listApprovals: vi.fn(async () => [PENDING, SECOND]), resolveApproval }));

    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git status" }));
    await act(async () => {});
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    expect(resolveApproval).toHaveBeenCalledTimes(1);

    await advance(700);
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    await act(async () => {});
    expect(resolveApproval).toHaveBeenCalledTimes(2);
    expect(resolveApproval).toHaveBeenLastCalledWith({ approvalId: SECOND.id, resolution: "approve" });
  });

  it("a card that expires and shifts the list blocks an immediate click", async () => {
    useDemoClock();
    const resolveApproval = approvesAny();
    await renderApprovals(fakeTransport({ listApprovals: vi.fn(async () => [PENDING, SECOND]), resolveApproval }));

    // The first card's window closes, its buttons go, and the second card moves up under the cursor.
    await advance(WINDOW_MS);
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    expect(resolveApproval).not.toHaveBeenCalled();

    await advance(700);
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    expect(resolveApproval).toHaveBeenCalledTimes(1);
  });

  it("an error line that appears above the cards starts the settle window too", async () => {
    useDemoClock();
    const resolveApproval = approvesAny();
    const listApprovals = vi
      .fn<Transport["listApprovals"]>()
      .mockResolvedValueOnce([PENDING, SECOND])
      .mockRejectedValueOnce({ code: "transport_unavailable", message: "down" })
      .mockResolvedValue([PENDING, SECOND]);
    await renderApprovals(fakeTransport({ listApprovals, resolveApproval }));

    // The failed check adds an error line above the cards, so the second card moves down under the cursor.
    await advance(2000);
    expect(screen.getByRole("alert").textContent).toBe("Error: transport_unavailable: down Showing the last list.");
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    expect(resolveApproval).not.toHaveBeenCalled();

    await advance(700);
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    expect(resolveApproval).toHaveBeenCalledTimes(1);
  });

  it("a banner that appears above the screen starts the settle window too", async () => {
    useDemoClock();
    const resolveApproval = approvesAny();
    const transport = fakeTransport({ listApprovals: vi.fn(async () => [PENDING, SECOND]), resolveApproval });
    const view = await renderApprovals(transport);

    view.rerender(
      <main>
        <Approvals transport={transport} above="Claude read outside content." />
      </main>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    expect(resolveApproval).not.toHaveBeenCalled();

    await advance(700);
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    expect(resolveApproval).toHaveBeenCalledTimes(1);
  });

  it("a request appended at the end does not block clicks", async () => {
    useDemoClock();
    const resolveApproval = approvesAny();
    const listApprovals = vi
      .fn<Transport["listApprovals"]>()
      .mockResolvedValueOnce([PENDING])
      .mockResolvedValue([PENDING, SECOND]);
    await renderApprovals(fakeTransport({ listApprovals, resolveApproval }));

    await advance(2000);
    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git push" }));
    expect(resolveApproval).toHaveBeenCalledTimes(1);
    expect(resolveApproval).toHaveBeenCalledWith({ approvalId: SECOND.id, resolution: "approve" });
  });
});

describe("Approvals resolution", () => {
  it("calls resolveApproval once after the click and shows no decision before the backend answers", async () => {
    useDemoClock();
    let finish!: (approval: ApprovalRequest) => void;
    const resolveApproval = vi.fn(() => new Promise<ApprovalRequest>((resolve) => (finish = resolve)));
    await renderApprovals(fakeTransport({ resolveApproval }));

    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git status" }));
    expect(resolveApproval).toHaveBeenCalledTimes(1);
    expect(resolveApproval).toHaveBeenCalledWith({ approvalId: PENDING.id, resolution: "approve" });

    const card = cardFor("Run git status");
    expect(within(card).getByText("Sending…")).toBeTruthy();
    expect((within(card).getByRole("button", { name: "Approve: Run git status" }) as HTMLButtonElement).disabled).toBe(true);
    expect((within(card).getByRole("button", { name: "Deny: Run git status" }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.queryByText("Approved")).toBeNull();
    expect(screen.queryByRole("status")?.textContent ?? "").toBe("");

    await act(async () => finish({ ...PENDING, status: "approved", resolvedAt: iso(START + 5_000) }));
  });

  it("disables every card's buttons while any resolve is in flight", async () => {
    useDemoClock();
    const SECOND: ApprovalRequest = { ...PENDING, id: "apr_01J9Z3K8V0XQ7T5R2M4NAPR103", summary: "Run git push" };
    let finish!: (approval: ApprovalRequest) => void;
    const resolveApproval = vi.fn(() => new Promise<ApprovalRequest>((resolve) => (finish = resolve)));
    await renderApprovals(fakeTransport({ listApprovals: vi.fn(async () => [PENDING, SECOND]), resolveApproval }));

    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git status" }));
    const other = cardFor("Run git push");
    expect((within(other).getByRole("button", { name: "Deny: Run git push" }) as HTMLButtonElement).disabled).toBe(true);
    expect(within(other).queryByText("Sending…")).toBeNull();
    fireEvent.click(within(other).getByRole("button", { name: "Deny: Run git push" }));
    expect(resolveApproval).toHaveBeenCalledTimes(1);

    await act(async () => finish({ ...PENDING, status: "approved", resolvedAt: iso(START + 5_000) }));
    expect((within(cardFor("Run git push")).getByRole("button", { name: "Deny: Run git push" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("on success moves the card to Resolved with the backend copy and focuses the notice", async () => {
    useDemoClock();
    const backendCopy: ApprovalRequest = { ...PENDING, status: "approved", resolvedAt: iso(START + 5_000) };
    const resolveApproval = vi.fn(async () => backendCopy);
    await renderApprovals(fakeTransport({ resolveApproval }));

    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git status" }));
    await act(async () => {});

    const notice = screen.getByRole("status");
    expect(notice.textContent).toBe("Run git status: approved.");
    expect(document.activeElement).toBe(notice);

    const resolvedList = screen.getByRole("heading", { level: 2, name: "Resolved" }).nextElementSibling as HTMLElement;
    expect(within(resolvedList).getByRole("heading", { level: 3, name: "Run git status" })).toBeTruthy();
    expect(within(resolvedList).getByText("Approved", { exact: true })).toBeTruthy();
    expect(resolvedList.querySelector(`time[datetime="${backendCopy.resolvedAt}"]`)).toBeTruthy();
    expect(screen.queryByRole("heading", { level: 2, name: "Waiting for you" })).toBeNull();
  });

  it("deny sends resolution deny and announces the backend status", async () => {
    useDemoClock();
    const resolveApproval = vi.fn(async () => ({
      ...PENDING,
      status: "denied" as const,
      resolvedAt: iso(START + 5_000),
    }));
    await renderApprovals(fakeTransport({ resolveApproval }));

    fireEvent.click(screen.getByRole("button", { name: "Deny: Run git status" }));
    await act(async () => {});

    expect(resolveApproval).toHaveBeenCalledWith({ approvalId: PENDING.id, resolution: "deny" });
    expect(screen.getByRole("status").textContent).toBe("Run git status: denied.");
  });

  it("shows a backend rejection as an alert and leaves the card unchanged", async () => {
    useDemoClock();
    const resolveApproval = vi.fn(() =>
      Promise.reject({ code: "approval_expired", message: "the approval window has closed" }),
    );
    await renderApprovals(fakeTransport({ resolveApproval }));

    fireEvent.click(screen.getByRole("button", { name: "Approve: Run git status" }));
    await act(async () => {});

    expect(screen.getByRole("alert").textContent).toBe("Error: approval_expired: the approval window has closed");
    expect(document.activeElement).toBe(screen.getByRole("alert"));
    const card = cardFor("Run git status");
    expect(within(card).getByText("Pending", { exact: true })).toBeTruthy();
    expect((within(card).getByRole("button", { name: "Approve: Run git status" }) as HTMLButtonElement).disabled).toBe(false);
    expect(screen.queryByRole("status")?.textContent ?? "").toBe("");
  });

  it("works with the real MockTransport and approves the pending fixture", async () => {
    vi.useRealTimers();
    render(
      <main>
        <Approvals transport={new MockTransport()} />
      </main>,
    );
    fireEvent.click(await screen.findByRole("button", { name: /^Approve: / }));

    const notice = await screen.findByRole("status");
    expect(notice.textContent).toBe("Run git in /ws/demo-project (arguments redacted): approved.");
    expect(screen.queryByRole("button", { name: /^Approve: / })).toBeNull();
  });
});
